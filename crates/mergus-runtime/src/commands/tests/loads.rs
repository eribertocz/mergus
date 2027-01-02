//! Which errors of a load a command waits for (MG-REQ-0753.1).

use crate::commands::loads::whole;

#[test]
fn mg_req_0753_1_only_an_error_that_can_pass_is_tried_again() {
    let loading = whole(None);
    // A source that does not answer, and a table that its source does not have.
    assert!((loading.transient)("MG-0104"));
    assert!(!(loading.transient)("MG-0408"));
    assert!(!(loading.transient)("none"));
}
