//! What the upkeep finds in a project.

use mergus_contracts::{Diagnostic, Told};

use crate::UpkeepError;

impl From<&UpkeepError> for Diagnostic {
    fn from(error: &UpkeepError) -> Self {
        Self::of_code(error.code(), error.text())
    }
}
