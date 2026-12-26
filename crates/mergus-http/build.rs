//! Joins the files of `ui/dist/` in one block for the crate to embed (MG-REQ-1436), or the page
//! that says how to build them when they are not there, so that Rust alone builds the crate.
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::print_stdout,
    reason = "MG-REQ-0130: a build script runs before the program exists; it reads the files to \
              embed and talks to Cargo through its standard output"
)]

use std::error::Error;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let source = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let dist = source.join("../../ui/dist");
    // Cargo watches a folder that is there, and would build the crate every time for one that is
    // not. A folder that cannot be made, as in read-only sources, only costs that time.
    let _ = fs::create_dir_all(&dist);
    println!("cargo:rerun-if-changed={}", dist.display());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/unbuilt.html");

    let mut files = Vec::new();
    if dist.is_dir() {
        collect(&dist, "", &mut files)?;
    }
    files.sort();
    let built = files.iter().any(|(path, _)| path == "index.html");
    if !built {
        let page = fs::read(source.join("src/unbuilt.html"))?;
        files = vec![("index.html".to_owned(), page)];
    }

    let mut block = Vec::new();
    let mut table = String::new();
    for (path, bytes) in &files {
        // Each file follows its path and its length, so the block of other files is another
        // block: `cargo xtask ui-embedded` looks for it in the binary.
        block.extend_from_slice(format!("{path}\n{}\n", bytes.len()).as_bytes());
        let start = block.len();
        block.extend_from_slice(bytes);
        writeln!(table, "    ({path:?}, {start}, {}),", block.len())?;
    }
    let out = PathBuf::from(env::var("OUT_DIR")?);
    fs::write(out.join("files"), block)?;
    let code = format!(
        "/// Whether the files are those of `ui/dist/`.\nconst BUILT: bool = {built};\n\n\
         /// The path of each file and where its bytes start and end in the block.\n\
         const TABLE: &[(&str, usize, usize)] = &[\n{table}];\n"
    );
    fs::write(out.join("table.rs"), code)?;
    Ok(())
}

/// Adds the files of `folder`, by their path from `ui/dist/` with `/` on every system.
fn collect(
    folder: &Path,
    prefix: &str,
    files: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), Box<dyn Error>> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|name| format!("{} is not UTF-8", name.display()))?;
        let path = format!("{prefix}{name}");
        if entry.file_type()?.is_dir() {
            collect(&entry.path(), &format!("{path}/"), files)?;
        } else {
            files.push((path, fs::read(entry.path())?));
        }
    }
    Ok(())
}
