//! MG-REQ-1054.2, MG-REQ-1054.4: the hash chain of the audit log.

use mergus_security::{
    FIRST_PREVIOUS, is_whole_line, last_link, line_hash, next_link, verify_audit,
};
use serde_json::json;

#[cfg(test)]
/// A log of `count` chained lines.
fn log(count: u64) -> Vec<String> {
    let mut lines = Vec::new();
    for _ in 0..count {
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        let (sequence, previous) = next_link(&text);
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
    assert_eq!(next_link(""), (1, FIRST_PREVIOUS.to_owned()));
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
fn mg_req_1355_the_end_of_a_log_gives_its_next_link() {
    let lines = log(5);
    let all: Vec<&str> = lines.iter().map(String::as_str).collect();
    let link = next_link(&text(&all));
    assert_eq!(link.0, 6);
    for from in 0..5 {
        assert_eq!(last_link(&text(&all[from..])), Some(link.clone()));
    }
    // A line without a sequence counts, and needs one before it that has one.
    let bare = "not an entry";
    let link = Some((6, line_hash(bare)));
    assert_eq!(last_link(&text(&[all[2], all[3], bare])), link);
    assert_eq!(last_link(&text(&[bare])), None);
    assert_eq!(last_link(""), None);
}

#[test]
fn mg_req_1355_a_cut_line_is_not_whole() {
    let line = &log(1)[0];
    assert!(is_whole_line(line));
    for end in 0..line.len() {
        assert!(!is_whole_line(&line[..end]), "{end}");
    }
}
