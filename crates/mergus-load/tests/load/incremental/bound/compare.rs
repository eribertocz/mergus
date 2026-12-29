//! MG-REQ-0465.1: the bound of a load whose first rows are the deletes of a `compare`.

#![cfg(test)]

use super::{MARKS, Shop, change, texts};

/// The rows of a load whose chunks changed none are the deletes of its `compare`: the bound is in
/// their commit, with the mark of the load, which has it as its watermark (MG-REQ-0465.1).
#[test]
fn mg_req_0465_1_the_bound_comes_with_the_deletes_of_a_compare() {
    for marks in &MARKS {
        let mut shop = Shop::comparing(marks);
        shop.execute(&change("6", 0, marks.values[1]));
        assert_eq!(shop.load().watermark, marks.text(1));
        shop.execute("DELETE FROM erp.sales WHERE sale_id = 6");
        let commits = shop.world.store.commits();
        let deleted = shop.load();
        assert_eq!(shop.world.store.commits(), commits + 1);
        assert_eq!(deleted.watermark, marks.text(0));
        let bounds = shop.world.store.latest("mergus.load_bounds");
        assert_eq!(texts(&bounds, "bound"), [marks.text(0)]);
        assert_eq!(texts(&bounds, "load_id"), [Some(deleted.load_id)]);
        shop.execute(&change("1", 7, marks.values[2]));
        assert_eq!(shop.load().watermark, marks.text(2));
        assert_eq!(shop.amounts(), [7, 0, 0, 0, 0]);
    }
}

/// A `compare` that finds no delete writes no bound, also in a load that commits to raw
/// because the source has a new column (MG-REQ-0465.1).
#[test]
fn mg_req_0465_1_a_compare_without_deletes_writes_no_bound() {
    let mut shop = Shop::comparing(&MARKS[2]);
    let first = shop.load().load_id;
    let commits = shop.world.store.commits();
    shop.execute("ALTER TABLE erp.sales ADD COLUMN note VARCHAR");
    shop.load();
    assert!(shop.world.store.commits() > commits, "nothing committed");
    let bounds = shop.world.store.latest("mergus.load_bounds");
    assert_eq!(texts(&bounds, "load_id"), [Some(first)]);
}
