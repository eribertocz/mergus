//! Takes one program out of the archive of a release: a `.tar.gz`, or a `.zip` on Windows. The
//! caller checks that the archive has the recorded SHA-256 before it is read (MG-REQ-0681.2,
//! MG-REQ-0221.3).

use crate::{Message, message};
use std::io::Read;

use flate2::read::{DeflateDecoder, GzDecoder};

/// What an archive gives, or why it gives nothing.
type Result<T> = std::result::Result<T, Message>;

/// The signature of the end of the central directory of a zip archive.
const ZIP_END: [u8; 4] = *b"PK\x05\x06";
/// The size of the end of the central directory, without its comment.
const ZIP_END_SIZE: usize = 22;
/// The size of an entry of the central directory, without its name and extras.
const ZIP_ENTRY_SIZE: usize = 46;
/// The size of the header before the data of a file, without its name and extras.
const ZIP_HEADER_SIZE: usize = 30;

/// The contents of the file named `program`, in any directory of `archive`, the bytes of the
/// archive `name`.
///
/// # Errors
///
/// Fails when the archive cannot be read or has no such file.
pub fn program_in(name: &str, archive: &[u8], program: &str) -> Result<Vec<u8>> {
    if name.ends_with(".zip") {
        from_zip(archive, program)
    } else {
        from_tar(archive, program)
    }
}

fn from_tar(archive: &[u8], program: &str) -> Result<Vec<u8>> {
    let mut tar = tar::Archive::new(GzDecoder::new(archive));
    for entry in tar.entries()? {
        let mut entry = entry?;
        if entry.path()?.file_name().is_some_and(|it| it == program) {
            let mut contents = Vec::new();
            entry.read_to_end(&mut contents)?;
            return Ok(contents);
        }
    }
    Err(absent(program))
}

/// Reads the central directory, whose entries give the sizes and places of the files.
fn from_zip(archive: &[u8], program: &str) -> Result<Vec<u8>> {
    let last = archive.len().saturating_sub(ZIP_END_SIZE);
    let end = (0..=last)
        .rev()
        .find(|at| bytes(archive, *at, 4).is_ok_and(|found| found == ZIP_END))
        .ok_or_else(broken)?;
    let entries = number(archive, end + 10, 2)?;
    let mut at = number(archive, end + 16, 4)?;
    for _ in 0..entries {
        let (length, extra) = (number(archive, at + 28, 2)?, number(archive, at + 30, 2)?);
        let comment = number(archive, at + 32, 2)?;
        let path = String::from_utf8_lossy(bytes(archive, at + ZIP_ENTRY_SIZE, length)?);
        if path.rsplit('/').next() == Some(program) {
            return zip_file(archive, at);
        }
        at += ZIP_ENTRY_SIZE + length + extra + comment;
    }
    Err(absent(program))
}

/// The contents of the file whose entry of the central directory is at `entry`.
fn zip_file(archive: &[u8], entry: usize) -> Result<Vec<u8>> {
    let method = number(archive, entry + 10, 2)?;
    let packed = number(archive, entry + 20, 4)?;
    let header = number(archive, entry + 42, 4)?;
    let names = number(archive, header + 26, 2)? + number(archive, header + 28, 2)?;
    let data = bytes(archive, header + ZIP_HEADER_SIZE + names, packed)?;
    match method {
        0 => Ok(data.to_vec()),
        8 => {
            let mut contents = Vec::new();
            DeflateDecoder::new(data).read_to_end(&mut contents)?;
            Ok(contents)
        }
        _ => Err(broken()),
    }
}

/// The `length` bytes of `archive` at `at`.
fn bytes(archive: &[u8], at: usize, length: usize) -> Result<&[u8]> {
    at.checked_add(length)
        .and_then(|end| archive.get(at..end))
        .ok_or_else(broken)
}

/// The little-endian number of `size` bytes of `archive` at `at`.
fn number(archive: &[u8], at: usize, size: usize) -> Result<usize> {
    Ok(bytes(archive, at, size)?
        .iter()
        .rev()
        .fold(0, |number, byte| (number << 8) | usize::from(*byte)))
}

fn broken() -> Message {
    message!("ports-why-archive-unreadable")
}

fn absent(program: &str) -> Message {
    message!("ports-why-archive-lacks", program)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::{DeflateEncoder, GzEncoder};

    use super::program_in as program;

    /// A zip archive of `files`: each path, its compression method and its contents.
    fn zip(files: &[(&str, u8, &[u8])]) -> Vec<u8> {
        let (mut archive, mut directory) = (Vec::new(), Vec::new());
        for (path, method, contents) in files {
            let data = if *method == 8 {
                let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
                encoder.write_all(contents).unwrap();
                encoder.finish().unwrap()
            } else {
                contents.to_vec()
            };
            let header = u32::try_from(archive.len()).unwrap();
            let length = u16::try_from(path.len()).unwrap().to_le_bytes();
            let packed = u32::try_from(data.len()).unwrap().to_le_bytes();
            let size = u32::try_from(contents.len()).unwrap().to_le_bytes();
            let shared = |out: &mut Vec<u8>| {
                out.extend([20, 0, 0, 0, *method, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
                out.extend(packed);
                out.extend(size);
                out.extend(length);
                out.extend([0, 0]);
            };
            archive.extend(b"PK\x03\x04");
            shared(&mut archive);
            archive.extend(path.as_bytes());
            archive.extend(&data);
            directory.extend(b"PK\x01\x02\x14\x00");
            shared(&mut directory);
            directory.extend([0; 10]);
            directory.extend(header.to_le_bytes());
            directory.extend(path.as_bytes());
        }
        let start = u32::try_from(archive.len()).unwrap().to_le_bytes();
        let size = u32::try_from(directory.len()).unwrap().to_le_bytes();
        let count = u16::try_from(files.len()).unwrap().to_le_bytes();
        archive.extend(directory);
        archive.extend(b"PK\x05\x06\x00\x00\x00\x00");
        archive.extend(count);
        archive.extend(count);
        archive.extend(size);
        archive.extend(start);
        archive.extend([0, 0]);
        archive
    }

    #[test]
    fn the_program_is_taken_out_of_a_zip() {
        let archive = zip(&[
            ("uvx.exe", 0, b"other"),
            ("uv.exe", 8, b"the program, the program"),
            ("stored/uv", 0, b"stored"),
        ]);
        let taken = |name| program("uv.zip", &archive, name);
        assert_eq!(taken("uv.exe").unwrap(), b"the program, the program");
        assert_eq!(taken("uv").unwrap(), b"stored");
        assert!(taken("uvw.exe").is_err());
        assert!(program("uv.zip", b"not a zip", "uv.exe").is_err());
        assert!(program("uv.zip", &archive[..archive.len() / 2], "uv.exe").is_err());
    }

    #[test]
    fn the_program_is_taken_out_of_a_tar_gz() {
        let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
        for (path, contents) in [("uv-x/uvx", &b"other"[..]), ("uv-x/uv", b"the program")] {
            let mut header = tar::Header::new_gnu();
            header.set_size(contents.len() as u64);
            header.set_cksum();
            tar.append_data(&mut header, path, contents).unwrap();
        }
        let archive = tar.into_inner().unwrap().finish().unwrap();
        assert_eq!(
            program("uv.tar.gz", &archive, "uv").unwrap(),
            b"the program"
        );
        assert!(program("uv.tar.gz", &archive, "uv.exe").is_err());
        assert!(program("uv.tar.gz", b"not a tar", "uv").is_err());
    }
}
