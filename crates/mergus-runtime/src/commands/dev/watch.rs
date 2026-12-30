//! The files of a project and what changed among them since the last look (MG-REQ-1308).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_ports::{Entry, EntryKind, FileSystem};

use super::relative;

/// How long `dev` waits between two looks at the files: a save is seen well within the
/// second in which it must be checked (MG-REQ-1308).
pub(super) const POLL: Duration = Duration::from_millis(200);

/// What stages 1 to 4 read of a project, relative to its root. The data of its sources and
/// its store are not among them: a load or a preview is no save.
const READ: [&str; 7] = [
    "code/project.toml",
    "code/models",
    "code/sources",
    "code/seeds",
    "code/lib",
    // Where what is no longer read is told.
    "code/functions",
    "code/macros",
];

/// The files that changed since the last look, relative to the project root.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Saved {
    /// The new and the changed files.
    pub(crate) files: BTreeSet<String>,
    /// The deleted files, which have nothing to show.
    pub(crate) deleted: BTreeSet<String>,
}

/// The files of a project as they were at the last look.
pub(crate) struct Watched<'a> {
    files: &'a dyn FileSystem,
    root: &'a Path,
    last: BTreeMap<PathBuf, Entry>,
}

impl<'a> Watched<'a> {
    /// The files of the project at `root`, as they are now.
    pub(crate) fn new(files: &'a dyn FileSystem, root: &'a Path) -> Self {
        Self {
            files,
            root,
            last: look(files, root),
        }
    }

    /// What was saved since the last look, which this one replaces; `None` for nothing.
    pub(crate) fn saved(&mut self) -> Option<Saved> {
        let now = look(self.files, self.root);
        if now == self.last {
            return None;
        }
        let files = now
            .iter()
            .filter(|(path, entry)| self.last.get(*path) != Some(*entry))
            .map(|(path, _)| relative(self.root, path))
            .collect();
        let deleted = self
            .last
            .keys()
            .filter(|path| !now.contains_key(*path))
            .map(|path| relative(self.root, path))
            .collect();
        self.last = now;
        Some(Saved { files, deleted })
    }

    /// Whether something was saved since the last look, which stays the last one.
    pub(super) fn changed(&self) -> bool {
        look(self.files, self.root) != self.last
    }
}

/// Every file of the project at `root` that stages 1 to 4 read, with its size and its
/// modification time. One that disappears while it is looked at is not there.
fn look(files: &dyn FileSystem, root: &Path) -> BTreeMap<PathBuf, Entry> {
    let mut found = BTreeMap::new();
    let mut left: Vec<PathBuf> = READ.iter().map(|name| root.join(name)).collect();
    while let Some(path) = left.pop() {
        let Ok(entry) = files.entry(&path) else {
            continue;
        };
        if entry.kind == EntryKind::Directory {
            left.extend(files.list_dir(&path).unwrap_or_default());
        } else if !hidden(&path) {
            found.insert(path, entry);
        }
    }
    found
}

/// Whether `path` is a hidden file, such as the one an editor keeps beside an open file.
fn hidden(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
}
