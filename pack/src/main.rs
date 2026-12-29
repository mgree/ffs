use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::str;
use std::str::FromStr;

use clap::Arg;
use clap::ArgAction;
use clap::Command;
use clap::value_parser;
use nodelike::ParseFormatError;
use nodelike::config::Input;
use nodelike::config::Output;
use nodelike::config::POSSIBLE_FORMATS;
use tracing::debug;
use tracing::{error, warn};

use nodelike::Format;
use nodelike::Layer;
use nodelike::Nodelike;
use nodelike::Tree;
use nodelike::Typ;
use nodelike::config::Config;
use nodelike::config::Symlink;
use nodelike::config::{ERROR_STATUS_CLI, ERROR_STATUS_FUSE};
use nodelike::json::Value as JsonValue;
use nodelike::list_index::ListIndex;
use nodelike::time_ns;
use nodelike::toml::Value as TomlValue;
use nodelike::yaml::Value as YamlValue;

fn pack_cli() -> Command {
    nodelike::config::cli_base("pack")
        .version(env!("CARGO_PKG_VERSION"))
        .author(env!("CARGO_PKG_AUTHORS"))
        .about("pack directory")
        .arg(
            Arg::new("NOFOLLOW_SYMLINKS")
                .help("Never follow symbolic links. This is the default behaviour. `pack` will ignore all symbolic links.")
                .short('P')
                .overrides_with("FOLLOW_SYMLINKS")
                .action(ArgAction::SetTrue)
        )
        .arg(
            Arg::new("FOLLOW_SYMLINKS")
                .help("Follow all symlinks. For safety, you can also specify a --max-depth value.")
                .short('L')
                .overrides_with("NOFOLLOW_SYMLINKS")
                .action(ArgAction::SetTrue)
        )
        .arg(
            Arg::new("MAXDEPTH")
                .help("Maximum depth of filesystem traversal allowed for `pack`")
                .long("max-depth")
                .value_name("MAXDEPTH")
                .value_parser(value_parser!(u32))
        )
        .arg(
            Arg::new("ALLOW_SYMLINK_ESCAPE")
                .help("Allows pack to follow symlinks outside of the directory being packed.")
                .long("allow-symlink-escape")
                .action(ArgAction::SetTrue)
        )
        .arg(
            Arg::new("KEEPMACOSDOT")
                .help("Include ._* extended attribute/resource fork files on macOS")
                .long("keep-macos-xattr")
                .action(ArgAction::SetTrue)
        )
        .arg(
            Arg::new("OUTPUT")
                .help("Sets the output file for saving changes (defaults to stdout)")
                .long("output")
                .short('o')
                .value_name("OUTPUT")
        )
        .arg(
            Arg::new("NOOUTPUT")
                .help("Disables output of filesystem (normally on stdout)")
                .long("no-output")
                .overrides_with("OUTPUT")
                .action(ArgAction::SetTrue)
        )
        .arg(
            Arg::new("NOSWAP")
                .help("Overwrites an existing output file in place, instead of replacing it with a new file")
                .long("no-swap")
                .action(ArgAction::SetTrue)
        )
        .arg(
            Arg::new("TARGET_FORMAT")
                .help("Specify the target format explicitly (by default, automatically inferred from filename extension)")
                .long("target")
                .short('t')
                .value_name("TARGET_FORMAT")
                .value_parser(POSSIBLE_FORMATS)
        )
        .arg(
            Arg::new("PRETTY")
                .help("Pretty-print output (may increase size)")
                .long("pretty")
                .overrides_with("NOOUTPUT")
                .overrides_with("QUIET")
                .action(ArgAction::SetTrue)
        )
        .arg(
            Arg::new("INPUT")
                .help("The directory to be packed")
                .index(1),
        )
}

pub fn config_from_pack_args() -> Config {
    let (mut config, args) = Config::from_cli(pack_cli());

    // simple flags
    config.allow_symlink_escape = args.get_flag("ALLOW_SYMLINK_ESCAPE");
    config.keep_macos_xattr_file = args.get_flag("KEEPMACOSDOT");
    config.pretty = args.get_flag("PRETTY");
    config.swap = !args.get_flag("NOSWAP");

    config.symlink = if args.get_flag("FOLLOW_SYMLINKS") {
        Symlink::Follow
    } else {
        Symlink::NoFollow
    };

    config.max_depth = args.get_one::<u32>("MAXDEPTH").copied();

    // configure input
    config.input = match args.get_one::<String>("INPUT") {
        Some(input_source) => {
            let input_source = PathBuf::from(input_source);
            if !input_source.exists() {
                error!("Input file {} does not exist.", input_source.display());
                std::process::exit(ERROR_STATUS_FUSE);
            }
            Input::File(input_source)
        }
        None => {
            error!("The directory to pack must be specified.");
            std::process::exit(ERROR_STATUS_CLI);
        }
    };

    // set the mount from the input directory
    config.mount = match &config.input {
        Input::File(file) => Some(file.clone().canonicalize().unwrap()),
        _ => {
            error!("Input must be a file or directory.");
            std::process::exit(ERROR_STATUS_CLI);
        }
    };

    // configure output
    config.output = if let Some(output) = args.get_one::<String>("OUTPUT") {
        Output::File(PathBuf::from(output))
    } else if args.get_flag("NOOUTPUT") || args.get_flag("QUIET") {
        Output::Quiet
    } else {
        Output::Stdout
    };

    // try to autodetect the output format.
    //
    // first see if it's specified and parses okay.
    //
    // then see if we can pull it out of the extension (if specified)
    //
    // then give up and use the input format
    config.output_format = match args
        .get_one::<String>("TARGET_FORMAT")
        .ok_or(ParseFormatError::NoFormatProvided)
        .and_then(|s| s.parse::<Format>())
    {
        Ok(target_format) => target_format,
        Err(e) => {
            match e {
                ParseFormatError::NoSuchFormat(s) => {
                    warn!("Unrecognized format '{s}', inferring from input and output.")
                }
                ParseFormatError::NoFormatProvided => {
                    debug!("Inferring output format from input.")
                }
            };
            match args
                .get_one::<String>("OUTPUT")
                .and_then(|s| Path::new(s).extension())
                .and_then(|s| s.to_str())
            {
                Some(s) => match s.parse::<Format>() {
                    Ok(format) => format,
                    Err(_) => {
                        warn!(
                            "Unrecognized format {s}, defaulting to input format '{}'.",
                            config.input_format
                        );
                        config.input_format
                    }
                },
                None => config.input_format,
            }
        }
    };

    if config.pretty && !config.output_format.can_be_pretty() {
        warn!(
            "There is no pretty printing routine for {}.",
            config.output_format
        )
    }

    config
}

pub struct SymlinkMapData {
    link: PathBuf,
    is_broken: bool,
}

pub struct Pack<'a> {
    config: &'a Config,
    // mapping of symlink to:
    // PathBuf of link destination
    // bool of whether symlink chain ends in a broken link
    symlinks: RefCell<HashMap<PathBuf, SymlinkMapData>>,
    /// Our own temporary output file, which could be in the directory we're
    /// packing.
    temp_name: Option<OsString>,
}

/// A file or directory to be packed. We only look inside when writing it out.
struct PackTree<'a> {
    pack: &'a Pack<'a>,
    path: PathBuf,
    kind: Kind,
    depth: u32,
}

enum Kind {
    Named,
    List,
    File(Typ),
}

impl<'a> Pack<'a> {
    pub fn new(config: &'a Config, temp_name: Option<OsString>) -> Self {
        Self {
            config,
            symlinks: RefCell::new(HashMap::new()),
            temp_name,
        }
    }

    /// Works out how to pack a path. A return of `None` means to skip it.
    fn tree(&'a self, path: PathBuf, depth: u32) -> io::Result<Option<PackTree<'a>>> {
        let config = self.config;

        // don't continue packing if max depth is reached
        if config.max_depth.is_some_and(|max_depth| depth > max_depth) {
            return Ok(None);
        }

        // get the type of data from xattr if it exists
        let mut path_type: Vec<u8> = Vec::new();

        if path.is_symlink() {
            match &config.symlink {
                Symlink::NoFollow => {
                    // early return because we want to ignore symlinks,
                    return Ok(None);
                }
                Symlink::Follow => {
                    let symlinks = &mut *self.symlinks.borrow_mut();
                    let mut link_trail = Vec::new();
                    let mut link_follower = path.clone();
                    while link_follower.is_symlink() {
                        if link_trail.contains(&link_follower) {
                            let link = link_follower.display();
                            return Err(io::Error::other(format!(
                                "Symlink loop detected at {link}."
                            )));
                        }
                        link_trail.push(link_follower.clone());

                        if path_type.is_empty() {
                            // get the xattr of the first symlink that has it defined.
                            // this has the effect of inheriting xattrs from links down the
                            // chain.
                            match xattr::get(&link_follower, "user.type") {
                                Ok(Some(xattr)) if config.allow_xattr => path_type = xattr,
                                Ok(_) | Err(_) => (),
                                // TODO(nad) 2023-08-07: maybe unnecessary to check for ._ as
                                // symlink?
                                // Err(_) => {
                                //     // Cannot call xattr::get on ._ file
                                //     warn!(
                                //         "._ files, like {}, prevent xattr calls. It will be encoded in base64.",
                                //         link_follower.display()
                                //     );
                                //     path_type = b"bytes".to_vec()
                                // }
                            };
                        }

                        // add the link to the mapping to reduce future read_link calls for each
                        // symlink on the chain.
                        if !symlinks.contains_key(&link_follower) {
                            let link = link_follower.read_link()?;
                            symlinks.insert(
                                link_follower.clone(),
                                SymlinkMapData {
                                    link: if link.is_absolute() {
                                        link
                                    } else {
                                        link_follower.clone().parent().unwrap().join(link)
                                    },
                                    is_broken: false,
                                },
                            );
                        }
                        if symlinks[&link_follower].is_broken {
                            // .1 is a bool to tell if symlink is broken
                            // the symlink either is broken or links to a broken symlink.
                            // stop the traversal immediately and update mapping if possible
                            break;
                        }
                        link_follower = symlinks[&link_follower].link.clone();
                    }

                    if symlinks[link_trail.last().unwrap()].is_broken || !link_follower.exists() {
                        // the symlink is broken, so don't pack this file.
                        warn!(
                            "The symlink at the end of the chain starting from '{}' is broken.",
                            path.display()
                        );
                        for link in link_trail {
                            let symlink_map_data = &symlinks[&link];
                            symlinks.insert(
                                link,
                                SymlinkMapData {
                                    link: symlink_map_data.link.to_path_buf(),
                                    is_broken: true,
                                },
                            );
                        }
                        return Ok(None);
                    }

                    // pack reached the actual destination
                    let canonicalized = link_follower.canonicalize()?;
                    if path.starts_with(&canonicalized) {
                        let link = path.display();
                        let ancestor = canonicalized.display();
                        return Err(io::Error::other(format!(
                            "The symlink {link} points to some ancestor directory: {ancestor}, causing an infinite loop."
                        )));
                    }
                    if !config.allow_symlink_escape
                        && !canonicalized.starts_with(config.mount.as_ref().unwrap())
                    {
                        warn!(
                            "The symlink {} points to some file outside of the directory being packed. \
                              Specify --allow-symlink-escape to allow pack to follow this symlink.",
                            path.display()
                        );
                        return Ok(None);
                    }
                }
            }
        }

        // if the xattr is still not set, either path is not a symlink or
        // none of the symlinks on the chain have an xattr. Use the actual file's xattr
        if path_type.is_empty() {
            let canonicalized = path.canonicalize()?;
            path_type = match xattr::get(canonicalized, "user.type") {
                Ok(Some(xattr_type)) if config.allow_xattr => xattr_type,
                Ok(_) => b"auto".to_vec(),
                Err(_) => {
                    // Cannot call xattr::get on ._ file
                    warn!(
                        "._ files, like {}, prevent xattr calls. It will be encoded in base64.",
                        path.display(),
                    );
                    b"bytes".to_vec()
                }
            };
        }

        // types that aren't UTF-8 can't be valid, so it's okay to change them
        let path_type = String::from_utf8_lossy(&path_type);
        let mut path_type: &str = &path_type;

        // resolve path type if it is 'auto'
        if path.is_dir() && (path_type == "auto" || path_type != "named" && path_type != "list") {
            if path_type != "auto" {
                warn!(
                    "Unknown directory type '{path_type}'. Possible types are 'named' or 'list'. \
                    Resolving type automatically."
                );
            }
            let mut count = 0;
            let mut all_files_begin_with_num = true;
            for entry in fs::read_dir(&path)? {
                let filename = entry?.file_name();
                if Some(&filename) == self.temp_name.as_ref() {
                    continue;
                }

                count += 1;
                let filename = filename.as_encoded_bytes();
                all_files_begin_with_num &= filename
                    .strip_prefix(b"-")
                    .unwrap_or(filename)
                    .first()
                    .is_some_and(u8::is_ascii_digit);
            }
            if all_files_begin_with_num && count > 0 {
                path_type = "list"
            } else {
                path_type = "named"
            };
        }

        let kind = match path_type {
            "named" => Kind::Named,
            "list" => Kind::List,
            typ => match Typ::from_str(typ) {
                Ok(typ) => Kind::File(typ),
                Err(()) => {
                    let path = path.display();
                    return Err(io::Error::other(format!(
                        "Received undetected and unknown type '{typ}' for file '{path}'"
                    )));
                }
            },
        };

        Ok(Some(PackTree {
            pack: self,
            path,
            kind,
            depth,
        }))
    }
}

impl PackTree<'_> {
    /// The names and paths of files in this directory, in no particular order.
    fn files(&self) -> io::Result<Vec<(String, PathBuf)>> {
        let mut files = Vec::new();
        for entry in fs::read_dir(&self.path)? {
            let entry = entry?;
            let name = entry.file_name();
            if Some(&name) == self.pack.temp_name.as_ref() {
                continue;
            }

            let Some(name) = name.to_str() else {
                let path = entry.path();
                let path = path.display();
                return Err(io::Error::other(format!(
                    "The name of '{path}' isn't valid UTF-8"
                )));
            };
            if self.pack.config.ignored_file(name) {
                let path = entry.path();
                let path = path.display();
                warn!("skipping ignored file {path}");
                continue;
            }
            files.push((name.to_owned(), entry.path()));
        }
        Ok(files)
    }

    /// The name to use for a file in a named directory.
    fn original_name(&self, name: String, path: &Path) -> io::Result<String> {
        let config = self.pack.config;
        match xattr::get(path, "user.original_name") {
            Ok(Some(original_name)) if config.allow_xattr => {
                let old_name = str::from_utf8(&original_name).map_err(|_| {
                    let path = path.display();
                    io::Error::other(format!(
                        "The original name of '{path}' (in user.original_name) isn't valid UTF-8"
                    ))
                })?;
                Ok(if !config.valid_name(old_name) {
                    // original name must have been munged, so restore original
                    old_name.to_string()
                } else {
                    // original name wasn't munged, keep the current name
                    // in case it was renamed
                    name
                })
            }
            // use current name because either --no-xattr is set,
            // xattr is None, or getting xattr on file (like ._ files) errors
            Ok(_) | Err(_) => Ok(name),
        }
    }
}

impl<V: Nodelike> Tree<V> for PackTree<'_> {
    fn layer(&self) -> io::Result<Layer<'_, V, Self>> {
        let config = self.pack.config;

        Ok(match self.kind {
            Kind::Named => {
                let mut files = self.files()?;
                files.sort_unstable();

                // restoring the original names can change the order
                let mut entries = BTreeMap::new();
                for (name, path) in files {
                    let name = self.original_name(name, &path)?;
                    if let Some(tree) = self.pack.tree(path, self.depth + 1)? {
                        entries.insert(name, tree);
                    }
                }
                Layer::Map(entries.into_iter().collect())
            }
            Kind::List => {
                let mut files = self.files()?;
                // directories forced into being lists may have names that don't
                // start with integers; those go last
                files.sort_by_cached_key(|(name, _)| (ListIndex::of(name), name.clone()));

                let mut entries = Vec::with_capacity(files.len());
                for (_, path) in files {
                    if let Some(tree) = self.pack.tree(path, self.depth + 1)? {
                        entries.push(tree);
                    }
                }
                Layer::List(entries)
            }
            Kind::File(typ) => {
                let contents = fs::read(&self.path).map_err(|e| {
                    let path = self.path.display();
                    let msg = format!("Unable to read {path}: {e}");
                    io::Error::new(e.kind(), msg)
                })?;
                match String::from_utf8(contents) {
                    Ok(mut contents) if typ != Typ::Bytes => {
                        if config.add_newlines && contents.ends_with('\n') {
                            contents.truncate(contents.len() - 1);
                        }
                        Layer::Leaf(V::from_string(typ, contents, config))
                    }
                    Ok(contents) => Layer::Bytes(contents.into_bytes().into()),
                    Err(e) => Layer::Bytes(e.into_bytes().into()),
                }
            }
        })
    }

    fn is_map(&self) -> bool {
        match self.kind {
            Kind::Named => true,
            Kind::List | Kind::File(_) => false,
        }
    }
}

/// Packs a directory into the configured output.
fn run_pack(folder: PathBuf, config: &Config) -> io::Result<()> {
    let Some(mut writer) = config.output_writer(true)? else {
        return Ok(());
    };

    let pack = Pack::new(config, writer.temp_name().map(OsStr::to_owned));
    let Some(tree) = pack.tree(folder, 0)? else {
        return Ok(());
    };

    match config.output_format {
        Format::Json => JsonValue::write_tree(&tree, &mut writer, config),
        Format::Toml => TomlValue::write_tree(&tree, &mut writer, config),
        Format::Yaml => YamlValue::write_tree(&tree, &mut writer, config),
    }
    .and_then(|()| writer.commit())
    .map_err(|e| {
        let Config { output_format, .. } = config;
        let msg = format!("Unable to write {output_format} output: {e}");
        io::Error::new(e.kind(), msg)
    })
}

fn main() {
    let config = config_from_pack_args();

    let mount = match &config.mount {
        Some(mount) => mount,
        None => {
            error!("You must specify a directory to pack.");
            std::process::exit(ERROR_STATUS_CLI);
        }
    };

    let folder = PathBuf::from(mount);

    if let Err(e) = time_ns!("writing", run_pack(folder, &config), config.timing) {
        error!("{e}");
        std::process::exit(ERROR_STATUS_FUSE);
    }
}
