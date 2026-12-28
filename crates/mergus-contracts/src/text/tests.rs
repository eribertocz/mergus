//! What a text says in each language, and how a text is compared.

use super::{Language, Recorded, Text, Value};

#[test]
fn mg_req_1318_2_a_message_holds_its_variables_in_each_language() {
    let text = text!("command-hint-use", closest = "run");
    assert_eq!(text.to_string(), "Use `run`.");
    assert_eq!(text.render(Language::Spanish), "Usa `run`.");
    let given: Text = ("command-hint-use", vec![("closest", Value::from("run"))]).into();
    assert_eq!(given, text);
}

#[test]
fn mg_req_1318_2_a_message_inside_another_is_in_its_language() {
    let inner = text!("command-hint-use", closest = "run");
    let outer = text!("schedule-start", detail = &inner);
    assert!(outer.render(Language::Spanish).ends_with(": Usa `run`."));
    let lines = Value::from(vec![inner.clone(), Text::verbatim("as it is")]);
    let outer = text!("schedule-start", detail = lines);
    assert!(outer.to_string().ends_with(": Use `run`.\nas it is"));
}

#[test]
fn mg_req_1318_1_the_longest_part_that_a_key_names_has_its_message() {
    let said = |text: Text| text.to_string();
    assert_eq!(said(text!("adapter-versioning")), "data versioning");
    let port = text!("adapter-ducklake-port", error = "no file");
    assert_eq!(said(port), "DuckLake storage failed: no file");
    // A key has a part and a name with `-` between them.
    assert_eq!(said(Text::new("adapterversioning")), "adapterversioning");
}

#[test]
fn mg_req_1320_2_a_recorded_message_is_read_with_each_of_its_variables() {
    let messages: [Recorded; 2] = [
        ("schedule-started", &["reasons"]),
        ("schedule-started-selection", &["selection", "reasons"]),
    ];
    let said = text!(
        "schedule-started-selection",
        selection = "orders",
        reasons = "a file changed"
    );
    let read = Text::recorded(&said.to_string(), &messages);
    assert_eq!(read, said);
    let spanish = said.render(Language::Spanish);
    assert_ne!(spanish, said.to_string());
    assert_eq!(read.render(Language::Spanish), spanish);
}

#[test]
fn mg_req_1320_2_a_text_is_compared_and_shown_by_its_english() {
    let run = text!("command-hint-use", closest = "run");
    let ls = text!("command-hint-use", closest = "ls");
    assert_eq!(format!("{run:?}"), "\"Use `run`.\"");
    let (english, spanish) = ("Use `run`.".to_owned(), run.render(Language::Spanish));
    assert!(run == english && run != spanish);
    assert!(run == run.clone() && run != ls);
    assert_eq!(ls.partial_cmp(&run), Some(std::cmp::Ordering::Less));
}

#[test]
fn mg_req_1319_1_a_language_has_one_code_and_many_names_in_a_system() {
    assert_eq!(Language::of_code("en"), Some(Language::English));
    assert_eq!(Language::of_code("es"), Some(Language::Spanish));
    assert_eq!(Language::of_code("fr"), None);
    for spanish in ["es", "es_PE.UTF-8", "es-ES", "es.UTF-8", "es@euro"] {
        assert_eq!(Language::of_system(spanish), Language::Spanish, "{spanish}");
    }
    for english in ["", "C.UTF-8", "est_EE", "en_US"] {
        assert_eq!(Language::of_system(english), Language::English, "{english}");
    }
}

#[test]
fn mg_req_1319_4_a_key_that_no_language_holds_is_shown() {
    assert_eq!(Text::new("none").render(Language::Spanish), "none");
    let said = Text::verbatim("said").with("name", 1_usize);
    assert_eq!(said, Text::verbatim("said"));
}

#[test]
fn mg_req_1318_2_a_value_keeps_what_it_was_given() {
    let written = Value::Verbatim("till".to_owned());
    assert_eq!(Value::from("till"), written);
    assert_eq!(Value::from("till".to_owned()), written);
    assert_eq!(Value::from(&"till".to_owned()), written);
    assert_eq!(Value::from(3_usize), Value::Number(3));
    assert_eq!(Value::from(usize::MAX), Value::Number(i64::MAX));
    assert_eq!(Value::from(-2_i64), Value::Number(-2));
    let nested = text!("command-secret-argument");
    assert_eq!(Value::from(nested.clone()), Value::Message(nested));
    let reason = text!("command-invalid-reason", limit = 500_usize);
    assert!(reason.to_string().contains(" 500 "), "{reason}");
}
