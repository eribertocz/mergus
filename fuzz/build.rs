//! Copies the sources of `mergus-cli` and writes the list of its modules, for the targets
//! whose parser is private to that binary: they include the list, so its modules are theirs.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

fn main() -> io::Result<()> {
    let krate = Path::new("..").join("crates").join("mergus-cli");
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or(io::ErrorKind::NotFound)?).join("cli");
    if out.exists() {
        fs::remove_dir_all(&out)?;
    }
    let sources = krate.join("src");
    copy(&sources, &out.join("src"))?;
    println!("cargo::rerun-if-changed={}", sources.display());
    let main = fs::read_to_string(sources.join("main.rs"))?;
    let mut modules: String = main
        .lines()
        .filter(|line| line.starts_with("mod ") && line.ends_with(';') && *line != "mod tests;")
        .map(|line| format!("{line}\n"))
        .collect();
    // The modules the binary takes from the runtime, which its own modules name.
    const SHARED: &str = "pub(crate) use mergus_runtime::commands::{";
    let shared = main.find(SHARED).and_then(|start| {
        let rest = main.get(start..)?;
        rest.get(..=rest.find(';')?)
    });
    modules.push_str(shared.ok_or(io::ErrorKind::InvalidData)?);
    fs::write(out.join("src").join("modules.rs"), modules)
}

/// Copies every file under `from` to the same place under `to`.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
