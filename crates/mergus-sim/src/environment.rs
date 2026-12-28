//! A simulated environment: arguments, current directory, variables, configuration and
//! cache directories, the host name and the account set by the test.

use std::collections::BTreeMap;
use std::path::PathBuf;

use mergus_ports::{Environment, Operation, Place, PortError, PortName};

/// Environment variables and a configuration directory given at creation; no arguments and
/// no current directory and no cache directory until [`SimEnvironment::with_args`],
/// [`SimEnvironment::with_current_dir`] and [`SimEnvironment::with_cache_dir`] set them; the
/// host name is [`SimEnvironment::DEFAULT_HOST_NAME`] until
/// [`SimEnvironment::with_host_name`] sets another.
#[derive(Clone, Debug, Default)]
pub struct SimEnvironment {
    args: Vec<String>,
    current_dir: Option<PathBuf>,
    vars: BTreeMap<String, String>,
    config_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    host_name: Option<String>,
    account: Option<String>,
    display_language: Option<String>,
}

impl SimEnvironment {
    /// The account of an environment given none.
    pub const DEFAULT_ACCOUNT: &'static str = "sim";

    /// The host name of an environment given none.
    pub const DEFAULT_HOST_NAME: &'static str = "sim-host";

    /// Returns an environment with `vars` and the configuration directory `config_dir`.
    #[must_use]
    pub fn new<I, K, V>(vars: I, config_dir: Option<PathBuf>) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        Self {
            args: Vec::new(),
            current_dir: None,
            vars: vars
                .into_iter()
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
            config_dir,
            cache_dir: None,
            host_name: None,
            account: None,
            display_language: None,
        }
    }

    /// Returns this environment with the command-line arguments `args`, after the program
    /// name.
    #[must_use]
    pub fn with_args<I, A>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = A>,
        A: Into<String>,
    {
        self.args = args.into_iter().map(Into::into).collect();
        self
    }

    /// Returns this environment with the current directory `current_dir`.
    #[must_use]
    pub fn with_current_dir(mut self, current_dir: impl Into<PathBuf>) -> Self {
        self.current_dir = Some(current_dir.into());
        self
    }

    /// Returns this environment with the host name `host_name`; an empty name is none, as
    /// the port reports it when the system reports no name.
    #[must_use]
    pub fn with_host_name(mut self, host_name: impl Into<String>) -> Self {
        self.host_name = Some(host_name.into());
        self
    }

    /// Returns this environment with the operating-system account `account`, which
    /// [`Environment::account`] returns instead of [`SimEnvironment::DEFAULT_ACCOUNT`].
    #[must_use]
    pub fn with_account(mut self, account: impl Into<String>) -> Self {
        self.account = Some(account.into());
        self
    }

    /// Returns this environment with the display language `language`, as Windows reports it.
    #[must_use]
    pub fn with_display_language(mut self, language: impl Into<String>) -> Self {
        self.display_language = Some(language.into());
        self
    }

    /// Returns this environment with the user cache directory `cache_dir`.
    #[must_use]
    pub fn with_cache_dir(mut self, cache_dir: impl Into<PathBuf>) -> Self {
        self.cache_dir = Some(cache_dir.into());
        self
    }
}

impl Environment for SimEnvironment {
    fn args(&self) -> Vec<String> {
        self.args.clone()
    }

    /// Fails with [`PortError::NotFound`] when no current directory was set.
    fn current_dir(&self) -> Result<PathBuf, PortError> {
        self.current_dir.clone().ok_or_else(|| {
            PortError::NotFound(Place::new(
                PortName::Environment,
                Operation::Read,
                "the current directory",
            ))
        })
    }

    fn var(&self, name: &str) -> Option<String> {
        self.vars.get(name).cloned()
    }

    fn names(&self) -> Vec<String> {
        self.vars.keys().cloned().collect()
    }

    fn config_dir(&self) -> Option<PathBuf> {
        self.config_dir.clone()
    }

    fn cache_dir(&self) -> Option<PathBuf> {
        self.cache_dir.clone()
    }

    fn account(&self) -> Result<String, PortError> {
        Ok(self
            .account
            .clone()
            .unwrap_or_else(|| Self::DEFAULT_ACCOUNT.to_owned()))
    }

    fn display_language(&self) -> Option<String> {
        self.display_language.clone()
    }

    fn host_name(&self) -> Option<String> {
        match &self.host_name {
            None => Some(Self::DEFAULT_HOST_NAME.to_owned()),
            Some(name) => (!name.is_empty()).then(|| name.clone()),
        }
    }
}
