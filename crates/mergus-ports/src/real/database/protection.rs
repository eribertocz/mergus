//! The protection of DuckDB's connections: extensions whose signature DuckDB rejects
//! (MG-REQ-1058.1) and the temporary directory DuckDB spills to (MG-REQ-1053.2).

use std::path::Path;

use duckdb::Config;

use super::resources::limited;
use super::{RealDatabase, failed};
use crate::{Extension, PortError};

#[cfg(test)]
mod tests;

/// The word of DuckDB's refusal of an extension whose signature is missing or invalid.
const UNSIGNED: &str = "signature";

/// The failure to load `extension`, cached under `cache_dir`, with `error`:
/// [`PortError::ExtensionRejected`] when DuckDB rejects its signature, which is never
/// retried unsigned (MG-REQ-1058.1); [`PortError::Failed`] otherwise.
pub(super) fn not_loaded(
    extension: Extension,
    cache_dir: &Path,
    error: duckdb::Error,
) -> PortError {
    let detail = error.to_string();
    if detail.contains(UNSIGNED) {
        PortError::ExtensionRejected {
            extension: extension.name().to_owned(),
            cache_dir: cache_dir.to_path_buf(),
            detail,
        }
    } else {
        failed(error)
    }
}

/// `config` with DuckDB's `temp_directory` set to `dir`, when there is one (MG-REQ-1053.2).
///
/// # Errors
///
/// Fails with [`PortError::Failed`] when `dir` is not valid Unicode or DuckDB refuses it.
fn spilling(config: Config, dir: Option<&Path>) -> Result<Config, PortError> {
    let Some(dir) = dir else {
        return Ok(config);
    };
    let text = dir.to_str().ok_or_else(|| {
        PortError::Failed(format!(
            "the temporary directory `{}` is not valid Unicode",
            dir.display()
        ))
    })?;
    config.with("temp_directory", text).map_err(failed)
}

impl RealDatabase {
    /// Returns the configuration of every connection.
    pub(super) fn config(&self) -> Result<Config, PortError> {
        let dir = self.extension_dir.to_str().ok_or_else(|| {
            PortError::Failed(format!(
                "the extension directory `{}` is not valid Unicode",
                self.extension_dir.display()
            ))
        })?;
        let mut config = Config::default()
            .enable_autoload_extension(false)
            .and_then(|config| config.with("autoinstall_known_extensions", "false"))
            .and_then(|config| config.with("allow_unsigned_extensions", "false"))
            .and_then(|config| config.with("extension_directory", dir))
            .map_err(failed)?;
        config = spilling(config, self.temp_directory.as_deref())?;
        config = limited(config, self.limit)?;
        if let Some(repository) = &self.repository {
            config = config
                .with("custom_extension_repository", repository)
                .map_err(failed)?;
        }
        Ok(config)
    }

    /// Returns a copy of this database whose connections spill to `dir` (MG-REQ-1053.2).
    pub(super) fn spilling_into(&self, dir: &Path) -> Self {
        Self {
            temp_directory: Some(dir.to_path_buf()),
            ..self.clone()
        }
    }
}
