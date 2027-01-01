use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use fuser::{Errno, INodeNo, Notifier};
#[cfg(target_os = "linux")]
use fuser::{
    FileAttr, FileType, Filesystem, InitFlags, KernelConfig, Mode, ReplyAttr, ReplyBmap,
    ReplyCopyFileRange, ReplyCreate, ReplyData, ReplyDirectory, ReplyDirectoryPlus, ReplyEmpty,
    ReplyEntry, ReplyIoctl, ReplyLock, ReplyLseek, ReplyOpen, ReplyStatfs, ReplyWrite, ReplyXattr,
    Request, SecurityContext, SetAttr, TimeOrNow,
};

use tracing::{debug, error, info, instrument, warn};

use nodelike::config::{Config, Input, Munge, Output};
use nodelike::list_index::ListIndex;
use nodelike::output::follow_symlinks;
use nodelike::time_ns;
use nodelike::{Format, Layer, Node, Nodelike, Tree, Typ, json, toml, yaml};

/// A filesystem `FS` is just a vector of nullable inodes, where the index is
/// the inode number.
///
/// NB that inode 0 is always invalid.
#[derive(Debug)]
pub struct FS<V: Nodelike> {
    pub state: Arc<Mutex<FSState<V>>>,
}

#[derive(Debug)]
pub struct FSState<V: Nodelike> {
    /// Vector of nullable inodes; the index is the inode number.
    ///
    /// We never reuse inode numbers, so the slots of old inodes stay around;
    /// boxing the inodes keeps those slots small.
    inodes: Vec<Option<Box<INode<V>>>>,
    /// Configuration, which determines various file attributes.
    config: Arc<Config>,
    /// Dirty bit: set to `true` when there are changes we haven't written
    dirty: bool,
    /// Synced bit: set to `true` if syncing has happened since we last read the input
    synced: bool,
}

/// Default TTL on information passed to the OS, which caches responses.
const TTL: Duration = Duration::from_secs(300);

/// An inode, the core structure in the filesystem.
#[derive(Debug)]
pub struct INode<V: Nodelike> {
    /// Inode number of the parent of the current inode.
    ///
    /// For the root, it will be `FUSE_ROOT_ID`, i.e., itself.
    pub parent: INodeNo,
    /// Inode number of this node. Will not be 0.
    pub inum: INodeNo,
    /// User ID of the owner
    pub uid: u32,
    /// Group ID of the owner,
    pub gid: u32,
    /// Mode of this inode. Defaults to values set in `FS.config`, but calls to
    /// `mknod` and `mkdir` and `setattr` (as `chmod`) can change this.
    pub mode: u16,
    /// Time of last access
    pub atime: SystemTime,
    /// Time of last modification
    pub mtime: SystemTime,
    /// Time of last change
    pub ctime: SystemTime,
    /// Time of creation (macOS only)
    pub crtime: SystemTime,
    /// The actual file contents.
    pub entry: Entry<V>,
    /// How many times we've given this inode to the kernel, less the times it
    /// has told us to `forget` it. Until that's 0, the kernel can still use it.
    lookups: u64,
    /// Whether this inode has been deleted, i.e., is in no directory.
    deleted: bool,
}

/// File contents. Either a `File` containing bytes or a `Directory`, mapping
/// names to entries (see `DirEntry`)
///
/// Directories come in two kinds (per `DirType`): `DirType::Named` directories
/// are conventional mappings of names to entries, but `DirType::List`
/// directories only use name in the filesystem, and most of those names will be
/// generated (see `format::fs_from_value`). When writing a `DirType::List`
/// directory back out, only the sort order of the name matters.
#[derive(Debug)]
pub enum Entry<V: Nodelike> {
    // TODO 2021-06-14 need a 'written' flag to determine whether or not to
    // strip newlines during writeback
    File(Typ, Vec<u8>),
    Directory(DirType, BTreeMap<String, DirEntry>),
    Lazy(V),
}

/// Directory entries. We record the kind and inode (for faster
/// `Filesystem::readdir`).
#[derive(Clone, Debug)]
pub struct DirEntry {
    pub kind: FileType,
    /// When loading from certain map types, names might get munged.
    /// We store the original name here so we can restore it appropriately.
    ///
    /// If the file is renamed, we'll drop the original name.
    pub original_name: Option<String>,
    pub inum: INodeNo,
}

#[derive(Debug)]
pub enum DirType {
    Named,
    List,
}

#[derive(Debug)]
#[allow(dead_code)] // better to have it saved for debugging!
enum FSError {
    NoSuchInode(INodeNo),
    InvalidInode(INodeNo),
}

impl<V: Nodelike> FS<V> {
    pub fn new(config: Config) -> io::Result<Self> {
        info!("loading");

        let root = read_input(&config)?;

        // don't bother with any locks until we've kicked things off
        let mut state = FSState::new(config);
        state.set_root(root);

        let state = Arc::new(Mutex::new(state));
        Ok(Self { state })
    }
}

/// Reads the root of the filesystem. A return of `None` means to start from an
/// empty named directory.
fn read_input<V: Nodelike>(config: &Config) -> io::Result<Option<V>> {
    let Some(reader) = config.input_reader()? else {
        return Ok(None);
    };

    let Config {
        input,
        input_format,
        timing,
        ..
    } = config;
    let v = time_ns!("reading", V::from_reader(reader), *timing).map_err(|e| {
        let msg = format!("Unable to read {input} as {input_format}: {e}");
        io::Error::new(e.kind(), msg)
    })?;
    if !v.is_dir() {
        return Err(io::Error::other(format!(
            "The root of the filesystem must be a directory, but '{v}' only generates a single file."
        )));
    }

    Ok(Some(v))
}

/// Replaces everything in a mounted filesystem by reading the input again.
///
/// On an error (including when there are unsaved changes), nothing changes.
pub fn reload<V: Nodelike>(state: &Mutex<FSState<V>>, notifier: &Notifier) -> io::Result<()> {
    let config = state.lock().unwrap().config.clone();
    match &config.input {
        // opening (say) a named pipe could block forever
        Input::File(path) if std::fs::metadata(path).is_ok_and(|meta| !meta.is_file()) => {
            let path = path.display();
            return Err(io::Error::other(format!("{path} isn't a regular file")));
        }
        Input::File(_) => (),
        Input::Stdin | Input::Empty => {
            return Err(io::Error::other("there is no input file"));
        }
    }

    // this can be slow, so don't hold the lock
    let root = read_input(&config)?;

    let old_names = {
        let mut state = state.lock().unwrap();
        if state.dirty {
            return Err(io::Error::other(
                "there are unsaved changes (SIGUSR2 writes them)",
            ));
        }
        state.set_root(root)
    };

    // The kernel caches what we've told it for `TTL`. We can't hold the lock
    // here: the kernel may be waiting for us to answer another request before
    // it can handle these.
    for name in old_names {
        if let Err(e) = notifier.inval_entry(INodeNo::ROOT, OsStr::new(&name)) {
            debug!("couldn't invalidate '{name}': {e}");
        }
    }
    notifier.inval_inode(INodeNo::ROOT, 0, 0)
}

/// Writes the output while the filesystem is still mounted.
///
/// We hold the lock while writing, so this can't write to the filesystem itself
/// or wait for something to read the output. `device` is the filesystem's own
/// device number.
pub fn save<V: Nodelike>(state: &Mutex<FSState<V>>, device: Option<u64>) -> io::Result<()> {
    let config = state.lock().unwrap().config.clone();
    if let Output::File(output) = &config.output {
        let path = output.display();
        let file = follow_symlinks(output);
        let dir = file.parent().unwrap_or(&file);
        let meta = std::fs::metadata(dir).map_err(|e| {
            let msg = format!("Unable to open {path} for output: {e}");
            io::Error::new(e.kind(), msg)
        })?;
        if Some(meta.dev()) == device {
            return Err(io::Error::other(format!(
                "{path} is under the mountpoint; unmount to save"
            )));
        }
    }

    state.lock().unwrap().write(false)
}

impl<V: Nodelike> FSState<V> {
    /// Starts without a root; use `set_root` to add one.
    fn new(config: Config) -> Self {
        let mut inodes = Vec::with_capacity(1024);
        inodes.push(None); // always invalid
        inodes.push(None); // the root

        Self {
            inodes,
            config: Arc::new(config),
            dirty: false,
            synced: false,
        }
    }

    /// Replaces the whole filesystem, returning the names that were in the old
    /// root directory (if there was one). `None` means an empty named directory.
    ///
    /// The old inodes are gone, so using a file that was opened before is an
    /// error (unless the kernel has cached its contents). We don't reuse their
    /// numbers, which the kernel may still have.
    fn set_root(&mut self, root: Option<V>) -> Vec<String> {
        let entry = match root {
            Some(v) => Entry::Lazy(v),
            None => Entry::Directory(DirType::Named, BTreeMap::new()),
        };
        let root = INode::new(INodeNo::ROOT, INodeNo::ROOT, entry, &self.config);

        let old_root = self.inodes[INodeNo::ROOT.0 as usize].replace(Box::new(root));
        for inode in self.inodes.iter_mut().skip(INodeNo::ROOT.0 as usize + 1) {
            *inode = None;
        }

        time_ns!(
            "loading",
            {
                if self.config.eager {
                    self.resolve_nodes_transitively(INodeNo::ROOT)
                        .expect("resolve_nodes_transitively");
                } else {
                    // kick start the root directory
                    self.resolve_node(INodeNo::ROOT).expect("resolve_node");
                }
            },
            self.config.timing
        );

        self.dirty = false;
        self.synced = false;

        match old_root.map(|inode| inode.entry) {
            Some(Entry::Directory(_, files)) => files.into_keys().collect(),
            _ => Vec::new(),
        }
    }

    fn fresh_inode(
        &mut self,
        parent: INodeNo,
        entry: Entry<V>,
        uid: u32,
        gid: u32,
        mode: u32,
    ) -> INodeNo {
        let inum = INodeNo(self.inodes.len() as u64);
        let mode = (mode & 0o777) as u16;

        let inode = INode::with_mode(parent, inum, entry, uid, gid, mode);
        self.inodes.push(Some(Box::new(inode)));

        inum
    }

    #[instrument(level = "debug", skip(self))]
    fn resolve_node(&mut self, inum: INodeNo) -> Result<Option<Vec<INodeNo>>, FSError> {
        debug!("called");

        let idx = inum.0 as usize;

        if idx >= self.inodes.len() || idx == 0 {
            return Err(FSError::NoSuchInode(inum));
        }

        {
            let inode = match self.inodes[idx].as_ref() {
                Some(inode) => inode,
                None => return Err(FSError::InvalidInode(inum)),
            };
            match inode.entry {
                Entry::Directory(..) | Entry::File(..) => return Ok(Option::None),
                Entry::Lazy(..) => {}
            }
        }

        // Take ownership of the inode so we can move the lazy value out without
        // needing Default. The slot is temporarily None while we build children.
        let mut inode = self.inodes[idx].take().unwrap();
        let uid = inode.uid;
        let gid = inode.gid;
        let v = match inode.entry {
            Entry::Lazy(v) => v,
            _ => return Err(FSError::InvalidInode(inum)),
        };

        let (entry, new_nodes) = match v.node(&self.config) {
            Node::Bytes(b) => (Entry::File(Typ::Bytes, b), Option::None),
            Node::String(t, s) => (Entry::File(t, s.into_bytes()), Option::None),
            Node::List(vs) => {
                let mut children = BTreeMap::new();
                let num_elts = vs.len() as f64;
                let width = num_elts.log10().ceil() as usize;

                let mut new_nodes = Vec::with_capacity(vs.len());
                for (i, child) in vs.into_iter().enumerate() {
                    // TODO 2021-06-08 ability to add prefixes
                    let name = if self.config.pad_element_names {
                        format!("{i:0width$}")
                    } else {
                        format!("{i}")
                    };

                    let kind = filetype_for(&child);
                    let child_id = self.fresh_inode(
                        inum,
                        Entry::Lazy(child),
                        uid,
                        gid,
                        mode(&self.config, kind) as u32,
                    );

                    children.insert(
                        name,
                        DirEntry {
                            kind,
                            original_name: None,
                            inum: child_id,
                        },
                    );
                    new_nodes.push(child_id)
                }

                (
                    Entry::Directory(DirType::List, children),
                    Option::Some(new_nodes),
                )
            }
            Node::Map(fvs) => {
                let mut children = BTreeMap::new();
                let mut new_nodes = Vec::with_capacity(fvs.len());
                for (name, original_name, child) in self.config.munge_names(fvs) {
                    let kind = filetype_for(&child);
                    let child_id = self.fresh_inode(
                        inum,
                        Entry::Lazy(child),
                        uid,
                        gid,
                        mode(&self.config, kind) as u32,
                    );
                    if let Some(original) = &original_name {
                        info!("renamed {original} to {name} (inode {child_id} with parent {inum})");
                    }

                    children.insert(
                        name,
                        DirEntry {
                            kind,
                            original_name,
                            inum: child_id,
                        },
                    );

                    new_nodes.push(child_id);
                }

                (
                    Entry::Directory(DirType::Named, children),
                    Option::Some(new_nodes),
                )
            }
        };

        inode.entry = entry;
        self.inodes[idx] = Some(inode);

        if let Some(nodes) = &new_nodes {
            let count = nodes.len();
            debug!("{count} new nodes");
        }

        Ok(new_nodes)
    }

    fn resolve_nodes_transitively(&mut self, inum: INodeNo) -> Result<(), FSError> {
        let mut worklist = match self.resolve_node(inum)? {
            Some(nodes) => nodes,
            None => return Ok(()),
        };

        while let Some(node) = worklist.pop() {
            if let Some(nodes) = self.resolve_node(node)? {
                worklist.extend(nodes);
            }
        }

        Ok(())
    }

    fn get(&mut self, inum: INodeNo) -> Result<&INode<V>, FSError> {
        let _new_nodes = self.resolve_node(inum)?;

        let idx = inum.0 as usize;

        if idx >= self.inodes.len() || idx == 0 {
            return Err(FSError::NoSuchInode(inum));
        }

        match &self.inodes[idx] {
            None => Err(FSError::InvalidInode(inum)),
            Some(inode) => Ok(inode),
        }
    }

    fn get_mut(&mut self, inum: INodeNo) -> Result<&mut INode<V>, FSError> {
        let _new_nodes = self.resolve_node(inum)?;

        let idx = inum.0 as usize;

        if idx >= self.inodes.len() {
            return Err(FSError::NoSuchInode(inum));
        }

        match self.inodes.get_mut(idx) {
            Some(Some(inode)) => Ok(inode),
            _ => Err(FSError::InvalidInode(inum)),
        }
    }

    /// Replies with an inode, which the kernel can then use until it `forget`s it.
    fn reply_entry(&mut self, inum: INodeNo, reply: ReplyEntry) {
        match self.get_mut(inum) {
            Err(_e) => reply.error(Errno::ENOENT),
            Ok(inode) => {
                inode.lookups += 1;
                reply.entry(&TTL, &inode.attr(), fuser::Generation(0));
            }
        }
    }

    /// Notes that an inode was removed from its directory. If it's still open,
    /// it stays around until the kernel is done with it.
    fn delete(&mut self, inum: INodeNo) {
        if let Some(Some(inode)) = self.inodes.get_mut(inum.0 as usize) {
            inode.deleted = true;
        }
        self.forget(inum, 0);
    }

    /// Notes that the kernel has dropped `lookups` references to an inode,
    /// freeing the inode if it was deleted and there are none left.
    fn forget(&mut self, inum: INodeNo, lookups: u64) {
        // reloading frees inodes the kernel still knows about
        let Some(slot) = self.inodes.get_mut(inum.0 as usize) else {
            return;
        };
        let Some(inode) = slot else {
            return;
        };

        inode.lookups = inode.lookups.saturating_sub(lookups);
        if inode.deleted && inode.lookups == 0 {
            *slot = None;
        }
    }

    fn check_access(&self, req: &Request) -> bool {
        req.uid() == Some(0) || req.uid() == Some(self.config.uid)
    }

    /// Tries to synchronize the in-memory `FS` with its on-disk representation.
    ///
    /// Depending on output conventions and the state of the `FS`, nothing may
    /// happen. In particular:
    ///
    ///   - if a sync has happened before and the `FS` isn't dirty, nothing will
    ///     happen (to prevent pointless writes)
    ///
    ///   - if `self.config.output == Output::Stdout` and `last_sync == false`,
    ///     nothing will happen (to prevent redundant writes to STDOUT)
    #[instrument(level = "debug", skip(self), fields(synced = self.synced, dirty = self.dirty))]
    pub fn sync(&mut self, last_sync: bool) -> io::Result<()> {
        info!("called");

        if self.synced && !self.dirty {
            info!("skipping sync; already synced and not dirty");
            return Ok(());
        }

        match self.config.output {
            Output::Stdout if !last_sync => {
                info!("skipping sync; not last sync, using stdout");
                return Ok(());
            }
            _ => (),
        };

        self.write(true)
    }

    /// Writes the output, whether or not anything has changed. See
    /// `Config::output_writer` for `wait`.
    fn write(&mut self, wait: bool) -> io::Result<()> {
        self.save(wait)?;
        self.dirty = false;
        self.synced = true;
        Ok(())
    }

    /// Is everything written?
    pub fn is_saved(&self) -> bool {
        self.synced && !self.dirty
    }

    /// Actually output results, using `self.config.output`.
    ///
    /// We don't resolve lazy nodes: they're written as they are when the input
    /// and output formats are the same, and converted as we go otherwise.
    fn save(&self, wait: bool) -> io::Result<()> {
        let config = &self.config;
        let Some(mut writer) = config.output_writer(wait)? else {
            return Ok(());
        };

        time_ns!(
            "writing",
            if config.input_format == config.output_format {
                V::write_tree(&self.tree(Some(|v| v)), &mut writer, config)
            } else {
                match config.output_format {
                    Format::Json => json::Value::write_tree(&self.tree(None), &mut writer, config),
                    Format::Toml => toml::Value::write_tree(&self.tree(None), &mut writer, config),
                    Format::Yaml => yaml::Value::write_tree(&self.tree(None), &mut writer, config),
                }
            }
            .and_then(|()| writer.commit()),
            config.timing
        )
    }

    fn tree<U>(&self, same_format: Option<fn(&V) -> &U>) -> SaveTree<'_, V, U> {
        SaveTree {
            state: self,
            node: SaveNode::Inode(INodeNo::ROOT),
            same_format,
        }
    }
}

/// Part of the filesystem, to be written out as a value of type `U`.
struct SaveTree<'a, V: Nodelike, U> {
    state: &'a FSState<V>,
    node: SaveNode<'a, V>,
    /// How to write a lazy node as it is, if the formats are the same.
    same_format: Option<fn(&V) -> &U>,
}

enum SaveNode<'a, V: Nodelike> {
    Inode(INodeNo),
    /// Something inside of a lazy node.
    Value(V::Ref<'a>),
}

impl<'a, V: Nodelike, U: Nodelike> SaveTree<'a, V, U> {
    fn child(&self, node: SaveNode<'a, V>) -> Self {
        SaveTree { node, ..*self }
    }

    fn is_ignored(&self, name: &str) -> bool {
        let ignored = self.state.config.ignored_file(name);
        if ignored {
            warn!("skipping ignored file '{name}'");
        }
        ignored
    }

    fn text<'b>(&self, typ: Typ, contents: &str) -> Layer<'b, U, Self> {
        let config = &self.state.config;
        let contents = match contents.strip_suffix('\n') {
            Some(stripped) if config.add_newlines => stripped,
            _ => contents,
        };
        Layer::Leaf(U::from_string(typ, contents.into(), config))
    }

    /// Converts a value to the output format. This should have the same result
    /// as resolving it and then saving that.
    fn convert<'b>(&self, value: V::Ref<'a>) -> Layer<'b, U, Self> {
        let config = &self.state.config;
        match V::node_ref(value, config) {
            Node::String(typ, contents) => self.text(typ, &contents),
            Node::Bytes(contents) => Layer::Bytes(contents.into()),
            Node::List(vs) => Layer::List(
                vs.into_iter()
                    .map(|v| self.child(SaveNode::Value(v)))
                    .collect(),
            ),
            Node::Map(fvs) => {
                let mut files = BTreeMap::new();
                for (name, v) in fvs {
                    if config.valid_name(&name) {
                        if self.is_ignored(&name) {
                            continue;
                        }
                    } else {
                        match config.munge {
                            Munge::Rename => (),
                            Munge::Filter => {
                                warn!("skipping '{name}'");
                                continue;
                            }
                        }
                    }
                    files.insert(name, self.child(SaveNode::Value(v)));
                }
                Layer::Map(files.into_iter().collect())
            }
        }
    }
}

impl<V: Nodelike, U: Nodelike> Tree<U> for SaveTree<'_, V, U> {
    fn layer(&self) -> io::Result<Layer<'_, U, Self>> {
        let inum = match self.node {
            SaveNode::Inode(inum) => inum,
            SaveNode::Value(v) => return Ok(self.convert(v)),
        };

        let inode = self.state.inodes[inum.0 as usize].as_ref().unwrap();
        Ok(match &inode.entry {
            Entry::Lazy(v) => match self.same_format {
                Some(same_format) => Layer::Value(same_format(v).as_ref()),
                None => self.convert(v.as_ref()),
            },
            Entry::File(typ, contents) => match str::from_utf8(contents) {
                Ok(contents) if *typ != Typ::Bytes => self.text(*typ, contents),
                // TODO 2021-06-24 trim?
                Ok(_) | Err(_) => Layer::Bytes(contents.into()),
            },
            Entry::Directory(DirType::List, files) => {
                let mut files = files.iter().collect::<Vec<_>>();
                // ordered by the numbers at the start of their names; see `ListIndex`
                files.sort_by_cached_key(|(name, _)| (ListIndex::of(name), name.to_string()));
                Layer::List(
                    files
                        .into_iter()
                        .filter(|(name, _)| !self.is_ignored(name))
                        .map(|(_, entry)| self.child(SaveNode::Inode(entry.inum)))
                        .collect(),
                )
            }
            Entry::Directory(DirType::Named, files) => {
                // restoring the original names can change the order
                let files = files
                    .iter()
                    .filter(|(name, _)| !self.is_ignored(name))
                    .map(|(name, entry)| {
                        let name = entry.original_name.as_ref().unwrap_or(name);
                        (name.clone(), self.child(SaveNode::Inode(entry.inum)))
                    })
                    .collect::<BTreeMap<_, _>>();
                Layer::Map(files.into_iter().collect())
            }
        })
    }

    fn is_map(&self) -> bool {
        match self.node {
            SaveNode::Inode(inum) => {
                match &self.state.inodes[inum.0 as usize].as_ref().unwrap().entry {
                    Entry::Lazy(v) => V::is_map(v.as_ref()),
                    Entry::Directory(DirType::Named, _) => true,
                    Entry::Directory(DirType::List, _) | Entry::File(..) => false,
                }
            }
            SaveNode::Value(v) => V::is_map(v),
        }
    }
}

impl<V: Nodelike> INode<V> {
    pub fn new(parent: INodeNo, inum: INodeNo, entry: Entry<V>, config: &Config) -> Self {
        let mode = mode(config, entry.kind());
        let uid = config.uid;
        let gid = config.gid;
        INode::with_mode(parent, inum, entry, uid, gid, mode)
    }

    pub fn with_mode(
        parent: INodeNo,
        inum: INodeNo,
        entry: Entry<V>,
        uid: u32,
        gid: u32,
        mode: u16,
    ) -> Self {
        let now = SystemTime::now();

        INode {
            parent,
            inum,
            uid,
            gid,
            mode,
            entry,
            atime: now,
            crtime: now,
            ctime: now,
            mtime: now,
            lookups: 0,
            deleted: false,
        }
    }

    /// Gets the `FileAttr` of a given `Inode`. Some of this is computed each
    /// time: the size, the kind, permissions, and number of hard links.
    pub fn attr(&self) -> FileAttr {
        let size = self.entry.size();
        let kind = self.entry.kind();

        let nlink: u32 = match &self.entry {
            Entry::Directory(_, files) => {
                2 + files
                    .iter()
                    .filter(|(_, de)| de.kind == FileType::Directory)
                    .count() as u32
            }
            Entry::File(..) => 1,
            Entry::Lazy(..) => panic!("unresolved lazy value in Inode::attr"),
        };

        FileAttr {
            ino: self.inum,
            atime: self.atime,
            crtime: self.crtime,
            ctime: self.ctime,
            mtime: self.mtime,
            nlink,
            size,
            blksize: 1,
            blocks: size,
            kind,
            uid: self.uid,
            gid: self.gid,
            perm: self.mode,
            rdev: 0,
            flags: 0, // weird macOS thing
        }
    }
}

impl<V: Nodelike> Entry<V> {
    /// Computes the size of an entry
    ///
    /// Files are simply their length (not capacity)
    ///
    /// Directory size is informed by the object model:
    ///
    ///   - `DirType::List` directories are only their length (since names won't
    ///     matter)
    ///   - `DirType::Named` directories are the sum of the length of the
    ///     filenames
    pub fn size(&self) -> u64 {
        match self {
            Entry::File(_t, s) => s.len() as u64,
            Entry::Directory(DirType::Named, files) => {
                files.keys().map(|name| name.len() as u64).sum()
            }
            Entry::Directory(DirType::List, files) => files.len() as u64,
            Entry::Lazy(v) => v.size() as u64, // give an answer because we can... but should
        }
    }

    /// Determines the `FileType` of an `Entry`
    pub fn kind(&self) -> FileType {
        match self {
            Entry::File(..) => FileType::RegularFile,
            Entry::Directory(..) => FileType::Directory,
            Entry::Lazy(v) => filetype_for(v),
        }
    }

    pub fn typ(&self) -> String {
        match self {
            Entry::File(t, _) => t.to_string(),
            Entry::Directory(t, _) => t.to_string(),
            Entry::Lazy(_) => panic!("unresolved lazy value in Entry::typ"),
        }
    }

    /// Tries to set the type from a given string, returning `false` on an
    /// error.
    pub fn try_set_typ(&mut self, s: &str) -> bool {
        match self {
            Entry::File(typ, _) => match str::parse(s) {
                Ok(new_typ) => {
                    *typ = new_typ;
                    true
                }
                Err(..) => false,
            },
            Entry::Directory(typ, _) => match str::parse(s) {
                Ok(new_typ) => {
                    *typ = new_typ;
                    true
                }
                Err(..) => false,
            },
            Entry::Lazy(_) => todo!("Entry::try_set_typ"),
        }
    }
}

impl std::fmt::Display for DirType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> Result<(), std::fmt::Error> {
        write!(
            f,
            "{}",
            match self {
                DirType::List => "list",
                DirType::Named => "named",
            }
        )
    }
}

fn filetype_for(node: &dyn Nodelike) -> FileType {
    if node.is_dir() {
        FileType::Directory
    } else {
        FileType::RegularFile
    }
}

/// Determines the default mode of a file
fn mode(config: &Config, kind: FileType) -> u16 {
    if kind == FileType::Directory {
        config.dirmode
    } else {
        config.filemode
    }
}

impl FromStr for DirType {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, ()> {
        let s = s.trim().to_lowercase();

        if s == "list" || s == "array" {
            Ok(DirType::List)
        } else if s == "named"
            || s == "object"
            || s == "map"
            || s == "hash"
            || s == "dict"
            || s == "dictionary"
        {
            Ok(DirType::Named)
        } else {
            Err(())
        }
    }
}

// ENOATTR is deprecated on Linux, so we should use ENODATA
#[cfg(target_os = "linux")]
const ENOATTR: fuser::Errno = Errno::ENODATA;

impl<V: Nodelike + Clone + 'static> Filesystem for FS<V> {
    fn init(&mut self, _req: &Request, config: &mut KernelConfig) -> io::Result<()> {
        // If someone sets an attribute after we mount but before we're
        // initialized, the kernel sends the old request format, even though
        // we've agreed on the extended one. We don't need the extension,
        // so if we don't ask for it, we won't be surprised when we don't get
        // it.
        config.remove_capabilities(InitFlags::FUSE_SETXATTR_EXT);
        Ok(())
    }

    /// Synchronizes the `FS`, calling `FS::sync` with `last_sync == true`.
    #[instrument(level = "debug", skip(self))]
    fn destroy(&self) {
        info!("called");
        if let Err(e) = self.state.lock().unwrap().sync(true) {
            error!("Unable to save: {e}");
        }
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn statfs(&self, _req: &Request, _inode: INodeNo, reply: ReplyStatfs) {
        info!("called");
        reply.statfs(0, 0, 0, 0, 0, 1, 255, 0);
    }

    #[instrument(level = "debug", skip(self, req, reply))]
    fn access(&self, req: &Request, inum: INodeNo, mask: fuser::AccessFlags, reply: ReplyEmpty) {
        info!("called");
        if mask == fuser::AccessFlags::F_OK {
            reply.ok();
            return;
        }

        let mut state = self.state.lock().unwrap();
        match state.get(inum) {
            Ok(inode) => {
                // cribbed from https://github.com/cberner/fuser/blob/4639a490f4aa7dfe8a342069a761d4cf2bd8f821/examples/simple.rs#L1703-L1736
                let attr = inode.attr();
                let mode = attr.perm as i32;

                // TODO actually use the bitflags
                let mut mask = mask.bits();
                if req.uid() == Some(0) {
                    // root only allowed to exec if one of the X bits is set
                    mask &= libc::X_OK;
                    mask -= mask & (mode >> 6);
                    mask -= mask & (mode >> 3);
                    mask -= mask & mode;
                } else if req.uid() == Some(state.config.uid) {
                    mask -= mask & (mode >> 6);
                } else if req.gid() == Some(state.config.gid) {
                    mask -= mask & (mode >> 3);
                } else {
                    mask -= mask & mode;
                }

                if mask == 0 {
                    reply.ok();
                } else {
                    reply.error(Errno::EACCES);
                }
            }
            Err(_) => reply.error(Errno::ENOENT),
        }
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn lookup(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEntry) {
        info!("called");

        let mut state = self.state.lock().unwrap();
        let dir = match state.get(parent) {
            Err(_e) => {
                reply.error(Errno::ENOENT);
                return;
            }
            Ok(inode) => inode,
        };

        let filename = match name.to_str() {
            None => {
                reply.error(Errno::ENOENT);
                return;
            }
            Some(name) => name,
        };

        let inum = match &dir.entry {
            Entry::Directory(_kind, files) => match files.get(filename) {
                None => {
                    reply.error(Errno::ENOENT);
                    return;
                }
                Some(DirEntry { inum, .. }) => *inum,
            },
            _ => {
                reply.error(Errno::ENOTDIR);
                return;
            }
        };

        state.reply_entry(inum, reply);
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn getattr(
        &self,
        _req: &Request,
        ino: INodeNo,
        _fh: Option<fuser::FileHandle>,
        reply: ReplyAttr,
    ) {
        info!("called");

        let mut state = self.state.lock().unwrap();
        let file = match state.get(ino) {
            Err(_e) => {
                reply.error(Errno::ENOENT);
                return;
            }
            Ok(inode) => inode,
        };

        reply.attr(&TTL, &file.attr());
    }

    #[instrument(level = "debug", skip(self, req, reply, changes, _fh))]
    fn setattr(
        &self,
        req: &Request,
        ino: INodeNo,
        changes: SetAttr,
        _fh: Option<fuser::FileHandle>,
        _kill_suid_gid: bool, // we never set SUID/SGID bits
        reply: ReplyAttr,
    ) {
        info!("called");

        let SetAttr {
            mode,
            uid,
            gid,
            size,
            atime,
            mtime,
            ..
        } = changes;

        let mut state = self.state.lock().unwrap();
        if !state.check_access(req) {
            reply.error(Errno::EPERM);
            return;
        }

        if let Some(mode) = mode {
            let mode = mode.bits();
            info!("chmod to {mode:o}");

            if mode != mode & 0o777 {
                info!("truncating mode {mode:o} to {:o}", mode & 0o777);
            }
            let mode = mode & 0o777;

            match state.get_mut(ino) {
                Ok(inode) => {
                    inode.mode = mode;
                    reply.attr(&TTL, &inode.attr());
                    return;
                }
                Err(_) => {
                    reply.error(Errno::ENOENT);
                    return;
                }
            };
        }

        // cribbing from https://github.com/cberner/fuser/blob/13557921548930afd6b70e109521044fea98c23b/examples/simple.rs#L594-L639
        if uid.is_some() || gid.is_some() {
            info!("chown called with uid {uid:?} gid {gid:?}");

            // gotta be a member of the target group!
            if let Some(gid) = gid {
                let groups = req.uid().map(groups_for).unwrap_or_default();
                if req.uid() != Some(0) && !groups.contains(&gid) {
                    reply.error(Errno::EPERM);
                    return;
                }
            }

            let inode = match state.get_mut(ino) {
                Ok(inode) => inode,
                Err(_) => {
                    reply.error(Errno::ENOENT);
                    return;
                }
            };

            // non-root owner can only do noop uid changes
            if let Some(uid) = uid
                && req.uid() != Some(0)
                && !(uid == inode.uid && req.uid() == Some(inode.uid))
            {
                reply.error(Errno::EPERM);
                return;
            }

            // only owner may change the group
            if gid.is_some() && req.uid() != Some(0) && req.uid() != Some(inode.uid) {
                reply.error(Errno::EPERM);
                return;
            }

            // NB if we allowed SETUID/SETGID bits, we might need to clear them here
            if let Some(uid) = uid {
                inode.uid = uid;
            }

            if let Some(gid) = gid {
                inode.gid = gid;
            }

            inode.ctime = SystemTime::now();
            reply.attr(&TTL, &inode.attr());
            return;
        }

        if let Some(size) = size {
            info!("truncate() to {size}");

            match state.get_mut(ino) {
                Ok(inode) => match &mut inode.entry {
                    Entry::File(_t, contents) => {
                        if let Err(e) = try_grow(contents, 0, size) {
                            reply.error(e);
                            return;
                        }
                        contents.truncate(size as usize);
                        reply.attr(&TTL, &inode.attr());
                    }
                    Entry::Directory(..) => {
                        reply.error(Errno::EISDIR);
                        return;
                    }
                    Entry::Lazy(..) => panic!("unresolved lazy value found in setattr"),
                },
                Err(_) => {
                    reply.error(Errno::ENOENT);
                    return;
                }
            };

            state.dirty = true;
            return;
        }

        let now = SystemTime::now();
        let mut set_time = false;

        if let Some(atime) = atime {
            info!("setting atime");
            if !state.check_access(req) {
                reply.error(Errno::EPERM);
                return;
            }

            match state.get_mut(ino) {
                Ok(inode) => {
                    inode.atime = match atime {
                        TimeOrNow::Now => now,
                        TimeOrNow::SpecificTime(time) => time,
                    }
                }
                Err(_) => {
                    reply.error(Errno::ENOENT);
                    return;
                }
            }

            set_time = true;
        }

        if let Some(mtime) = mtime {
            info!("setting mtime");

            if !state.check_access(req) {
                reply.error(Errno::EPERM);
                return;
            }
            match state.get_mut(ino) {
                Ok(inode) => {
                    inode.mtime = match mtime {
                        TimeOrNow::Now => now,
                        TimeOrNow::SpecificTime(time) => time,
                    }
                }
                Err(_) => {
                    reply.error(Errno::ENOENT);
                    return;
                }
            }

            set_time = true;
        }

        if set_time {
            reply.attr(&TTL, &state.get(ino).unwrap().attr());
        } else {
            reply.error(Errno::ENOSYS);
        }
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn getxattr(&self, _req: &Request, ino: INodeNo, name: &OsStr, size: u32, reply: ReplyXattr) {
        info!("called");

        let mut state = self.state.lock().unwrap();
        if !state.config.allow_xattr {
            info!("disabled");
            reply.error(Errno::ENOSYS);
            return;
        }

        let file = match state.get(ino) {
            Err(_e) => {
                reply.error(Errno::EFAULT);
                return;
            }
            Ok(inode) => inode,
        };

        if name == "user.type" {
            let user_type = file.entry.typ().into_bytes();
            let actual_size = user_type.len() as u32;

            if size == 0 {
                reply.size(actual_size);
                return;
            } else if size < actual_size {
                reply.error(Errno::ERANGE);
                return;
            } else {
                reply.data(&user_type);
                return;
            }
        }

        reply.error(ENOATTR);
    }

    #[instrument(level = "debug", skip(self, req, reply, value, _flags, _position))]
    fn setxattr(
        &self,
        req: &Request,
        ino: INodeNo,
        name: &OsStr,
        value: &[u8],
        _flags: fuser::XattrFlags,
        _position: u32,
        _kill_sgid: bool, // we never set SUID/SGID bits
        reply: ReplyEmpty,
    ) {
        info!("called");

        let mut state = self.state.lock().unwrap();
        if !state.config.allow_xattr {
            reply.error(Errno::ENOSYS);
            return;
        }

        if !state.check_access(req) {
            reply.error(Errno::EPERM);
            return;
        }

        let file = match state.get_mut(ino) {
            Err(_e) => {
                reply.error(Errno::EFAULT);
                return;
            }
            Ok(inode) => inode,
        };

        if name == "user.type" {
            match std::str::from_utf8(value) {
                Err(_) => {
                    reply.error(Errno::EINVAL);
                }
                Ok(s) => {
                    if file.entry.try_set_typ(s) {
                        state.dirty = true;
                        reply.ok()
                    } else {
                        reply.error(Errno::EINVAL)
                    }
                }
            }
        } else {
            reply.error(Errno::EINVAL);
        }
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn listxattr(&self, _req: &Request, ino: INodeNo, size: u32, reply: ReplyXattr) {
        info!("called");

        let mut state = self.state.lock().unwrap();
        if !state.config.allow_xattr {
            reply.error(Errno::ENOSYS);
            return;
        }

        if state.get(ino).is_err() {
            reply.error(Errno::EFAULT);
            return;
        }

        // TODO 2021-07-02
        // - we could add user.original_name here when present
        // - we could use a clearer name (e.g., `user.ffs.type`)
        let mut attrs: Vec<u8> = "user.type".into();
        attrs.push(0);
        let actual_size = attrs.len() as u32;

        if size == 0 {
            reply.size(actual_size)
        } else if size < actual_size {
            reply.error(Errno::ERANGE);
        } else {
            reply.data(&attrs);
        }
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn removexattr(&self, _req: &Request, ino: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        info!("called");

        // 50 ways to leave your lover: this call never succeeds

        let mut state = self.state.lock().unwrap();
        if !state.config.allow_xattr {
            reply.error(Errno::ENOSYS);
            return;
        }

        if state.get(ino).is_err() {
            reply.error(Errno::EFAULT);
            return;
        }

        if name == "user.type" {
            reply.error(Errno::EACCES);
        } else {
            reply.error(ENOATTR);
        }
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn read(
        &self,
        _req: &Request,
        ino: INodeNo,
        _fh: fuser::FileHandle,
        offset: u64,
        size: u32,
        _flags: fuser::OpenFlags,
        _lock: Option<fuser::LockOwner>,
        reply: ReplyData,
    ) {
        info!("called");

        let mut state = self.state.lock().unwrap();
        let file = match state.get(ino) {
            Err(_e) => {
                reply.error(Errno::ENOENT);
                return;
            }
            Ok(inode) => inode,
        };

        match &file.entry {
            Entry::File(_t, s) => {
                // the kernel rejects replies longer than it asked for
                let start = s.len().min(offset as usize);
                let end = s.len().min(start + size as usize);
                reply.data(&s[start..end])
            }
            _ => reply.error(Errno::ENOENT),
        }
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn readdir(
        &self,
        _req: &Request,
        ino: INodeNo,
        _fh: fuser::FileHandle,
        offset: u64,
        mut reply: ReplyDirectory,
    ) {
        info!("called");

        let mut state = self.state.lock().unwrap();
        let inode = match state.get(ino) {
            Err(_e) => {
                reply.error(Errno::ENOENT);
                return;
            }
            Ok(inode) => inode,
        };

        match &inode.entry {
            Entry::File(..) => reply.error(Errno::ENOTDIR),
            Entry::Directory(_kind, files) => {
                let dot_entries = vec![
                    (ino, FileType::Directory, "."),
                    (inode.parent, FileType::Directory, ".."),
                ];

                let entries = files.iter().map(|(filename, DirEntry { inum, kind, .. })| {
                    (*inum, *kind, filename.as_str())
                });

                for (i, entry) in dot_entries
                    .into_iter()
                    .chain(entries)
                    .enumerate()
                    .skip(offset as usize)
                {
                    if reply.add(entry.0, (i + 1) as u64, entry.1, entry.2) {
                        break;
                    }
                }
                reply.ok()
            }
            Entry::Lazy(..) => panic!("unresolved lazy value in readdir"),
        }
    }

    #[instrument(level = "debug", skip(self, _req, reply, _security_contexts))]
    fn create(
        &self,
        _req: &Request,
        _parent: INodeNo,
        _name: &OsStr,
        _mode: Mode,
        _umask: Mode,
        _flags: fuser::OpenFlags,
        _kill_suid_gid: bool,
        _owner: fuser::Owner,
        _security_contexts: &[SecurityContext<'_>],
        reply: ReplyCreate,
    ) {
        info!("called");

        // force the system to use mknod and open
        reply.error(Errno::ENOSYS);
    }

    #[instrument(level = "debug", skip(self, req, reply, _security_contexts))]
    fn mknod(
        &self,
        req: &Request,
        parent: INodeNo,
        name: &OsStr,
        kind: FileType,
        mode: Mode,
        _umask: Mode,
        _rdev: u32,
        owner: fuser::Owner,
        _security_contexts: &[SecurityContext<'_>],
        reply: ReplyEntry,
    ) {
        info!("called");

        let mut state = self.state.lock().unwrap();

        // access control
        if !state.check_access(req) {
            reply.error(Errno::EACCES);
            return;
        }

        // create the inode entry, making sure we have a good file type
        let entry = match kind {
            FileType::RegularFile => Entry::File(Typ::Auto, Vec::new()),
            FileType::Directory => Entry::Directory(DirType::Named, BTreeMap::new()),
            _ => {
                warn!("mknod only supports regular files and directories; got {kind:?}");
                reply.error(Errno::ENOSYS);
                return;
            }
        };

        // get the filename
        let filename = match name.to_str() {
            None => {
                reply.error(Errno::ENOENT);
                return;
            }
            Some(name) => name,
        };

        // make sure the parent exists, is a directory, and doesn't have that file
        match state.get(parent) {
            Err(_e) => {
                reply.error(Errno::ENOENT);
                return;
            }
            Ok(inode) => match &inode.entry {
                Entry::File(..) => {
                    reply.error(Errno::ENOTDIR);
                    return;
                }
                Entry::Directory(_dirtype, files) => {
                    if files.contains_key(filename) {
                        reply.error(Errno::EEXIST);
                        return;
                    }
                }
                Entry::Lazy(..) => panic!("unresolved lazy value in mknod"),
            },
        };

        // allocate the inode
        state.dirty = true;
        let inum = state.fresh_inode(parent, entry, owner.uid, owner.gid, mode.bits().into());

        // update the parent
        // NB we can't get_mut the parent earlier due to borrowing restrictions
        match state.get_mut(parent) {
            Err(_e) => panic!("error finding parent again"),
            Ok(inode) => match &mut inode.entry {
                Entry::File(..) => panic!("parent changed to a regular file"),
                Entry::Directory(_dirtype, files) => {
                    files.insert(
                        filename.into(),
                        DirEntry {
                            kind,
                            original_name: None,
                            inum,
                        },
                    );
                }
                Entry::Lazy(..) => panic!("unresolved lazy value in mknod"),
            },
        };

        state.reply_entry(inum, reply);
    }

    #[instrument(level = "debug", skip(self, req, reply, _security_contexts))]
    fn mkdir(
        &self,
        req: &Request,
        parent: INodeNo,
        name: &OsStr,
        mode: Mode,
        _umask: Mode,
        owner: fuser::Owner,
        _security_contexts: &[SecurityContext<'_>],
        reply: ReplyEntry,
    ) {
        info!("called");

        let mut state = self.state.lock().unwrap();

        if !state.check_access(req) {
            reply.error(Errno::EACCES);
            return;
        }

        // get the new directory name
        let filename = match name.to_str() {
            None => {
                reply.error(Errno::ENOENT);
                return;
            }
            Some(name) => name,
        };

        // make sure the parent exists, is a directory, and doesn't have anything with that name
        match state.get(parent) {
            Err(_e) => {
                reply.error(Errno::ENOENT);
                return;
            }
            Ok(inode) => match &inode.entry {
                Entry::File(..) => {
                    reply.error(Errno::ENOTDIR);
                    return;
                }
                Entry::Directory(_dirtype, files) => {
                    if files.contains_key(filename) {
                        reply.error(Errno::EEXIST);
                        return;
                    }
                }
                Entry::Lazy(..) => panic!("unresolved lazy value in mkdir"),
            },
        };

        // create the inode entry
        let entry = Entry::Directory(DirType::Named, BTreeMap::new());
        let kind = FileType::Directory;

        // allocate the inode
        state.dirty = true;
        let inum = state.fresh_inode(parent, entry, owner.uid, owner.gid, mode.bits().into());

        // update the parent
        // NB we can't get_mut the parent earlier due to borrowing restrictions
        match state.get_mut(parent) {
            Err(_e) => panic!("error finding parent again"),
            Ok(inode) => match &mut inode.entry {
                Entry::File(..) => panic!("parent changed to a regular file"),
                Entry::Directory(_dirtype, files) => {
                    files.insert(
                        filename.into(),
                        DirEntry {
                            kind,
                            original_name: None,
                            inum,
                        },
                    );
                }
                Entry::Lazy(..) => panic!("unresolved lazy value in mkdir"),
            },
        };

        state.reply_entry(inum, reply);
    }

    #[instrument(level = "debug", skip(self, req, reply, data), fields(len = data.len()))]
    fn write(
        &self,
        req: &Request,
        ino: INodeNo,
        _fh: fuser::FileHandle,
        offset: u64,
        data: &[u8],
        _write_flags: fuser::WriteFlags,
        _flags: fuser::OpenFlags,
        _lock_owner: Option<fuser::LockOwner>,
        reply: ReplyWrite,
    ) {
        info!("called");

        let mut state = self.state.lock().unwrap();

        // access control
        if !state.check_access(req) {
            reply.error(Errno::EACCES);
            return;
        }

        // find inode
        let file = match state.get_mut(ino) {
            Err(_e) => {
                reply.error(Errno::ENOENT);
                return;
            }
            Ok(inode) => inode,
        };

        // load contents
        let contents = match &mut file.entry {
            Entry::File(_t, contents) => contents,
            Entry::Directory(_, _) => {
                reply.error(Errno::EISDIR);
                return;
            }
            Entry::Lazy(..) => panic!("unresolved lazy value in write"),
        };

        // make space
        if let Err(e) = try_grow(contents, offset, data.len() as u64) {
            reply.error(e);
            return;
        }

        // actually write
        let offset = offset as usize;
        contents[offset..offset + data.len()].copy_from_slice(data);
        state.dirty = true;

        reply.written(data.len() as u32);
    }

    #[instrument(level = "debug", skip(self, _req))]
    fn forget(&self, _req: &Request, ino: INodeNo, nlookup: u64) {
        info!("called");

        self.state.lock().unwrap().forget(ino, nlookup);
    }

    #[instrument(level = "debug", skip(self, req, reply))]
    fn unlink(&self, req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        info!("called");

        let mut state = self.state.lock().unwrap();

        // access control
        if !state.check_access(req) {
            reply.error(Errno::EACCES);
            return;
        }

        // get the filename
        let filename = match name.to_str() {
            None => {
                reply.error(Errno::ENOENT);
                return;
            }
            Some(name) => name,
        };

        // find the parent
        let files = match state.get_mut(parent) {
            Err(_e) => {
                reply.error(Errno::ENOENT);
                return;
            }
            Ok(INode {
                entry: Entry::Directory(_dirtype, files),
                ..
            }) => files,
            Ok(INode {
                entry: Entry::File(..),
                ..
            }) => {
                reply.error(Errno::ENOTDIR);
                return;
            }
            Ok(INode {
                entry: Entry::Lazy(..),
                ..
            }) => panic!("unresolved lazy value in unlink"),
        };

        // ensure it's a regular file
        let inum = match files.get(filename) {
            Some(DirEntry {
                kind: FileType::RegularFile,
                inum,
                ..
            }) => *inum,
            _ => {
                reply.error(Errno::EPERM);
                return;
            }
        };

        // try to remove it
        let res = files.remove(filename);
        assert!(res.is_some());
        state.delete(inum);
        state.dirty = true;
        reply.ok();
    }

    #[instrument(level = "debug", skip(self, req, reply))]
    fn rmdir(&self, req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        info!("called");

        let mut state = self.state.lock().unwrap();

        // access control
        if !state.check_access(req) {
            reply.error(Errno::EACCES);
            return;
        }

        // get the filename
        let filename = match name.to_str() {
            None => {
                reply.error(Errno::ENOENT);
                return;
            }
            Some(name) => name,
        };

        // find the parent
        let files = match state.get(parent) {
            Err(_e) => {
                reply.error(Errno::ENOENT);
                return;
            }
            Ok(INode {
                entry: Entry::Directory(_dirtype, files),
                ..
            }) => files,
            Ok(INode {
                entry: Entry::File(..),
                ..
            }) => {
                reply.error(Errno::ENOTDIR);
                return;
            }
            Ok(INode {
                entry: Entry::Lazy(..),
                ..
            }) => panic!("unresolved lazy value in rmdir"),
        };

        // find the actual directory being deleted
        let inum = match files.get(filename) {
            Some(DirEntry {
                kind: FileType::Directory,
                inum,
                ..
            }) => *inum,
            Some(_) => {
                reply.error(Errno::ENOTDIR);
                return;
            }
            None => {
                reply.error(Errno::ENOENT);
                return;
            }
        };

        // make sure it's empty
        match state.get(inum) {
            Ok(INode {
                entry: Entry::Directory(_, dir_files),
                ..
            }) => {
                if !dir_files.is_empty() {
                    reply.error(Errno::ENOTEMPTY);
                    return;
                }
            }
            Ok(_) => panic!("mismatched metadata on inode {inum} in parent {parent}"),
            _ => panic!("couldn't find inode {inum} in parent {parent}"),
        };

        // find the parent again, mutably
        let files = match state.get_mut(parent) {
            Ok(INode {
                entry: Entry::Directory(_dirtype, files),
                ..
            }) => files,
            Ok(_) => panic!("parent changed to a regular file"),
            Err(_) => panic!("error finding parent again"),
        };

        // try to remove it
        let res = files.remove(filename);
        assert!(res.is_some());
        state.delete(inum);
        state.dirty = true;
        reply.ok();
    }

    #[instrument(level = "debug", skip(self, req, reply))]
    fn rename(
        &self,
        req: &Request,
        parent: INodeNo,
        name: &OsStr,
        newparent: INodeNo,
        newname: &OsStr,
        flags: fuser::RenameFlags,
        _owner: Option<fuser::Owner>,
        reply: ReplyEmpty,
    ) {
        info!("called");

        use fuser::RenameFlags;
        let noreplace = flags.contains(RenameFlags::RENAME_NOREPLACE);
        let exchange = flags.contains(RenameFlags::RENAME_EXCHANGE);
        // fuser requires EINVAL for flags we don't support. RENAME_WHITEOUT
        // would need a character device, which we can't represent.
        if !flags
            .difference(RenameFlags::RENAME_NOREPLACE | RenameFlags::RENAME_EXCHANGE)
            .is_empty()
            || (noreplace && exchange)
        {
            reply.error(Errno::EINVAL);
            return;
        }

        let mut state = self.state.lock().unwrap();

        // access control
        if !state.check_access(req) {
            reply.error(Errno::EACCES);
            return;
        }

        let src = match name.to_str() {
            None => {
                reply.error(Errno::ENOENT);
                return;
            }
            Some(name) => name,
        };

        if src == "." || src == ".." {
            reply.error(Errno::EINVAL);
            return;
        }

        let tgt = match newname.to_str() {
            None => {
                reply.error(Errno::ENOENT);
                return;
            }
            Some(name) => name,
        };

        // make sure src exists
        let (src_kind, src_original, src_inum) = match state.get(parent) {
            Ok(INode {
                entry: Entry::Directory(_kind, files),
                ..
            }) => match files.get(src) {
                Some(DirEntry {
                    kind,
                    original_name,
                    inum,
                    ..
                }) => (*kind, original_name.clone(), *inum),
                None => {
                    reply.error(Errno::ENOENT);
                    return;
                }
            },
            _ => {
                reply.error(Errno::ENOENT);
                return;
            }
        };
        // determine whether tgt exists
        let tgt_info = match state.get(newparent) {
            Ok(INode {
                entry: Entry::Directory(_kind, files),
                ..
            }) => files
                .get(tgt)
                .map(|DirEntry { kind, inum, .. }| (*kind, *inum)),
            _ => {
                reply.error(Errno::ENOENT);
                return;
            }
        };

        if noreplace && tgt_info.is_some() {
            reply.error(Errno::EEXIST);
            return;
        }

        if exchange {
            let Some((tgt_kind, tgt_inum)) = tgt_info else {
                reply.error(Errno::ENOENT);
                return;
            };

            // swap what the two names point to; each name keeps its own
            // original_name, since that belongs to the name, not the inode
            for (dir, name, kind, inum) in [
                (parent, src, tgt_kind, tgt_inum),
                (newparent, tgt, src_kind, src_inum),
            ] {
                match state.get_mut(dir) {
                    Ok(INode {
                        entry: Entry::Directory(_kind, files),
                        ..
                    }) => {
                        let entry = files.get_mut(name).expect("entry vanished");
                        entry.kind = kind;
                        entry.inum = inum;
                    }
                    _ => panic!("parent changed"),
                }
            }
            for (inum, dir) in [(src_inum, newparent), (tgt_inum, parent)] {
                match state.get_mut(inum) {
                    Ok(inode) => inode.parent = dir,
                    Err(_) => panic!("missing inode {inum} exchanged into {dir}"),
                }
            }

            state.dirty = true;
            reply.ok();
            return;
        }

        if let Some((tgt_kind, _)) = tgt_info
            && tgt_kind != src_kind
        {
            reply.error(Errno::ENOTDIR);
            return;
        }

        // if tgt exists and is a directory, make sure it's empty
        if let Some((FileType::Directory, tgt_inum)) = tgt_info {
            match state.get(tgt_inum) {
                Ok(INode {
                    entry: Entry::Directory(_type, files),
                    ..
                }) => {
                    if !files.is_empty() {
                        reply.error(Errno::ENOTEMPTY);
                        return;
                    }
                }
                _ => panic!("bad metadata on inode {tgt_inum} in {newparent}"),
            }
        }
        // remove src from parent
        match state.get_mut(parent) {
            Ok(INode {
                entry: Entry::Directory(_kind, files),
                ..
            }) => files.remove(src),
            _ => panic!("parent changed"),
        };

        // add src as tgt to newparent
        match state.get_mut(newparent) {
            Ok(INode {
                entry: Entry::Directory(_kind, files),
                ..
            }) => files.insert(
                tgt.into(),
                DirEntry {
                    kind: src_kind,
                    // if the filename is the same, we'll keep the source
                    // original filename (if it exists; otherwise we overwrite
                    // it)
                    original_name: if src == tgt { src_original } else { None },
                    inum: src_inum,
                },
            ),
            _ => panic!("parent changed"),
        };

        // set src's parent inode
        match state.get_mut(src_inum) {
            Ok(inode) => inode.parent = newparent,
            Err(_) => panic!("missing inode {src_inum} moved from {parent} to {newparent}"),
        }

        // whatever used to be at tgt is gone
        if let Some((_, tgt_inum)) = tgt_info
            && tgt_inum != src_inum
        {
            state.delete(tgt_inum);
        }

        state.dirty = true;
        reply.ok();
    }

    #[instrument(level = "debug", skip(self, req, reply))]
    fn fallocate(
        &self,
        req: &Request,
        ino: INodeNo,
        _fh: fuser::FileHandle,
        offset: u64,
        length: u64,
        mode: fuser::FallocateFlags,
        reply: ReplyEmpty,
    ) {
        info!("called");

        if !mode.is_empty() {
            reply.error(Errno::EOPNOTSUPP);
            return;
        }

        let mut state = self.state.lock().unwrap();

        // access control
        if !state.check_access(req) {
            reply.error(Errno::EACCES);
            return;
        }

        // load the contents
        let contents = match state.get_mut(ino) {
            Ok(INode {
                entry: Entry::File(_t, contents),
                ..
            }) => contents,
            Ok(INode {
                entry: Entry::Directory(..),
                ..
            }) => {
                reply.error(Errno::EBADF);
                return;
            }
            Ok(INode {
                entry: Entry::Lazy(..),
                ..
            }) => panic!("unresolved lazy value in fallocate"),

            Err(_e) => {
                reply.error(Errno::ENODEV);
                return;
            }
        };

        // extend the vector
        if let Err(e) = try_grow(contents, offset, length) {
            reply.error(e);
            return;
        }

        state.dirty = true;
        reply.ok()
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn fsync(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _fh: fuser::FileHandle,
        _datasync: bool,
        reply: ReplyEmpty,
    ) {
        info!("called");
        reply.error(Errno::ENOSYS);
    }

    // TODO
    #[instrument(level = "debug", skip(self, _req, reply))]
    fn copy_file_range(
        &self,
        _req: &Request,
        _ino_in: fuser::INodeNo,
        _fh_in: fuser::FileHandle,
        _offset_in: u64,
        _ino_out: fuser::INodeNo,
        _fh_out: fuser::FileHandle,
        _offset_out: u64,
        _len: u64,
        _flags: fuser::CopyFileRangeFlags,
        reply: ReplyCopyFileRange,
    ) {
        info!("called");

        reply.error(Errno::ENOSYS);
    }

    // TODO
    #[instrument(level = "debug", skip(self, _req, reply, _in_data), fields(len = _in_data.len()))]
    fn ioctl(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _fh: fuser::FileHandle,
        _flags: fuser::IoctlFlags,
        _cmd: u32,
        _in_data: &[u8],
        _out_size: u32,
        reply: ReplyIoctl,
    ) {
        info!("called");

        reply.error(Errno::ENOSYS);
    }

    // Unimplemented/default-implementation calls
    #[instrument(level = "debug", skip(self, _req, reply))]
    fn readlink(&self, _req: &Request, _ino: INodeNo, reply: ReplyData) {
        info!("called");

        reply.error(Errno::ENOSYS);
    }

    #[instrument(level = "debug", skip(self, _req, reply, _security_contexts))]
    fn symlink(
        &self,
        _req: &Request,
        _parent: INodeNo,
        _name: &OsStr,
        _link: &Path,
        _owner: fuser::Owner,
        _security_contexts: &[SecurityContext<'_>],
        reply: ReplyEntry,
    ) {
        info!("called");

        reply.error(Errno::ENOSYS);
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn link(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _newparent: INodeNo,
        _newname: &OsStr,
        reply: ReplyEntry,
    ) {
        info!("called");

        reply.error(Errno::ENOSYS);
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn open(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _flags: fuser::OpenFlags,
        _kill_suid_gid: bool,
        reply: ReplyOpen,
    ) {
        info!("called");

        // TODO 2021-06-16 access check?
        reply.opened(fuser::FileHandle(0), fuser::FopenFlags::empty());
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn flush(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _fh: fuser::FileHandle,
        _lock_owner: fuser::LockOwner,
        reply: ReplyEmpty,
    ) {
        info!("called");

        reply.error(Errno::ENOSYS);
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn release(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _fh: fuser::FileHandle,
        _flags: fuser::OpenFlags,
        _lock_owner: std::option::Option<fuser::LockOwner>,
        _flush: bool,
        reply: ReplyEmpty,
    ) {
        info!("called");

        reply.ok();
    }
    #[instrument(level = "debug", skip(self, _req, reply))]
    fn opendir(&self, _req: &Request, _ino: INodeNo, _flags: fuser::OpenFlags, reply: ReplyOpen) {
        info!("called");

        reply.opened(fuser::FileHandle(0), fuser::FopenFlags::empty());
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn readdirplus(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _fh: fuser::FileHandle,
        _offset: u64,
        reply: ReplyDirectoryPlus,
    ) {
        info!("called");

        reply.error(Errno::ENOSYS);
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn releasedir(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _fh: fuser::FileHandle,
        _flags: fuser::OpenFlags,
        reply: ReplyEmpty,
    ) {
        info!("called");

        reply.ok();
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn fsyncdir(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _fh: fuser::FileHandle,
        _datasync: bool,
        reply: ReplyEmpty,
    ) {
        info!("called");

        reply.error(Errno::ENOSYS);
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn getlk(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _fh: fuser::FileHandle,
        _lock_owner: fuser::LockOwner,
        _start: u64,
        _end: u64,
        _typ: fuser::LockType,
        reply: ReplyLock,
    ) {
        info!("called");

        reply.error(Errno::ENOSYS);
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn setlk(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _fh: fuser::FileHandle,
        _lock_owner: fuser::LockOwner,
        _start: u64,
        _end: u64,
        _typ: fuser::LockType,
        _pid: u32,
        _sleep: bool,
        reply: ReplyEmpty,
    ) {
        info!("called");

        reply.error(Errno::ENOSYS);
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn bmap(&self, _req: &Request, _ino: INodeNo, _blocksize: u32, _idx: u64, reply: ReplyBmap) {
        info!("called");

        reply.error(Errno::ENOSYS);
    }

    #[instrument(level = "debug", skip(self, _req, reply))]
    fn lseek(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _fh: fuser::FileHandle,
        _offset: u64,
        _whence: fuser::Whence,
        reply: ReplyLseek,
    ) {
        info!("called");

        reply.error(Errno::ENOSYS);
    }
}

/// Extends `contents` with zeros, if need be, to hold `length` bytes at `offset`.
/// Never shrinks it.
///
/// Files live in memory, so running out of memory is running out of space.
/// `Vec::resize` alone would abort, losing any unsaved changes.
fn try_grow(contents: &mut Vec<u8>, offset: u64, length: u64) -> Result<(), Errno> {
    let end = offset
        .checked_add(length)
        .and_then(|end| usize::try_from(end).ok())
        .ok_or(Errno::EFBIG)?;

    if let Some(extra) = end.checked_sub(contents.len()) {
        contents.try_reserve(extra).map_err(|_| Errno::ENOSPC)?;
        contents.resize(end, 0);
    }

    Ok(())
}

#[cfg(target_os = "linux")]
fn groups_for(uid: u32) -> Vec<u32> {
    unsafe {
        let passwd = libc::getpwuid(uid);
        let name = (*passwd).pw_name;
        let basegid = (*passwd).pw_gid;

        // get the number of groups
        let mut ngroups = 0;
        libc::getgrouplist(name, basegid, std::ptr::null_mut(), &mut ngroups);
        let mut groups = vec![0; ngroups as usize];
        let res = libc::getgrouplist(name, basegid, groups.as_mut_ptr(), &mut ngroups);
        assert_eq!(res, ngroups);
        groups
    }
}
