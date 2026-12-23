//! The runs that reuse entries of `prod`.

use mergus_runtime::MixedRun;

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
