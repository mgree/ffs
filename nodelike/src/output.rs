//! Writing output files without losing what was there before.

use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions, Permissions};
use std::io::{self, BufWriter, Stdout, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, fchown};
use std::path::{Path, PathBuf};

use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::io::Errno;
use tracing::{debug, warn};
use xattr::FileExt;

/// How many symlinks to follow, which is the same as Linux's limit.
const MAX_SYMLINKS: usize = 40;

/// Buffered output. Nothing is saved until you call `commit`.
///
/// Dropping an `OutputWriter` without committing leaves existing files alone.
/// (Pipes, terminals, and so on get output as it's written, though.)
pub struct OutputWriter {
    writer: BufWriter<Sink>,
}

enum Sink {
    Stdout(Stdout),
    /// Straight to the destination: there's nothing there to lose.
    Stream(File),
    /// To a temporary file that will replace the destination.
    Swap(Swap),
    /// In memory, to overwrite an existing file that we aren't replacing.
    Overwrite(File, Vec<u8>),
}

/// A temporary file next to the file it will replace. Deleted when dropped.
struct Swap {
    temp: File,
    temp_path: PathBuf,
    path: PathBuf,
    /// The existing file, if there is one.
    original: Option<File>,
}

impl OutputWriter {
    pub fn stdout() -> Self {
        Self::new(Sink::Stdout(io::stdout()))
    }

    /// Writes to a file, creating it if need be. If there's already a file
    /// there, `swap` says whether to replace it or overwrite it. If it's a named
    /// pipe that nothing is reading, `wait` says whether to wait for a reader.
    pub fn file(path: &Path, swap: bool, wait: bool) -> io::Result<Self> {
        let sink = match open_existing(path, wait) {
            Ok(file) if !file.metadata()?.is_file() => Sink::Stream(file),
            Ok(file) if !swap => Sink::Overwrite(file, Vec::new()),
            Ok(file) => match Swap::replace(&file, path) {
                Ok(swap) => Sink::Swap(swap),
                Err(e) => {
                    let path = path.display();
                    debug!("overwriting {path} in place: {e}");
                    Sink::Overwrite(file, Vec::new())
                }
            },
            // a symlink here is dangling; `create` makes the file it points to
            Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => {
                match Swap::create(path.to_path_buf(), 0o666) {
                    Ok(swap) => Sink::Swap(swap),
                    Err(_) => Sink::Stream(File::create(path)?),
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Sink::Stream(File::create(path)?),
            Err(e) => return Err(e),
        };

        Ok(Self::new(sink))
    }

    fn new(sink: Sink) -> Self {
        Self {
            writer: BufWriter::new(sink),
        }
    }

    /// The name of the temporary file, if we're using one.
    pub fn temp_name(&self) -> Option<&OsStr> {
        match self.writer.get_ref() {
            Sink::Swap(swap) => swap.temp_path.file_name(),
            Sink::Stdout(_) | Sink::Stream(_) | Sink::Overwrite(..) => None,
        }
    }

    /// Finishes writing, putting the output in place.
    pub fn commit(self) -> io::Result<()> {
        match self.writer.into_inner()? {
            Sink::Stdout(mut stdout) => stdout.flush(),
            // files aren't buffered
            Sink::Stream(_) => Ok(()),
            Sink::Swap(swap) => swap.commit(),
            Sink::Overwrite(mut file, contents) => {
                file.set_len(0)?;
                file.write_all(&contents)
            }
        }
    }
}

/// Follows symlinks to a file, whether or not it exists. The result stays
/// relative if it was before, since an absolute path could lead somewhere else
/// once we've mounted over it.
pub fn follow_symlinks(path: &Path) -> PathBuf {
    let mut path = Path::new(".").join(path);
    for _ in 0..MAX_SYMLINKS {
        let Ok(target) = path.read_link() else {
            break;
        };
        path = path.with_file_name(target);
    }
    path
}

fn open_existing(path: &Path, wait: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true);
    if wait {
        return options.open(path);
    }

    let nonblock = OFlags::NONBLOCK;
    let file = options
        .custom_flags(nonblock.bits() as i32)
        .open(path)
        .map_err(|e| match Errno::from_io_error(&e) {
            Some(Errno::NXIO) => io::Error::new(e.kind(), "nothing is reading from it"),
            Some(_) | None => e,
        })?;
    // only opening shouldn't block; we can wait for a slow reader
    fcntl_setfl(&file, fcntl_getfl(&file)? - nonblock)?;
    Ok(file)
}

impl Write for OutputWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writer.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Sink::Stdout(stdout) => stdout.write(buf),
            Sink::Stream(file) => file.write(buf),
            Sink::Swap(swap) => swap.temp.write(buf),
            Sink::Overwrite(_, contents) => contents.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Sink::Stdout(stdout) => stdout.flush(),
            Sink::Stream(file) => file.flush(),
            Sink::Swap(swap) => swap.temp.flush(),
            Sink::Overwrite(..) => Ok(()),
        }
    }
}

impl Swap {
    fn create(path: PathBuf, mode: u32) -> io::Result<Self> {
        let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let pid = std::process::id();

        let mut n = 0;
        let (temp, temp_path) = loop {
            let mut temp_name = OsString::from(".");
            temp_name.push(name);
            temp_name.push(format!(".ffs-{pid}-{n}"));
            let temp_path = path.with_file_name(temp_name);

            // readable so that `commit` can copy it
            let temp = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .mode(mode)
                .open(&temp_path);
            match temp {
                Ok(temp) => break (temp, temp_path),
                // someone else's, or left behind by a process that was killed
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < 100 => n += 1,
                Err(e) => return Err(e),
            }
        };

        Ok(Self {
            temp,
            temp_path,
            path,
            original: None,
        })
    }

    /// Prepares to replace an existing file with one that has the same owner,
    /// permissions, and extended attributes (which include ACLs).
    fn replace(file: &File, path: &Path) -> io::Result<Self> {
        let original = file.metadata()?;

        // replace what a symlink points to, not the symlink
        let mut swap = Swap::create(follow_symlinks(path), 0o600)?;

        let temp = swap.temp.metadata()?;
        if (temp.uid(), temp.gid()) != (original.uid(), original.gid()) {
            fchown(&swap.temp, Some(original.uid()), Some(original.gid()))?;
        }
        // The directory can give new files an ACL. Remove it before setting the
        // permissions, which could put it into effect.
        let names = file.list_xattr()?.collect::<Vec<_>>();
        for name in swap.temp.list_xattr()? {
            if !names.contains(&name) {
                swap.temp.remove_xattr(&name)?;
            }
        }
        swap.temp
            .set_permissions(Permissions::from_mode(original.mode() & 0o7777))?;
        // not by path, as someone could put a symlink there
        for name in names {
            let value = file.get_xattr(&name)?;
            if value != swap.temp.get_xattr(&name)? {
                swap.temp.set_xattr(&name, &value.unwrap_or_default())?;
            }
        }

        swap.original = Some(file.try_clone()?);
        Ok(swap)
    }

    fn commit(mut self) -> io::Result<()> {
        self.temp.sync_all()?;

        let original = self.original.as_ref().map(File::metadata).transpose()?;
        let path = self.path.display();
        let Err(e) = std::fs::rename(&self.temp_path, &self.path) else {
            if original.is_some_and(|original| original.nlink() > 1) {
                warn!(
                    "{path} has other hard links, which still have the old contents (use --no-swap to update them all)"
                );
            }
            return Ok(());
        };

        // we can't rename over (say) a file that's a mount point
        let Some(mut original) = self.original.take() else {
            return Err(e);
        };
        debug!("overwriting {path} in place: {e}");
        io::Seek::rewind(&mut self.temp)?;
        original.set_len(0)?;
        io::copy(&mut self.temp, &mut original)?;
        Ok(())
    }
}

impl Drop for Swap {
    fn drop(&mut self) {
        // after a successful `commit`, it's already gone
        let _ = std::fs::remove_file(&self.temp_path);
    }
}

// `tests/packunpack.output_swap.sh` covers the rest
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const OLD: &str = "old contents, longer than the new";

    fn write(path: &Path, swap: bool, contents: &str) -> OutputWriter {
        let mut out = OutputWriter::file(path, swap, true).unwrap();
        out.write_all(contents.as_bytes()).unwrap();
        out.flush().unwrap();
        out
    }

    fn temps(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.to_string_lossy().contains(".ffs-"))
            .collect()
    }

    fn inode(path: &Path) -> u64 {
        fs::metadata(path).unwrap().ino()
    }

    #[test]
    fn nothing_changes_until_commit() {
        let dir = tempfile::tempdir().unwrap();
        let new = dir.path().join("new");
        let swapped = dir.path().join("swapped");
        let overwritten = dir.path().join("overwritten");
        fs::write(&swapped, OLD).unwrap();
        fs::write(&overwritten, OLD).unwrap();

        for commit in [false, true] {
            for (path, swap) in [(&new, true), (&swapped, true), (&overwritten, false)] {
                let out = write(path, swap, "new");
                if path == &new {
                    assert!(!path.exists());
                } else {
                    assert_eq!(fs::read_to_string(path).unwrap(), OLD);
                }

                if commit {
                    out.commit().unwrap();
                    assert_eq!(fs::read_to_string(path).unwrap(), "new");
                } else {
                    drop(out);
                    assert_eq!(path.exists(), path != &new);
                }
                assert!(temps(dir.path()).is_empty());
            }
        }
    }

    #[test]
    fn simultaneous_writers_dont_mix() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out");

        let first = write(&path, true, "first");
        let second = write(&path, true, "second");
        assert_eq!(temps(dir.path()).len(), 2);

        second.commit().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "second");
        first.commit().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "first");
        assert!(temps(dir.path()).is_empty());
    }

    #[test]
    fn overwrites_when_every_temporary_name_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out");
        fs::write(&path, OLD).unwrap();
        let original = inode(&path);
        let pid = std::process::id();
        for n in 0..=100 {
            fs::write(dir.path().join(format!(".out.ffs-{pid}-{n}")), "taken").unwrap();
        }

        write(&path, true, "new").commit().unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(inode(&path), original);
        let temps = temps(dir.path());
        assert_eq!(temps.len(), 101);
        for temp in temps {
            assert_eq!(fs::read_to_string(temp).unwrap(), "taken");
        }
    }

    // You can't rename over a mount point, but making one takes root. Deleting
    // the temporary file makes the rename fail, too.
    #[test]
    fn overwrites_when_renaming_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out");
        fs::write(&path, OLD).unwrap();
        let original = inode(&path);

        let out = write(&path, true, "new");
        fs::remove_file(&temps(dir.path())[0]).unwrap();
        out.commit().unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(inode(&path), original);
    }

    #[test]
    fn reports_failing_to_rename_a_new_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out");

        let out = write(&path, true, "new");
        fs::remove_file(&temps(dir.path())[0]).unwrap();

        assert!(out.commit().is_err());
        assert!(!path.exists());
    }
}
