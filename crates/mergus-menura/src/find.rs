//! Which Menura a command runs (MG-REQ-0221): the one the person names, the one on `PATH`, or
//! Mergus's own copy, downloaded from the release of the pin and checked against the SHA-256
//! recorded in Mergus before anything in it is read.

use mergus_contracts::{Text, Value, text};
use std::env::consts::{ARCH, EXE_SUFFIX, OS};
use std::path::{Path, PathBuf};

use mergus_contracts::hash::sha256_hex;
use mergus_contracts::names::{MENURA_ARCHIVES, MENURA_PROGRAM, MENURA_REPOSITORY, MENURA_VERSION};
use mergus_ports::{
    EntryKind, Environment, FileSystem, Network, PortError, Process, download, program_in,
};

use crate::{Menura, MenuraError};

/// The variable that names the program, by its absolute path (MG-REQ-0221.1).
const VARIABLE: &str = "MERGUS_MENURA";

/// The variable that forbids the download when it is `1` (MG-REQ-0221.4).
const NO_DOWNLOAD: &str = "MERGUS_NO_DOWNLOAD";

/// The archive of a release for one platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Archive<'a> {
    /// The name of its file.
    pub file: &'a str,
    /// Its SHA-256, in lowercase hexadecimal digits.
    pub sha256: &'a str,
}

impl Archive<'static> {
    /// The archive of the pinned release for this platform; `None` when the release has none.
    #[must_use]
    pub fn of_this_platform() -> Option<Self> {
        let mut archives = MENURA_ARCHIVES.iter();
        archives
            .find(|(system, processor, ..)| (*system, *processor) == (OS, ARCH))
            .map(|(_, _, file, sha256)| Self { file, sha256 })
    }
}

/// Where the program a command runs comes from (MG-REQ-0221.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The variable `MERGUS_MENURA`.
    Variable,
    /// `PATH`.
    Path,
    /// Mergus's own copy, in its cache.
    Own,
}

impl Origin {
    /// The origin, as `mergus doctor` shows it.
    #[must_use]
    pub fn describe(self) -> Text {
        match self {
            Self::Variable => text!("menura-the-variable"),
            Self::Path => Text::verbatim("`PATH`"),
            Self::Own => text!("menura-the-download"),
        }
    }
}

/// The program found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Its file.
    pub program: String,
    /// Its version, which Mergus accepts.
    pub version: String,
    /// Where it comes from.
    pub origin: Origin,
    /// The programs on `PATH` that were not used, and why, each in one sentence.
    pub notices: Vec<Text>,
}

/// Finds the Menura of the project at `project` on the machine of its ports.
#[derive(Clone, Copy)]
pub struct Finder<'a> {
    /// Runs each program, to ask its version.
    pub process: &'a dyn Process,
    /// Its variables.
    pub environment: &'a dyn Environment,
    /// Its files.
    pub files: &'a dyn FileSystem,
    /// The network of the download.
    pub network: &'a dyn Network,
    /// The root of the project: no program in it is ever run.
    pub project: &'a Path,
    /// The cache directory of Mergus (MG-REQ-1550); `None` when there is none.
    pub cache: Option<&'a Path>,
    /// The archive that is downloaded; `None` when the release has none for this platform.
    pub archive: Option<Archive<'a>>,
    /// Whether the command may download: one that changes nothing may not.
    pub may_download: bool,
}

impl Finder<'_> {
    /// The first program Mergus accepts, in the order of MG-REQ-0221. Each one gives its version
    /// by migrating `model`, the semantic model of the project (MG-REQ-0299.4).
    ///
    /// # Errors
    ///
    /// Fails when the program `MERGUS_MENURA` names cannot be used, when no program is found and
    /// none can be downloaded, when the archive is not the one of the release, when the cache
    /// cannot hold it, and when `model` does not compile.
    pub fn find(&self, model: &Path) -> Result<Found, MenuraError> {
        if let Some(program) = self.environment.var(VARIABLE) {
            return self.named(program, model);
        }
        let mut notices = Vec::new();
        for program in self.on_path() {
            match self.version(&program, model) {
                Ok(version) => {
                    return Ok(Found {
                        program,
                        version,
                        origin: Origin::Path,
                        notices,
                    });
                }
                // The model is at fault, whatever program reads it.
                Err(error @ MenuraError::Compile { .. }) => return Err(error),
                Err(error) => notices.push(text!("menura-not-used", error = &error)),
            }
        }
        let program = self
            .own_copy()
            .map_err(|error| told(error, notices.clone()))?;
        let program = program.display().to_string();
        let version = self.version(&program, model)?;
        Ok(Found {
            program,
            version,
            origin: Origin::Own,
            notices,
        })
    }

    /// The program `program` that the person names, and nothing else (MG-REQ-0221.1).
    fn named(&self, program: String, model: &Path) -> Result<Found, MenuraError> {
        if !Path::new(&program).is_absolute() {
            let program = text!("menura-program-of", program, variable = VARIABLE);
            return Err(MenuraError::Missing { program });
        }
        let version = self.version(&program, model)?;
        Ok(Found {
            program,
            version,
            origin: Origin::Variable,
            notices: Vec::new(),
        })
    }

    /// The version of `program`, which Mergus accepts.
    fn version(&self, program: &str, model: &Path) -> Result<String, MenuraError> {
        Menura::at(self.process, self.environment, program).probe_version(model)
    }

    /// The files named `menura` on `PATH`, in its order, without the entries that are relative or
    /// lie inside the project (MG-REQ-0221.2): opening a project never runs a program of it.
    fn on_path(&self) -> Vec<String> {
        let path = self.environment.var("PATH").unwrap_or_default();
        let project = self.real(self.project);
        let outside = |path: &Path| !self.real(path).starts_with(&project);
        std::env::split_paths(&path)
            .filter(|folder| folder.is_absolute() && outside(folder))
            .map(|folder| folder.join(program_name()))
            .filter(|file| {
                let entry = self.files.entry(&self.real(file));
                entry.is_ok_and(|entry| entry.kind == EntryKind::File) && outside(file)
            })
            .map(|file| file.display().to_string())
            .collect()
    }

    /// `path` without symbolic links, or as it is when it does not exist.
    fn real(&self, path: &Path) -> PathBuf {
        let real = self.files.canonicalize(path);
        real.unwrap_or_else(|_| path.to_path_buf())
    }

    /// Mergus's own copy of the program, in `menura/<version>/` under the cache
    /// (MG-REQ-0221.3). The archive it comes from is kept beside it and checked each time, so
    /// that no other program is ever run from there: a project can set where the cache is.
    fn own_copy(&self) -> Result<PathBuf, MenuraError> {
        let archive = self.archive.ok_or_else(|| MenuraError::NotFound {
            cause: text!("menura-no-archive", os = OS, arch = ARCH),
        })?;
        let cache = self.cache.ok_or_else(|| MenuraError::NotFound {
            cause: text!("menura-no-cache"),
        })?;
        let folder = cache.join(MENURA_PROGRAM).join(MENURA_VERSION);
        let not_kept = |reason: Text| MenuraError::NotKept {
            folder: folder.display().to_string(),
            reason,
        };
        let bytes = self.archive(&folder, archive)?;
        let contents = program_in(archive.file, &bytes, &program_name())
            .map_err(|error| not_kept(error.text()))?;
        let program = folder.join(program_name());
        match self.files.read(&program) {
            Ok(found) if found == contents => return Ok(program),
            Ok(_) => self.files.remove_file(&program),
            Err(PortError::NotFound(_)) => Ok(()),
            Err(error) => Err(error),
        }
        .and_then(|()| self.files.write_new_program(&program, &contents))
        .or_else(kept_by_another)
        .map_err(|error| not_kept(error.text()))?;
        Ok(program)
    }

    /// The bytes of `archive`, with the SHA-256 of the release: those of its file in `folder`, or
    /// those downloaded, which are then kept there, whole or not at all.
    fn archive(&self, folder: &Path, archive: Archive<'_>) -> Result<Vec<u8>, MenuraError> {
        let not_kept = |error: PortError| MenuraError::NotKept {
            folder: folder.display().to_string(),
            reason: error.text(),
        };
        let file = folder.join(archive.file);
        match self.files.read(&file) {
            Ok(bytes) => {
                let checked = checked(&file.display().to_string(), &bytes, archive);
                if checked.is_err() {
                    self.files.remove_file(&file).map_err(not_kept)?;
                }
                return checked.map(|()| bytes);
            }
            Err(PortError::NotFound(_)) => {}
            Err(error) => return Err(not_kept(error)),
        }
        let bytes = self.downloaded(archive)?;
        self.files
            .create_dir_all(folder)
            .and_then(|()| self.files.write_new(&file, &bytes))
            .or_else(kept_by_another)
            .map_err(not_kept)?;
        Ok(bytes)
    }

    /// The bytes of `archive`, from the release of the pin. One that is not the archive of the
    /// release is never written.
    fn downloaded(&self, archive: Archive<'_>) -> Result<Vec<u8>, MenuraError> {
        let not_found = |cause: Text| MenuraError::NotFound { cause };
        if self.environment.var(NO_DOWNLOAD).as_deref() == Some("1") {
            let cause = text!("menura-none-forbidden", no_download = NO_DOWNLOAD);
            return Err(not_found(cause));
        }
        if !self.may_download {
            return Err(not_found(text!("menura-none-yet")));
        }
        let file = archive.file;
        let url = format!("{MENURA_REPOSITORY}/releases/download/v{MENURA_VERSION}/{file}");
        let bytes = download(self.network, &url).map_err(|error| {
            not_found(text!(
                "menura-none-and",
                error = error.message().text::<Text, _>()
            ))
        })?;
        checked(&url, &bytes, archive).map(|()| bytes)
    }
}

/// The name of the file of the program on this platform.
fn program_name() -> String {
    format!("{MENURA_PROGRAM}{EXE_SUFFIX}")
}

/// Checks that `bytes`, those of `file`, are those of `archive`.
fn checked(file: &str, bytes: &[u8], archive: Archive<'_>) -> Result<(), MenuraError> {
    let found = sha256_hex(bytes);
    if found == archive.sha256 {
        return Ok(());
    }
    Err(MenuraError::Differs {
        file: file.to_owned(),
        found,
        expected: archive.sha256.to_owned(),
    })
}

/// A file that another command wrote first is whole, and is the same one.
fn kept_by_another(error: PortError) -> Result<(), PortError> {
    match error {
        PortError::Conflict(_) => Ok(()),
        error => Err(error),
    }
}

/// `error`, which also says why the programs of `notices` were not used.
fn told(error: MenuraError, notices: Vec<Text>) -> MenuraError {
    match error {
        MenuraError::NotFound { cause } if !notices.is_empty() => MenuraError::NotFound {
            cause: text!(
                "menura-after-notices",
                notices = Value::Listed(notices, "; "),
                cause
            ),
        },
        error => error,
    }
}
