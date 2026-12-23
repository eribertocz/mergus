//! MG-REQ-0522: `mergus validate` shows the guarantee of each gold table.

use super::{broken, mergus, shop};

#[test]
fn mg_req_0522_validate_shows_guarantee_per_table() {
    // Human output: one line per gold table, in model order, after the diagnostics.
    let outcome = mergus(&shop(), &["validate"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(
        outcome.stderr,
        "guarantee gold.sales.dim_customer: Verified (level A)\n\
         guarantee gold.sales.fact_sales: Verified (level A)\n"
    );
    let quiet = mergus(&shop(), &["validate", "--quiet"]);
    assert_eq!(quiet.stderr, "", "{quiet:?}");

    // `--json`: a Verified table emits no event.
    let json = mergus(&shop(), &["validate", "--json"]);
    assert_eq!(json.exit, 0, "{json:?}");
    assert!(json.of("diagnostic").is_empty(), "{json:?}");
    assert_eq!(json.stderr, "");

    // Stage 1 found an error: no level is computed.
    let failed = mergus(&broken(), &["validate"]);
    assert!(!failed.stderr.contains("guarantee "), "{failed:?}");
}
