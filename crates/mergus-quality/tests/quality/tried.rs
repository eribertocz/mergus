//! MG-REQ-0660: what an example that is not met says.

use mergus_project::{Difference, Rule};
use mergus_quality::Tried;

/// The example `small`, which gave `missing` too few rows and `extra` too many.
fn tried(missing: usize, extra: usize) -> Tried {
    let rows = |kind: &str, count| (1..=count).map(|at| format!("{kind} {at}")).collect();
    Tried {
        example: "small".to_owned(),
        line: 7,
        difference: Difference {
            missing: rows("less", missing),
            extra: rows("more", extra),
        },
    }
}

#[test]
fn mg_req_0660_the_first_rows_that_differ_are_named() {
    assert!(tried(0, 0).is_met());
    let said = |missing, extra| {
        let tried = tried(missing, extra);
        assert!(!tried.is_met());
        let fault = tried.fault("code/models/a.model.yaml");
        assert_eq!((fault.rule, fault.line), (Rule::T210, Some(7)));
        assert_eq!(fault.path, "code/models/a.model.yaml");
        fault.detail.to_string()
    };
    let missing = "the example `small` is not met. Rows expected that did not come:";
    assert_eq!(said(2, 0), format!("{missing}\n  less 1\n  less 2"));
    let extra = "the example `small` is not met. Rows that came and were not expected:";
    assert_eq!(said(0, 1), format!("{extra}\n  more 1"));
    let both = said(1, 1);
    assert!(both.contains("less 1") && both.contains("more 1"), "{both}");
    // Ten of each kind, and how many more.
    assert!(!said(10, 0).contains("more"));
    let many = said(12, 0);
    assert!(
        many.contains("less 10") && !many.contains("less 11"),
        "{many}"
    );
    assert!(many.ends_with("and 2 more"), "{many}");
}
