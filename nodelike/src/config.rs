use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::PathBuf;
use std::str::FromStr;

use crate::Format;
use crate::output::OutputWriter;
use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use clap_complete::{Shell, generate};
use tracing::{debug, warn};
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

pub const ERROR_STATUS_FUSE: i32 = 1;
pub const ERROR_STATUS_CLI: i32 = 2;

/// The possible formats.
pub const POSSIBLE_FORMATS: [&str; 3] = ["json", "toml", "yaml"];

/// The possible name munging policies.
pub const MUNGE_POLICIES: [&str; 2] = ["filter", "rename"];

/// Common clap configuration
pub fn cli_base(name: impl Into<clap::builder::Str>) -> clap::Command {
    Command::new(name)
        .arg(
            Arg::new("SHELL")
                .help("Generate shell completions (and exit)")
                .long("completions")
                .value_name("SHELL")
                .value_parser(value_parser!(Shell)),
        )
        .arg(
            Arg::new("QUIET")
                .help("Quiet mode (turns off all errors and warnings, enables `--no-output`)")
                .long("quiet")
                .short('q')
                .overrides_with("DEBUG")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("TIMING")
                .help("Emit timing information on stderr in an 'event,time' format; time is in nanoseconds")
                .long("time")
                .action(ArgAction::SetTrue)
        )
        .arg(
            Arg::new("DEBUG")
                .help("Give debug output on stderr")
                .long("debug")
                .short('d')
                .action(ArgAction::SetTrue)
        )
        .arg(
            Arg::new("NOXATTR")
                .help("Don't use extended attributes to track metadata (see `man xattr`)")
                .long("no-xattr")
                .action(ArgAction::SetTrue)

        )
        .arg(
            Arg::new("MUNGE")
                .help("Set the name munging policy; applies to '.', '..', empty names, and names with NUL and '/' in them")
                .long("munge")
                .value_name("MUNGE")
                .default_value("rename")
                .value_parser(MUNGE_POLICIES)
        )
        .arg(
            Arg::new("EXACT")
                .help("Don't add newlines to the end of values that don't already have them (or strip them when loading)")
                .long("exact")
                .action(ArgAction::SetTrue)

        )
        .arg(
            Arg::new("STRICT")
                .help("Strictly conform to format specifications (disables empty-file detection; empty JSON files will produce parse errors)")
                .long("strict")
                .action(ArgAction::SetTrue)
        )
}

/// Configuration information
///
/// See `cli.rs` for information on the actual command-line options; see
/// `Config::from_args` for how those connect to this structure.
///
/// NB I know this arrangement sucks, but `clap`'s automatic stuff isn't
/// adequate to express what I want here. Command-line interfaces are hard. 😢
#[derive(Debug)]
pub struct Config {
    pub input_format: Format,
    pub output_format: Format,
    pub eager: bool,
    pub uid: u32,
    pub gid: u32,
    pub filemode: u16,
    pub dirmode: u16,
    pub add_newlines: bool,
    pub pad_element_names: bool,
    pub allow_xattr: bool,
    pub keep_macos_xattr_file: bool,
    pub symlink: Symlink,
    pub max_depth: Option<u32>,
    pub allow_symlink_escape: bool,
    pub munge: Munge,
    pub read_only: bool,
    pub input: Input,
    pub output: Output,
    pub swap: bool,
    pub pretty: bool,
    pub timing: bool,
    pub mount: Option<PathBuf>,
    pub cleanup_mount: bool,
    pub strict: bool,
}

#[derive(Debug)]
pub enum Input {
    Stdin,
    File(PathBuf),
    Empty,
}

impl std::fmt::Display for Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> Result<(), std::fmt::Error> {
        match self {
            Input::Empty => write!(f, "<empty>"),
            Input::Stdin => write!(f, "<stdin>"),
            Input::File(file) => write!(f, "{}", file.display()),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Output {
    Quiet,
    Stdout,
    File(PathBuf),
}

#[derive(Debug)]
pub enum Munge {
    Rename,
    Filter,
}

impl std::fmt::Display for Munge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> Result<(), std::fmt::Error> {
        match self {
            Munge::Rename => write!(f, "rename"),
            Munge::Filter => write!(f, "filter"),
        }
    }
}

impl FromStr for Munge {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, ()> {
        let s = s.trim().to_lowercase();

        if s == "rename" {
            Ok(Munge::Rename)
        } else if s == "filter" {
            Ok(Munge::Filter)
        } else {
            Err(())
        }
    }
}

#[derive(Debug)]
pub enum Symlink {
    NoFollow,
    Follow,
}

impl Config {
    pub fn from_cli(mut cmd: Command) -> (Self, ArgMatches) {
        let args = cmd.get_matches_mut();
        let name = cmd.get_name().to_string();
        let mut config = Config::default();

        // TODO 2021-07-06 good candidate for a subcommand
        if let Some(generator) = args.get_one::<Shell>("SHELL").copied() {
            generate(generator, &mut cmd, name, &mut std::io::stdout());
            std::process::exit(0);
        }

        if !args.get_flag("QUIET") {
            // the command name doubles as the binary's crate name (ffs, pack, unpack)
            let filter_layer = EnvFilter::try_from_default_env().unwrap_or_else(|_e| {
                let level = if args.get_flag("DEBUG") {
                    "debug"
                } else {
                    "warn"
                };
                EnvFilter::new(format!("{name}={level},nodelike={level}"))
            });
            // color only on a terminal, so redirected logs are plain text
            let fmt_layer = tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()));
            tracing_subscriber::registry()
                .with(filter_layer)
                .with(fmt_layer)
                .init();
        }

        config.timing = args.get_flag("TIMING");
        config.add_newlines = !args.get_flag("EXACT");
        config.allow_xattr = !args.get_flag("NOXATTR");
        config.strict = args.get_flag("STRICT");

        // munging policy
        config.munge = match args.get_one::<String>("MUNGE") {
            None => Munge::Filter,
            Some(s) => match str::parse(s) {
                Ok(munge) => munge,
                Err(_) => {
                    warn!("Invalid `--munge` mode '{s}', using 'rename'.");
                    Munge::Rename
                }
            },
        };

        (config, args)
    }

    pub fn valid_name(&self, s: &str) -> bool {
        !s.is_empty() && s != "." && s != ".." && !s.contains('\0') && !s.contains('/')
    }

    fn normalize_name(&self, s: &str) -> String {
        if s.is_empty() {
            "_".into()
        } else if s == "." {
            "_.".into()
        } else if s == ".." {
            "_..".into()
        } else {
            s.replace('\0', "_NUL_").replace('/', "_SLASH_")
        }
    }

    /// Finds a valid filename for each field of a map, or drops the field,
    /// depending on `munge`. Fields that had to be renamed come with their
    /// original names.
    pub fn munge_names<V>(&self, fields: Vec<(String, V)>) -> Vec<(String, Option<String>, V)> {
        // new names mustn't clash with any of the others, even later ones
        let mut taken = HashSet::new();
        if fields.iter().any(|(field, _)| !self.valid_name(field)) {
            taken.extend(fields.iter().map(|(field, _)| field.clone()));
        }

        let mut munged = Vec::with_capacity(fields.len());
        for (field, value) in fields {
            if self.valid_name(&field) {
                munged.push((field, None, value));
                continue;
            }

            match self.munge {
                Munge::Rename => {
                    let mut name = self.normalize_name(&field);
                    while !taken.insert(name.clone()) {
                        name.push('_');
                    }
                    munged.push((name, Some(field), value));
                }
                Munge::Filter => warn!("skipping '{field}'"),
            }
        }
        munged
    }

    #[cfg(target_os = "macos")]
    fn platform_ignored_file(&self, s: &str) -> bool {
        !self.keep_macos_xattr_file && s.starts_with("._")
    }

    #[cfg(target_os = "linux")]
    fn platform_ignored_file(&self, _s: &str) -> bool {
        false
    }

    /// Returns `true` for filenames that should not be serialized back.
    ///
    /// By default, this includes `.` and `..` (though neither of these occur in
    /// `FS` as `Inode`s). On macOS, filenames starting with `._` are ignored,
    /// as well---these are where macOS will store extended attributes on
    /// filesystems that don't support them.
    pub fn ignored_file(&self, s: &str) -> bool {
        s == "." || s == ".." || self.platform_ignored_file(s)
    }

    /// Generate a reader for input
    ///
    /// A return of `None` means to start from an empty named directory.
    /// When `--strict` is not set, a file with nothing in it is treated as empty.
    pub fn input_reader(&self) -> io::Result<Option<Box<dyn io::Read>>> {
        match &self.input {
            Input::Stdin => Ok(Some(Box::new(io::stdin()))),
            Input::File(file) => {
                let fmt = self.input_format;
                let file = File::open(file).map_err(|e| {
                    let path = file.display();
                    let msg = format!("Unable to open {path} for {fmt} input: {e}");
                    io::Error::new(e.kind(), msg)
                })?;

                // we can't go by the file's length, which is 0 for (say) pipes
                let mut reader = BufReader::new(file);
                if !self.strict && reader.fill_buf().is_ok_and(<[u8]>::is_empty) {
                    debug!("Empty file detected, treating as empty input");
                    return Ok(None);
                }
                Ok(Some(Box::new(reader)))
            }
            Input::Empty => Ok(None),
        }
    }

    /// Generate a writer for output
    ///
    /// A return of `None` means no output should be provided. The output isn't
    /// saved until you call `OutputWriter::commit`.
    ///
    /// When the output is a named pipe that nothing is reading, `wait` says
    /// whether to wait for a reader or return an error.
    pub fn output_writer(&self, wait: bool) -> io::Result<Option<OutputWriter>> {
        match &self.output {
            Output::Stdout => {
                debug!("outputting on STDOUT");
                Ok(Some(OutputWriter::stdout()))
            }
            Output::File(path) => {
                debug!("output {}", path.display());
                let writer = OutputWriter::file(path, self.swap, wait).map_err(|e| {
                    let path = path.display();
                    let msg = format!("Unable to open {path} for output: {e}");
                    io::Error::new(e.kind(), msg)
                })?;
                Ok(Some(writer))
            }
            Output::Quiet => {
                debug!("no output path, skipping");
                Ok(None)
            }
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            input_format: Format::Json,
            output_format: Format::Json,
            eager: false,
            uid: 501,
            gid: 501,
            filemode: 0o644,
            dirmode: 0o755,
            add_newlines: true,
            pad_element_names: true,
            allow_xattr: true,
            keep_macos_xattr_file: false,
            symlink: Symlink::NoFollow,
            max_depth: None,
            allow_symlink_escape: false,
            munge: Munge::Rename,
            read_only: false,
            input: Input::Stdin,
            output: Output::Stdout,
            swap: true,
            pretty: false,
            timing: false,
            mount: None,
            cleanup_mount: false,
            strict: false,
        }
    }
}
