//! The entries of the simulated file system twice: as the process sees them, and as they are
//! on the disk, which is what a crash leaves (MG-REQ-0118).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use crate::rng::SimRng;

/// The number of a directory or of a file's contents.
pub(super) type Id = u64;

/// The directory `/`, under which every absolute path is.
const ABSOLUTE: Id = 0;
/// The directory of relative paths: a single name has it as its parent.
const RELATIVE: Id = 1;

/// What a name of a directory holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Name {
    /// A directory, by its number.
    Directory(Id),
    /// A file, by the number of its contents.
    File(Id),
    /// A symbolic link to its target.
    Link(PathBuf),
}

/// The names each directory holds, by the directory's number.
type Listings = BTreeMap<Id, BTreeMap<OsString, Name>>;

/// The bytes of a file: those written, and those on the disk.
#[derive(Clone, Debug, Default)]
struct Contents {
    written: Vec<u8>,
    synced: Vec<u8>,
}

/// The entries the process sees and those on the disk. A directory's names reach the disk
/// when it is synced, a file's bytes when the file is.
#[derive(Debug)]
pub(super) struct Disk {
    seen: Listings,
    durable: Listings,
    contents: BTreeMap<Id, Contents>,
    next: Id,
    /// The file written last, whose write a crash can tear.
    last_write: Option<Id>,
}

impl Default for Disk {
    fn default() -> Self {
        let roots: Listings = [(ABSOLUTE, BTreeMap::new()), (RELATIVE, BTreeMap::new())].into();
        Self {
            seen: roots.clone(),
            durable: roots,
            contents: BTreeMap::new(),
            next: RELATIVE.saturating_add(1),
            last_write: None,
        }
    }
}

/// The root a path starts from and the names under it. A prefix of Windows is a name under
/// `/`; `.` is skipped; `..` is a name like any other.
fn split(path: &Path) -> (Id, Vec<OsString>) {
    let mut root = RELATIVE;
    let mut names = Vec::new();
    for component in path.components() {
        match component {
            Component::RootDir => root = ABSOLUTE,
            Component::CurDir => {}
            Component::Prefix(prefix) => {
                root = ABSOLUTE;
                names.push(prefix.as_os_str().to_owned());
            }
            Component::ParentDir | Component::Normal(_) => {
                names.push(component.as_os_str().to_owned());
            }
        }
    }
    (root, names)
}

impl Disk {
    /// The directory `names` reach from `root`, if each is a directory.
    fn directory(&self, root: Id, names: &[OsString]) -> Option<Id> {
        names.iter().try_fold(root, |directory, name| {
            match self.seen.get(&directory)?.get(name)? {
                Name::Directory(id) => Some(*id),
                Name::File(_) | Name::Link(_) => None,
            }
        })
    }

    /// What is at `path`: a root is a directory.
    pub(super) fn find(&self, path: &Path) -> Option<Name> {
        let (root, names) = split(path);
        let Some((last, parents)) = names.split_last() else {
            return Some(Name::Directory(root));
        };
        let parent = self.directory(root, parents)?;
        self.seen.get(&parent)?.get(last).cloned()
    }

    /// The directory that holds `path` and its name in it, when that directory exists. A root
    /// has none.
    pub(super) fn parent(&self, path: &Path) -> Option<(Id, OsString)> {
        let (root, mut names) = split(path);
        let last = names.pop()?;
        Some((self.directory(root, &names)?, last))
    }

    /// The names of the directory `id`, in order.
    pub(super) fn names(&self, id: Id) -> Vec<OsString> {
        self.seen
            .get(&id)
            .map(|names| names.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Puts `name` in `directory`, replacing what it held.
    pub(super) fn insert(&mut self, directory: Id, name: OsString, entry: Name) {
        self.seen.entry(directory).or_default().insert(name, entry);
    }

    /// Takes `name` out of `directory`.
    pub(super) fn remove(&mut self, directory: Id, name: &OsString) -> Option<Name> {
        self.seen.get_mut(&directory)?.remove(name)
    }

    /// A new empty directory, not on the disk.
    pub(super) fn new_directory(&mut self) -> Id {
        let id = self.number();
        self.seen.insert(id, BTreeMap::new());
        id
    }

    /// A new file holding `bytes`, not on the disk.
    pub(super) fn new_file(&mut self, bytes: &[u8]) -> Id {
        let id = self.number();
        self.write(id, bytes);
        id
    }

    fn number(&mut self) -> Id {
        let id = self.next;
        self.next = self.next.saturating_add(1);
        id
    }

    /// The bytes the file `id` holds for the process.
    pub(super) fn read(&self, id: Id) -> Vec<u8> {
        self.contents
            .get(&id)
            .map(|contents| contents.written.clone())
            .unwrap_or_default()
    }

    /// Replaces the bytes of the file `id`; they are not on the disk.
    pub(super) fn write(&mut self, id: Id, bytes: &[u8]) {
        bytes.clone_into(&mut self.contents.entry(id).or_default().written);
        self.last_write = Some(id);
    }

    /// Puts the bytes of the file `id` on the disk.
    pub(super) fn sync_file(&mut self, id: Id) {
        if let Some(contents) = self.contents.get_mut(&id) {
            contents.synced.clone_from(&contents.written);
        }
    }

    /// Puts the names of the directory `id` on the disk.
    pub(super) fn sync_directory(&mut self, id: Id) {
        let names = self.seen.get(&id).cloned().unwrap_or_default();
        self.durable.insert(id, names);
    }

    /// The process dies: it sees what is on the disk. The last write, if it was not synced,
    /// is lost, or kept up to a prefix drawn from `rng`, a torn write.
    pub(super) fn crash(&mut self, rng: &mut SimRng) {
        let torn = self.last_write.take().and_then(|id| {
            let contents = self.contents.get(&id)?;
            if contents.written == contents.synced {
                return None;
            }
            let length = u64::try_from(contents.written.len()).unwrap_or(u64::MAX);
            let kept = usize::try_from(rng.below(length.saturating_add(2))).ok()?;
            Some((id, contents.written.get(..kept)?.to_vec()))
        });
        for contents in self.contents.values_mut() {
            contents.written.clone_from(&contents.synced);
        }
        if let Some((id, bytes)) = torn
            && let Some(contents) = self.contents.get_mut(&id)
        {
            contents.written.clone_from(&bytes);
            contents.synced = bytes;
        }
        self.seen = self.durable.clone();
        let directories: Vec<Id> = self
            .seen
            .values()
            .flat_map(BTreeMap::values)
            .filter_map(|name| match name {
                Name::Directory(id) => Some(*id),
                Name::File(_) | Name::Link(_) => None,
            })
            .collect();
        for id in directories {
            self.seen.entry(id).or_default();
        }
    }
}
