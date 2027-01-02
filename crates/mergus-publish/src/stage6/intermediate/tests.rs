//! What a run leaves in the store of each intermediate.

use std::collections::BTreeMap;

use mergus_adapter_ducklake::StoredRow;
use mergus_ports::Timestamp;
use mergus_project::Kept;

use super::{Leaves, left};

/// The row `physical` of the model `m` with `fingerprint`, written by `environment` at `at`.
fn row(physical: &str, fingerprint: &str, environment: &str, at: i128) -> StoredRow {
    StoredRow {
        physical: physical.to_owned(),
        model: "intermediate.m".to_owned(),
        fingerprint: fingerprint.to_owned(),
        environment: environment.to_owned(),
        written_at: Timestamp::from_unix_nanos(at),
        shape: "shape".to_owned(),
    }
}

/// What a run of `environment` leaves of the result `m__1` with the fingerprint `now`, kept as
/// `kept` says, in a store with `held`.
fn leaves(held: &[StoredRow], kept: Kept, environment: &str) -> String {
    let rows = held.iter().map(|row| (row.physical.clone(), row.clone()));
    let held: BTreeMap<String, StoredRow> = rows.collect();
    let own = row("m__1", "now", environment, 9);
    match left(&held, Some(kept), &own, environment) {
        Leaves::Nothing => "nothing".to_owned(),
        Leaves::Row(row) => format!("row {}", row.fingerprint),
        Leaves::View => "view".to_owned(),
        Leaves::Rows => "rows".to_owned(),
    }
}

#[test]
fn mg_req_0531_1_a_run_leaves_what_the_store_has_not() {
    // A view is made again with its row, so that its name is given again too.
    for (kept, made, again) in [
        (Kept::Table, "rows", "row now"),
        (Kept::View, "view", "view"),
    ] {
        assert_eq!(leaves(&[], kept, "dev"), made);
        let same = [row("m__1", "now", "dev", 1)];
        assert_eq!(leaves(&same, kept, "dev"), "nothing");
        // A model that goes back to what it was: its row alone says that it is the last again.
        let back = [same[0].clone(), row("m__2", "other", "dev", 2)];
        assert_eq!(leaves(&back, kept, "dev"), again);
        // `prod` makes its own what another environment computed first.
        assert_eq!(leaves(&same, kept, "prod"), again);
        // Another result of the same definition, and one of another environment.
        assert_eq!(leaves(&[row("m__1", "old", "dev", 1)], kept, "dev"), made);
        let of_prod = [row("m__1", "old", "prod", 1)];
        assert_eq!(leaves(&of_prod, kept, "dev"), "nothing");
        assert_eq!(leaves(&of_prod, kept, "prod"), made);
        assert_eq!(leaves(&[row("m__1", "old", "dev", 1)], kept, "prod"), made);
        // The last of another environment is not its own.
        let others = [same[0].clone(), row("m__2", "other", "prod", 2)];
        assert_eq!(leaves(&others, kept, "dev"), "nothing");
    }
}

#[test]
fn mg_req_0640_2_what_only_mergus_computes_leaves_its_shape_alone() {
    let said = |at| row("m__1", "", "dev", at);
    assert_eq!(leaves(&[], Kept::Run, "dev"), "row ");
    assert_eq!(leaves(&[said(1)], Kept::Run, "dev"), "nothing");
    assert_eq!(leaves(&[said(1)], Kept::Run, "other"), "nothing");
    // `prod` makes it its own, so that what it had before is not its last any more.
    assert_eq!(leaves(&[said(1)], Kept::Run, "prod"), "row ");
    let own = row("m__1", "", "prod", 1);
    assert_eq!(leaves(&[own], Kept::Run, "prod"), "nothing");
    let other = StoredRow {
        shape: "another".to_owned(),
        ..said(1)
    };
    assert_eq!(leaves(&[other], Kept::Run, "dev"), "row ");
    let later = [said(1), row("m__2", "other", "dev", 2)];
    assert_eq!(leaves(&later, Kept::Run, "dev"), "row ");
    // It was stored before.
    assert_eq!(
        leaves(&[row("m__1", "now", "dev", 1)], Kept::Run, "dev"),
        "row "
    );
}
