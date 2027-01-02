//! The checksum of a candidate's rows, recorded in its `complete.json` and checked before
//! the candidate is reused (MG-REQ-0707.1), so that rows a full disk or a later accident
//! truncated are computed again instead of reused.
//!
//! It is SHA-256 (MG-REQ-0186) chained over blocks of [`BLOCK`] bytes: it starts as the
//! SHA-256 of nothing, and each block makes it the SHA-256 of itself followed by the block.
//! A file is so checked with one block in memory, whatever its size.

use std::io::{self, Read, Write};
use std::path::Path;

use mergus_contracts::hash::{sha256, sha256_hex};
use mergus_ports::{FileSystem, PortError, message};

/// The size of a block.
const BLOCK: usize = 1 << 20;

/// A checksum being computed over bytes given in any pieces.
struct Checksum {
    state: [u8; 32],
    block: Vec<u8>,
}

impl Checksum {
    /// The checksum of no bytes so far.
    fn new() -> Self {
        Self {
            state: sha256(&[]),
            block: Vec::with_capacity(BLOCK),
        }
    }

    /// Adds `bytes`.
    fn update(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let room = BLOCK - self.block.len();
            let (taken, rest) = bytes.split_at(room.min(bytes.len()));
            self.block.extend_from_slice(taken);
            bytes = rest;
            if self.block.len() == BLOCK {
                self.chain();
            }
        }
    }

    /// Chains the pending block into the state.
    fn chain(&mut self) {
        let mut input = Vec::with_capacity(self.state.len() + self.block.len());
        input.extend_from_slice(&self.state);
        input.extend_from_slice(&self.block);
        self.state = sha256(&input);
        self.block.clear();
    }

    /// The checksum of every byte added, in lowercase hexadecimal.
    fn finish(mut self) -> String {
        if !self.block.is_empty() {
            self.chain();
        }
        sha256_hex(&self.state)
    }
}

/// A writer that passes every byte to `inner` and adds the bytes `inner` took to the running
/// checksum.
pub struct Checksummed<W> {
    inner: W,
    checksum: Checksum,
}

impl<W: Write> Checksummed<W> {
    /// Wraps `inner`.
    pub fn new(inner: W) -> Self {
        Self {
            inner,
            checksum: Checksum::new(),
        }
    }

    /// Flushes `inner`, so that an error of a buffered write is reported, and returns the
    /// checksum of every byte written.
    ///
    /// # Errors
    ///
    /// Fails when the flush does.
    pub fn finish(mut self) -> io::Result<String> {
        self.inner.flush()?;
        Ok(self.checksum.finish())
    }
}

impl<W: Write> Write for Checksummed<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(bytes)?;
        self.checksum.update(bytes.get(..written).unwrap_or(bytes));
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// The checksum of the file at `path`, read one block at a time.
///
/// # Errors
///
/// Fails when the file cannot be read.
pub fn file_checksum(files: &dyn FileSystem, path: &Path) -> Result<String, PortError> {
    let mut file = files.open(path)?;
    let mut checksum = Checksum::new();
    let mut buffer = vec![0_u8; BLOCK];
    loop {
        let read = match file.read(&mut buffer) {
            Ok(0) => return Ok(checksum.finish()),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Err(PortError::Failed(message!(
                    "publish-of",
                    name = path.display().to_string(),
                    error
                )));
            }
        };
        checksum.update(buffer.get(..read).unwrap_or(&buffer));
    }
}

#[cfg(test)]
mod tests {
    use super::{BLOCK, Checksum, Checksummed, file_checksum};
    use std::io::Write;
    use std::path::Path;

    use mergus_ports::FileSystem as _;
    use mergus_sim::SimFileSystem;

    #[test]
    fn the_pieces_do_not_change_the_checksum() {
        let bytes: Vec<u8> = (0..BLOCK * 2 + 7).map(|i| (i % 251) as u8).collect();
        let mut whole = Checksum::new();
        whole.update(&bytes);
        let mut pieces = Checksummed::new(Vec::new());
        for piece in bytes.chunks(4096 + 3) {
            pieces.write_all(piece).unwrap();
        }
        assert_eq!(pieces.finish().unwrap(), whole.finish());
    }

    #[test]
    fn mg_req_0707_1_a_file_has_the_checksum_of_what_was_written() {
        let (files, path) = (SimFileSystem::new(), Path::new("/rows"));
        for length in [0, 5, BLOCK + 3] {
            let bytes = vec![7; length];
            files.write(path, &bytes).unwrap();
            let mut written = Checksum::new();
            written.update(&bytes);
            assert_eq!(file_checksum(&files, path).unwrap(), written.finish());
        }
        assert!(file_checksum(&files, Path::new("/none")).is_err());
    }

    /// A writer that keeps its bytes buffered and fails to flush them, as a full disk does.
    struct FullDisk;

    impl Write for FullDisk {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::Error::other("no space left on device"))
        }
    }

    #[test]
    fn mg_req_0707_a_failed_flush_is_reported() {
        let mut writer = Checksummed::new(FullDisk);
        writer.write_all(b"rows").unwrap();
        assert!(writer.finish().is_err());
    }

    #[test]
    fn a_truncated_file_has_another_checksum() {
        let mut whole = Checksum::new();
        whole.update(b"rows and their footer");
        let mut truncated = Checksum::new();
        truncated.update(b"rows and");
        assert_ne!(whole.finish(), truncated.finish());
    }
}
