//! The runs that reuse entries of `prod`.

use mergus_contracts::Text;
use mergus_cycle::{MixedRun, ReuseError};
use mergus_publish::ProdUnreadable;

#[test]
fn mg_req_1203_5_the_warning_names_the_reused_and_the_computed_models() {
    let run = MixedRun {
        reused: vec!["orders".to_owned(), "revenue".to_owned()],
        computed: vec!["big_orders".to_owned()],
    };
    assert_eq!(
        run.message(),
        "the run reuses the `prod` entries of `orders`, `revenue` and computes `big_orders`; \
         until phase 0.13 such a run publishes nothing: its results stay as candidates in work"
    );
}

#[test]
fn mg_req_1203_3_each_error_of_the_reuse_has_its_code() {
    let unreadable = ReuseError::from(ProdUnreadable {
        location: "/gold".to_owned(),
        reason: Text::verbatim("it is gone"),
    });
    let shared = ReuseError::SharedTable {
        model: "orders".to_owned(),
        physical: "orders__1".to_owned(),
    };
    assert_eq!(
        [unreadable, shared].map(|error| error.code()),
        ["MG-1203", "MG-1202"]
    );
}
