//! MG-REQ-1054.2, MG-REQ-1054.4: the hash chain of the audit log.

use mergus_security::{FIRST_PREVIOUS, line_hash, link_after, verify_audit};
use serde_json::json;

#[cfg(test)]
/// A log of `count` chained lines.
fn log(count: u64) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for number in 0..count {
        let first = (1, FIRST_PREVIOUS.to_owned());
        let (sequence, previous) = lines.last().map_or(first, |last| link_after(last, number));
        lines
            .push(json!({"sequence": sequence, "previous": previous, "action": "run"}).to_string());
    }
    lines
}

#[cfg(test)]
fn text(lines: &[&str]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

#[test]
fn mg_req_1054_chain_links_each_line_to_the_one_before() {
    assert_eq!(FIRST_PREVIOUS, format!("sha256:{}", "0".repeat(64)));
    let lines = log(3);
    // The SHA-256 of `abc`, from FIPS 180-2.
    assert_eq!(
        line_hash("abc"),
        "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let second: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();
    assert_eq!(second["sequence"], 2);
    assert_eq!(second["previous"], line_hash(&lines[0]).as_str());
    let all: Vec<&str> = lines.iter().map(String::as_str).collect();
    let check = verify_audit(&text(&all));
    assert_eq!(check.entries, 3);
    assert!(check.findings.is_empty(), "{check:?}");
    assert_eq!(verify_audit("").entries, 0);
}

#[test]
fn mg_req_1054_audit_verify_finds_every_break() {
    let lines = log(3);
    let edited = lines[1].replace("run", "rum");
    let check = verify_audit(&text(&[&lines[0], &edited, &lines[2]]));
    let broken: Vec<usize> = check.findings.iter().map(|finding| finding.line).collect();
    assert_eq!(broken, [3], "an edit breaks the link of the next line");

    let check = verify_audit(&text(&[&lines[0], &lines[2]]));
    assert_eq!(check.findings.len(), 1);
    assert_eq!(check.findings[0].line, 2);
    assert!(
        check.findings[0]
            .reason
            .to_string()
            .contains("`sequence` is 3"),
        "{check:?}"
    );

    let check = verify_audit(&text(&[&lines[1], &lines[0], &lines[2]]));
    let broken: Vec<usize> = check.findings.iter().map(|finding| finding.line).collect();
    assert_eq!(broken, [1, 2, 3]);

    let check = verify_audit(&text(&[&lines[0], "not json", &lines[2]]));
    let broken: Vec<usize> = check.findings.iter().map(|finding| finding.line).collect();
    assert_eq!(broken, [2, 3]);
    assert_eq!(check.entries, 3);
}

#[test]
fn mg_req_1054_a_line_that_is_no_entry_counts_as_its_number() {
    let bare = "not an entry";
    assert_eq!(link_after(bare, 6), (7, line_hash(bare)));
    let entry = &log(3)[2];
    assert_eq!(link_after(entry, 9), (4, line_hash(entry)));
}
