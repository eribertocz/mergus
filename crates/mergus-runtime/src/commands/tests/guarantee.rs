//! MG-REQ-0522: the line and the warning of the guarantee of a gold table.

use mergus_contracts::generated::mergus_manifest_v1::TableLevel;

use crate::commands::validate::GoldGuarantee;

#[test]
fn mg_req_0522_guarantee_line_and_warning() {
    let table =
        |level| GoldGuarantee::new("gold.web.visits", "code/models/gold/web/visits.sql", level);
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
    assert_eq!(location.file, "code/models/gold/web/visits.sql");
    assert_eq!(location.line, Some(1));
    assert!(crate::commands::catalog::entry("MG-0509").is_some());
}
