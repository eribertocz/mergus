//! The licenses of the components of the CycloneDX SBOMs (MG-REQ-1631.2).

use std::path::Path;

use crate::failure::Failure;
use crate::json::Json;
use crate::workspace;

/// Runs `cargo xtask release-licenses` on the SBOMs at `paths`.
///
/// # Errors
///
/// Fails, listing every component without an SPDX license, when there is one, when an SBOM
/// has no component, when no path is given, or when an SBOM cannot be read.
pub(crate) fn check(paths: &[String]) -> Result<(), Failure> {
    if paths.is_empty() {
        return Err(Failure::new(
            "usage: cargo xtask release-licenses <sbom>...",
        ));
    }
    let mut problems = Vec::new();
    for path in paths {
        let sbom = Json::parse(&workspace::read(Path::new(path))?)?;
        problems.extend(
            findings(&sbom)
                .into_iter()
                .map(|finding| format!("{path}: {finding}")),
        );
    }
    Failure::from_problems("release-licenses", &problems)
}

/// The components of `sbom` whose license is not an SPDX expression or identifier: the one
/// it describes, those it lists, and those nested in them.
pub(super) fn findings(sbom: &Json) -> Vec<String> {
    let mut findings = Vec::new();
    let listed = sbom.get("components").map_or(&[][..], Json::items);
    if listed.is_empty() {
        findings.push("lists no component".to_owned());
    }
    let described = sbom
        .get("metadata")
        .and_then(|metadata| metadata.get("component"));
    for component in described.into_iter().chain(listed) {
        judge(component, &mut findings);
    }
    findings
}

/// Adds the finding on `component` and on each component nested in it.
fn judge(component: &Json, findings: &mut Vec<String>) {
    let licenses = component.get("licenses").map_or(&[][..], Json::items);
    if licenses.is_empty() || !licenses.iter().all(is_spdx) {
        let text = |key: &str| component.get(key).and_then(Json::as_str).unwrap_or("?");
        findings.push(format!(
            "{} {}: no SPDX `expression` or `license.id` (MG-REQ-1631.2)",
            text("name"),
            text("version")
        ));
    }
    for nested in component.get("components").map_or(&[][..], Json::items) {
        judge(nested, findings);
    }
}

/// Whether an entry of `licenses` holds a non-empty `expression` or `license.id`.
fn is_spdx(entry: &Json) -> bool {
    let id = entry.get("license").and_then(|license| license.get("id"));
    entry
        .get("expression")
        .or(id)
        .and_then(Json::as_str)
        .is_some_and(|value| !value.is_empty())
}
