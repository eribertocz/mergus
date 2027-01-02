//! Pauta, the format a model is written in: the rules of `vendor/pauta/spec/`, one function for
//! each group (MG-REQ-0600). Nothing here knows Mergus: a rule is what Pauta says.

mod declaration;
mod example;
mod fault;
mod fields;
mod files;
mod given;
mod literal;
mod names;
mod pivot;
mod prepare;
mod query;
mod result;
mod schema;
mod script;
mod shape;
#[cfg(test)]
mod tests;
mod tool;
mod trial;
mod types;
mod values;
pub mod yaml;

use std::path::Path;

use mergus_ports::FileSystem;

pub(crate) use declaration::PYTHON;
pub use declaration::{
    Check, Code, CodeFile, Column, DUCKDB, Declaration, History, Input, Parts, RESULT,
};
pub use example::new_model_files;
pub use fault::{Fault, Rule};
pub(crate) use files::SUFFIX;
pub use files::read_declaration;
pub use given::accepted_columns;
pub use literal::Literal;
pub use prepare::{code_alone, describe_query, describe_reading, prepare_checks, prepare_queries};
pub use query::{Query, read_names, read_query};
pub use result::{check_result, declared_result};
pub use shape::{Breaking, Shape, breaking_detail};
pub use trial::{Difference, Example, Row, difference, row_query};
pub use types::DataType;

use crate::LayoutError;

/// The version of Pauta that this Mergus reads.
pub const PAUTA_VERSION: u32 = 1;

/// The commit of Pauta whose documents, schema and cases are in `vendor/pauta/` (MG-REQ-0600.1).
pub const PAUTA_COMMIT: &str = "5951f0186e941fa4b69fd240c0035574c74e86bc";

/// The declarations under each of `folders` of `root` in the order of their paths, those with
/// nothing wrong in themselves, and every rule that they break. Their code is in `inside`, a
/// folder of `root`.
///
/// # Errors
///
/// The file system port failed, or the schema of Pauta cannot be compiled.
pub fn read_declarations(
    files: &dyn FileSystem,
    root: &Path,
    inside: &str,
    folders: &[&str],
) -> Result<(Vec<Declaration>, Vec<Fault>), LayoutError> {
    let files::Files {
        mut declarations,
        mut faults,
    } = files::read_files(files, (root, inside), folders)?;
    names::settle(&mut declarations);
    faults.extend(fields::problems(&declarations));
    Ok((declarations, faults))
}

/// `name` in the one form its characters are compared in: canonical composition (NFC).
#[must_use]
pub fn nfc(name: &str) -> String {
    // Almost every name, which has one form only.
    if name.is_ascii() {
        return name.to_owned();
    }
    let normalizer = icu_normalizer::ComposingNormalizerBorrowed::new_nfc();
    normalizer.normalize(name).into_owned()
}

/// `name` as names are compared: two with the same result are one name (MG-REQ-0608.2).
#[must_use]
pub fn comparable(name: &str) -> String {
    nfc(name).to_lowercase()
}

/// `path` relative to `root`, its parts separated by `/`.
pub(crate) fn relative(root: &Path, path: &Path) -> String {
    let path = path.strip_prefix(root).unwrap_or(path);
    let parts = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy());
    parts.collect::<Vec<_>>().join("/")
}
