//! What `versions` shows for a person (MG-REQ-0552.2), and the version a preview read.

use mergus_contracts::generated::mergus_events_v1::StoreVersion;
use mergus_contracts::{Text, text};

use super::preview::printed;

/// `versions` for a person, one line each.
pub(super) fn lines(versions: &[StoreVersion]) -> Vec<Text> {
    if versions.is_empty() {
        return vec![Text::new("cli-versions-none")];
    }
    versions.iter().map(line).collect()
}

/// The number, the time, the reason and the person of `version`.
fn line(version: &StoreVersion) -> Text {
    let (number, at) = (version.number.to_string(), &version.committed_at);
    let by = version.by.as_deref().map(printed).unwrap_or_default();
    match (&version.reason, &version.run_id) {
        (Some(reason), Some(run)) => {
            text!("cli-version", number, at, reason = printed(reason), by, run)
        }
        _ if by.is_empty() => text!("cli-version-elsewhere", number, at),
        _ => text!("cli-version-elsewhere-by", number, at, by),
    }
}

#[cfg(test)]
mod tests {
    use mergus_contracts::Language;
    use mergus_contracts::generated::mergus_events_v1::StoreVersion;

    /// What a person reads of `versions`.
    fn lines(versions: &[StoreVersion]) -> String {
        crate::text::shown(&super::lines(versions), Language::English)
    }

    #[test]
    fn mg_req_0552_2_a_version_of_another_program_is_listed_as_such() {
        let version = |number, reason: Option<&str>, by: Option<&str>| StoreVersion {
            number,
            committed_at: "2026-11-02T06:00:12.000Z".to_owned(),
            reason: reason.map(str::to_owned),
            by: by.map(str::to_owned),
            run_id: reason.map(|_| "0af7".to_owned()),
        };
        let versions = [
            version(43, Some("load of raw.sales"), Some("ana")),
            version(42, None, Some("eve\u{1b}[2J")),
            version(41, None, None),
        ];
        insta::assert_snapshot!(lines(&versions), @r"
        43  2026-11-02T06:00:12.000Z  load of raw.sales  by ana, run 0af7
        42  2026-11-02T06:00:12.000Z  written by another program, by eve\u{1b}[2J
        41  2026-11-02T06:00:12.000Z  written by another program
        ");
        insta::assert_snapshot!(lines(&[]), @"No version of the store.");
    }
}
