//! What breaks who reads a table, and what does not (MG-REQ-0668).

use crate::pauta::Declaration;
use crate::pauta::shape::{Shape, breaking_detail};
use crate::pauta::yaml::read;

/// The shape of a table with `rest` in its declaration.
fn shape(rest: &str) -> Shape {
    let text = format!("pauta: 1\nname: gold.a\n{rest}\n");
    let document = read(text.as_bytes()).unwrap();
    Declaration::of("a.model.yaml", document).unwrap().shape()
}

/// What changes from a table with `was` to one with `now`.
fn breaks(was: &str, now: &str) -> Vec<String> {
    let found = shape(was).breaks(&shape(now));
    found.iter().map(|it| it.change.to_string()).collect()
}

#[test]
fn mg_req_0668_each_change_of_the_table_of_pauta() {
    let was = "columns: {id: {type: int32, required: true}, amount: \"decimal(10,2)\"}\nkey: [id]";
    let free = [
        was,
        "columns: {id: {type: int32, required: true}, amount: \"decimal(10,2)\", at: date}\nkey: [id]",
        "columns: {id: {type: int64, required: true}, amount: \"decimal(12,3)\"}\nkey: [id]",
        "columns: {id: {type: int32, required: true}, amount: {type: \"decimal(10,2)\", required: true}}\nkey: [id]",
        "columns: {id: {type: int32, required: true, personal_data: true}, amount: \"decimal(10,2)\"}\nkey: [id]",
        "columns: {amount: \"decimal(10,2)\", ID: {type: int32, required: true}}\nkey: [ID]",
    ];
    for now in free {
        assert!(breaks(was, now).is_empty(), "{now}");
    }
    let one = |now: &str, said: &str| assert_eq!(breaks(was, now), [said], "{now}");
    one(
        "columns: {id: {type: int32, required: true}}\nkey: [id]",
        "it loses the column `amount`",
    );
    one(
        "columns: {id: {type: int32, required: true}, total: \"decimal(10,2)\"}\nkey: [id]",
        "it loses the column `amount`",
    );
    one(
        "columns: {id: {type: int16, required: true}, amount: \"decimal(10,2)\"}\nkey: [id]",
        "`id` was `int32` and is `int16`",
    );
    one(
        "columns: {id: {type: int32, required: true}, amount: \"decimal(10,4)\"}\nkey: [id]",
        "`amount` was `decimal(10,2)` and is `decimal(10,4)`",
    );
    one(
        "columns: {id: int32, amount: \"decimal(10,2)\"}\nkey: [id]",
        "`id` is not `required` any more",
    );
    one(
        "columns: {id: {type: int32, required: true}, amount: \"decimal(10,2)\"}\nkey: [id, amount]",
        "its `key` was `[id]` and is `[id, amount]`",
    );
    one(
        "columns: {id: {type: int32, required: true}, amount: \"decimal(10,2)\"}",
        "its `key` was `[id]` and is none",
    );
    // A key of no column says that the table has one row, which is not to have no key.
    let none = "columns: {id: int32}";
    let single = "columns: {id: int32}\nkey: []";
    assert_eq!(breaks(none, single), ["its `key` was none and is `[]`"]);
}

#[test]
fn mg_req_0668_a_shape_is_read_back_from_its_text() {
    let all = [
        "columns: {id: {type: int32, required: true}, \"año\": \"decimal(10,2)\"}\nkey: [id]",
        "columns: {l: {type: {list: \"decimal(10,2)\"}}, s: {type: {struct: {a: int8, b: {list: string}}}}}\nkey: []",
        "columns: {m: {type: {map: {key: string, value: timestamptz}}}}",
    ];
    for text in all {
        let shape = shape(text);
        assert_eq!(Shape::parse(&shape.to_text()), Some(shape), "{text}");
    }
    for text in [
        "",
        "{}",
        "{\"columns\":[{}],\"key\":null}",
        "{\"columns\":[],\"key\":[1]}",
    ] {
        assert_eq!(Shape::parse(text), None, "{text}");
    }
}

#[test]
fn mg_req_0668_1_the_detail_names_each_change_and_who_reads_it() {
    let was = shape("columns: {id: int32, amount: int32}");
    let changes = was.breaks(&shape("columns: {id: int8}"));
    let told = |readers: &[String]| breaking_detail("gold.a", &changes, readers).to_string();
    let changes = "the change breaks who reads `gold.a`: `id` was `int32` and is `int8`; it loses \
                   the column `amount`";
    assert_eq!(told(&[]), changes);
    let readers = ["gold.b".to_owned(), "total".to_owned()];
    let all = format!("{changes}. What changes is read by `gold.b`, `total`");
    assert_eq!(told(&readers), all);
}
