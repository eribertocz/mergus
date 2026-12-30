//! What a [`ProjectError`] tells about itself: its code and where it was found.

use super::ProjectError;

impl ProjectError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidName { .. } => "MG-0302",
            Self::InvalidToml { .. } => "MG-0303",
            Self::UnknownKey { .. } => "MG-0304",
            Self::InvalidValue { .. } => "MG-0305",
            Self::Expression { .. } => "MG-0306",
            Self::NonFiniteFloat { .. } => "MG-0307",
            Self::InvalidSchedule { .. } => "MG-0712",
            Self::UnknownSection { .. } => "MG-0308",
            Self::LiteralSecret { .. } | Self::MalformedReference { .. } => "MG-0309",
            Self::InvalidIds { .. } => "MG-0310",
            Self::DuplicateIdsEntry { .. } => "MG-0311",
            Self::DuplicateIdentifier { .. } => "MG-0312",
            Self::UndeclaredSeed { .. } => "MG-0613",
            Self::SeedWithoutFile { .. } => "MG-0614",
            Self::UnknownSeedKey { .. } => "MG-0615",
            Self::UnknownSeedType { .. } => "MG-0616",
            Self::InvalidTest { code, .. } => code,
            Self::Pauta(fault) => fault.rule.code(),
            Self::Undeclared { .. } | Self::FormerForm { .. } => "MG-0662",
            Self::RepeatedTable { .. } => "MG-0317",
            Self::WrongSchema { .. } => "MG-0318",
            Self::Python(error) => error.code(),
        }
    }

    /// Returns the rule of Pauta that the model breaks, such as `T203`, when it is one
    /// (MG-REQ-0600.4).
    #[must_use]
    pub fn rule(&self) -> Option<String> {
        match self {
            Self::Pauta(fault) => Some(fault.rule.to_string()),
            _ => None,
        }
    }

    /// Returns the path that caused the error, relative to the project root.
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::InvalidName { path, .. }
            | Self::InvalidToml { path, .. }
            | Self::UnknownKey { path, .. }
            | Self::InvalidValue { path, .. }
            | Self::InvalidTest { path, .. }
            | Self::Expression { path, .. }
            | Self::NonFiniteFloat { path, .. }
            | Self::UnknownSection { path, .. }
            | Self::LiteralSecret { path, .. }
            | Self::MalformedReference { path, .. }
            | Self::InvalidIds { path, .. }
            | Self::DuplicateIdsEntry { path, .. }
            | Self::DuplicateIdentifier { path, .. }
            | Self::UndeclaredSeed { path, .. }
            | Self::SeedWithoutFile { path, .. }
            | Self::UnknownSeedKey { path, .. }
            | Self::InvalidSchedule { path, .. }
            | Self::Undeclared { path, .. }
            | Self::FormerForm { path, .. }
            | Self::WrongSchema { path, .. }
            | Self::RepeatedTable { path, .. }
            | Self::UnknownSeedType { path, .. } => path,
            Self::Pauta(fault) => &fault.path,
            Self::Python(error) => error.path(),
        }
    }

    /// Returns the line of the file that caused the error, from 1, when there is one.
    #[must_use]
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::InvalidName { .. }
            | Self::DuplicateIdentifier { .. }
            | Self::UndeclaredSeed { .. } => None,
            Self::InvalidToml { line, .. }
            | Self::UnknownKey { line, .. }
            | Self::InvalidValue { line, .. }
            | Self::InvalidTest { line, .. }
            | Self::Expression { line, .. }
            | Self::NonFiniteFloat { line, .. }
            | Self::UnknownSection { line, .. }
            | Self::LiteralSecret { line, .. }
            | Self::MalformedReference { line, .. }
            | Self::InvalidIds { line, .. }
            | Self::DuplicateIdsEntry { line, .. }
            | Self::SeedWithoutFile { line, .. }
            | Self::UnknownSeedKey { line, .. }
            | Self::InvalidSchedule { line, .. }
            | Self::WrongSchema { line, .. }
            | Self::RepeatedTable { line, .. }
            | Self::UnknownSeedType { line, .. } => Some(*line),
            Self::Undeclared { .. } | Self::FormerForm { .. } => Some(1),
            Self::Pauta(fault) => fault.line,
            Self::Python(error) => error.line(),
        }
    }

    /// Returns the column of the line that caused the error, from 1, when there is one.
    #[must_use]
    pub fn column(&self) -> Option<usize> {
        match self {
            Self::Pauta(fault) => fault.column,
            Self::Python(error) => error.column(),
            _ => None,
        }
    }

    /// Returns the configuration key that caused the error, dotted from the root of its file.
    #[must_use]
    pub fn key(&self) -> Option<&str> {
        match self {
            Self::InvalidName { .. }
            | Self::InvalidToml { .. }
            | Self::DuplicateIdentifier { .. }
            | Self::UndeclaredSeed { .. }
            | Self::SeedWithoutFile { .. }
            | Self::InvalidTest { .. }
            | Self::Pauta(_)
            | Self::Undeclared { .. }
            | Self::FormerForm { .. }
            | Self::WrongSchema { .. }
            | Self::RepeatedTable { .. }
            | Self::Python(_) => None,
            Self::InvalidIds { key, .. } => key.as_deref(),
            Self::UnknownKey { key, .. }
            | Self::InvalidValue { key, .. }
            | Self::Expression { key, .. }
            | Self::NonFiniteFloat { key, .. }
            | Self::UnknownSection { section: key, .. }
            | Self::LiteralSecret { key, .. }
            | Self::MalformedReference { key, .. }
            | Self::DuplicateIdsEntry { second: key, .. }
            | Self::UnknownSeedKey { key, .. }
            | Self::InvalidSchedule { key, .. }
            | Self::UnknownSeedType { key, .. } => Some(key),
        }
    }
}
