//! MG-REQ-0522: `mergus validate` shows the guarantee of each gold table.

use mergus_contracts::generated::mergus_manifest_v1::TableLevel;

use super::{broken, mergus, shop};
use crate::validate::GoldGuarantee;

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

#[test]
fn mg_req_0522_guarantee_line_and_warning() {
    let table = |level| GoldGuarantee::new("gold.web.visits", "models/gold/web/visits.sql", level);
    assert_eq!(
        table(TableLevel::A).line(),
        "guarantee gold.web.visits: Verified (level A)"
    );
    assert_eq!(table(TableLevel::A).warning(), None);
    let correct = "guarantee gold.web.visits: Correct (level C+): copy over an unversioned \
                   store: no rollback or per-version audit";
    assert_eq!(table(TableLevel::CPlus).line(), correct);
    let live = "guarantee gold.web.visits: Live (level F): live mode: no summaries";
    assert_eq!(table(TableLevel::F).line(), live);
    assert_eq!(
        table(TableLevel::AExt).line(),
        "guarantee gold.web.visits: Verified (level A-ext)"
    );

    let warning = table(TableLevel::F).warning().unwrap();
    assert_eq!(warning.code, "MG-0509");
    assert!(warning.warning);
    assert_eq!(warning.message, live);
    let location = warning.location.unwrap();
    assert_eq!(location.file, "models/gold/web/visits.sql");
    assert_eq!(location.line, Some(1));
    assert!(crate::catalog::entry("MG-0509").is_some());
}
