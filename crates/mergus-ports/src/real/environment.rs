//! The environment of the operating-system process.

use std::path::PathBuf;

use crate::{Environment, Operation, Place, PortError, PortName, message};

/// The command line, current directory and variables of this process.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealEnvironment;

impl Environment for RealEnvironment {
    fn args(&self) -> Vec<String> {
        std::env::args_os()
            .skip(1)
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect()
    }

    fn current_dir(&self) -> Result<PathBuf, PortError> {
        std::env::current_dir().map_err(|error| {
            Place::new(
                PortName::Environment,
                Operation::Read,
                message!("ports-current-directory"),
            )
            .io(&error)
        })
    }

    fn var(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::env::vars_os()
            .filter_map(|(name, value)| value.to_str().and(name.into_string().ok()))
            .collect();
        names.sort();
        names
    }

    /// `XDG_CONFIG_HOME` when it is an absolute path, otherwise `.config` under `HOME`; on
    /// Windows, `APPDATA`.
    fn config_dir(&self) -> Option<PathBuf> {
        if cfg!(windows) {
            return absolute(self.var("APPDATA"));
        }
        absolute(self.var("XDG_CONFIG_HOME"))
            .or_else(|| absolute(self.var("HOME")).map(|home| home.join(".config")))
    }

    /// `LOCALAPPDATA` on Windows; `Library/Caches` under `HOME` on macOS; elsewhere
    /// `XDG_CACHE_HOME` when it is an absolute path, otherwise `.cache` under `HOME`.
    fn cache_dir(&self) -> Option<PathBuf> {
        if cfg!(windows) {
            return absolute(self.var("LOCALAPPDATA"));
        }
        let home = || absolute(self.var("HOME"));
        if cfg!(target_os = "macos") {
            return home().map(|home| home.join("Library").join("Caches"));
        }
        absolute(self.var("XDG_CACHE_HOME")).or_else(|| home().map(|home| home.join(".cache")))
    }

    #[cfg(unix)]
    fn account(&self) -> Result<String, PortError> {
        let uid = nix::unistd::Uid::effective();
        Ok(match nix::unistd::User::from_uid(uid) {
            Ok(Some(user)) => user.name,
            Ok(None) | Err(_) => format!("uid:{uid}"),
        })
    }

    /// The SID of the process token, in string form (`S-1-5-...`), read through a safe API.
    #[cfg(windows)]
    fn account(&self) -> Result<String, PortError> {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind, get_current_pid};
        let sid = get_current_pid().ok().and_then(|pid| {
            let mut system = System::new().ok()?;
            system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[pid]),
                false,
                ProcessRefreshKind::nothing().with_user(UpdateKind::Always),
            );
            system
                .process(pid)?
                .user_id()
                .map(|uid| (**uid).to_string())
        });
        sid.map(|sid| format!("sid:{sid}")).ok_or_else(|| {
            Place::new(
                PortName::Environment,
                Operation::Read,
                message!("ports-process-sid"),
            )
            .failed(message!("ports-why-unsaid"))
        })
    }

    /// `gethostname`, through a safe API; no variable is read.
    #[cfg(unix)]
    fn host_name(&self) -> Option<String> {
        let name = nix::unistd::gethostname().ok()?;
        let name = name.to_string_lossy().into_owned();
        (!name.is_empty()).then_some(name)
    }

    /// The computer name the system reports, through a safe API; no variable is read.
    #[cfg(windows)]
    fn host_name(&self) -> Option<String> {
        sysinfo::System::host_name()
            .ok()
            .filter(|name| !name.is_empty())
    }

    #[cfg(unix)]
    fn display_language(&self) -> Option<String> {
        None
    }

    #[cfg(windows)]
    fn display_language(&self) -> Option<String> {
        sys_locale::get_locale()
    }
}

/// Returns `value` as a path when it is set and absolute.
fn absolute(value: Option<String>) -> Option<PathBuf> {
    value.map(PathBuf::from).filter(|path| path.is_absolute())
}

#[cfg(test)]
mod tests {
    use super::RealEnvironment;
    use crate::Environment;

    #[test]
    fn real_environment_knows_the_current_directory_and_the_path() {
        let environment = RealEnvironment;
        assert!(environment.current_dir().unwrap().is_absolute());
        assert!(environment.var("PATH").is_some());
        // The case of a name is the one of the system: `Path` on Windows.
        let names = environment.names();
        assert!(names.iter().any(|name| name.eq_ignore_ascii_case("PATH")));
        assert_eq!(environment.var("MERGUS_PORTS_TEST_UNSET_VARIABLE"), None);
        if let Some(cache_dir) = environment.cache_dir() {
            assert!(cache_dir.is_absolute());
        }
        let _ = environment.args();
        assert_ne!(environment.host_name().as_deref(), Some(""));
    }
}
