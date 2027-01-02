//! Where the next load of a table starts, as `mergus why` prints it (MG-REQ-0740.2), read from
//! the store on the real DuckDB; the test returns at once when an extension is not cached and cannot
//! be downloaded, except in CI.

use std::collections::{BTreeMap, BTreeSet};

use mergus_load::last_watermarks;

use super::tokens::{first_load, load, with_check};

#[test]
fn mg_req_0514_2_the_last_watermark_is_that_of_the_last_load() {
    let Some((database, project, root)) = first_load() else {
        return;
    };
    let table = |name: &str| ("app".to_owned(), name.to_owned());
    // `lines` has no load, so it has no watermark.
    let tables = BTreeSet::from([table("orders"), table("lines")]);
    let read = || with_check(&database, &project, &root, |c| last_watermarks(c, &tables));
    let at = |watermark: &str| BTreeMap::from([(table("orders"), watermark.to_owned())]);
    assert_eq!(read().unwrap(), at("after l1"));
    load(&database, (&project, &root), "l2", &[(1, "CL")]).unwrap();
    assert_eq!(read().unwrap(), at("after l2"));
}
