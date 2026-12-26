//! The Mergus HTTP API and UI files; maps requests onto the command API (phase 0.10).
//!
//! It holds the files of `ui/dist/` inside the program (MG-REQ-1436), so that `mergus ui` needs
//! no internet and no other program. Built without them, it holds one page that says how to
//! build them.

#![forbid(unsafe_code)]

include!(concat!(env!("OUT_DIR"), "/table.rs"));

/// Every file, one after another, each after its path and its length.
static BLOCK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/files"));

/// A file of the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct File {
    /// Its path from the root of the UI, with `/` between folders, such as `index.html`.
    pub path: &'static str,
    /// Its bytes.
    pub bytes: &'static [u8],
}

/// Whether the program holds the UI. When it does not, [`files`] has only the page that says how
/// to build it.
pub const IS_BUILT: bool = BUILT;

/// The files of the UI, sorted by path.
pub fn files() -> impl Iterator<Item = File> {
    TABLE.iter().filter_map(|&(path, start, end)| {
        let bytes = BLOCK.get(start..end)?;
        Some(File { path, bytes })
    })
}

/// The file at `path`, from the root of the UI.
#[must_use]
pub fn file(path: &str) -> Option<File> {
    files().find(|file| file.path == path)
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "MG-REQ-0130: the test compares what is embedded with the files on the disk"
)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::{IS_BUILT, TABLE, file, files};

    #[test]
    fn mg_req_1436_the_files_are_those_of_the_build() {
        let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/dist");
        assert_eq!(files().count(), TABLE.len());
        assert_eq!(IS_BUILT, dist.join("index.html").is_file());
        for file in files().filter(|_| IS_BUILT) {
            assert_eq!(file.bytes, fs::read(dist.join(file.path)).unwrap());
        }
    }

    #[test]
    fn mg_req_1436_without_a_build_one_page_says_how_to_make_it() {
        let page = file("index.html").unwrap();
        let text = std::str::from_utf8(page.bytes).unwrap();
        assert_eq!(!IS_BUILT, text.contains("<code>just ui</code>"));
        assert!(IS_BUILT || files().eq([page]));
        assert_eq!(file("no-such-file"), None);
    }
}
