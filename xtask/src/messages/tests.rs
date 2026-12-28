//! The tests of the `messages` check, on a small repository that has every kind of file.

use std::fs;
use std::path::PathBuf;

use super::{check, generate, problems};
use crate::schema_documented::SCHEMAS;
use crate::support::scratch;

/// A repository with nothing to report, whose files a case changes.
struct Repository(PathBuf);

impl Repository {
    fn new(name: &str) -> Self {
        let repository = Self(scratch(&format!("messages-{name}")));
        for path in SCHEMAS {
            repository.write(
                path,
                "{\"properties\": {\"key\": {\"description\": \"A key.\"}}}",
            );
        }
        let code = "fn f() { text!(\"a-count\", count); show(\"a-plain\") }\n";
        repository.write("crates/mergus-a/src/lib.rs", code);
        repository.write("ui/src/page.ts", "const a = text('ui-page');\n");
        repository.write("crates/mergus-cli/errors/MG-0101.md", ERROR);
        let translated = ERROR.replace("What", "Lo que");
        repository.write("crates/mergus-cli/errors/es/MG-0101.md", &translated);
        for (language, plain) in [("en", "Plain"), ("es", "Simple")] {
            let text = "a-count = { $count } { a-inner }\na-inner = in\na-plain = PLAIN\n";
            let path = format!("locales/{language}/a.ftl");
            repository.write(&path, &text.replace("PLAIN", plain));
            repository.write(
                &format!("locales/{language}/ui/page.ftl"),
                "ui-page = Page\n",
            );
        }
        generate(&repository.0).unwrap();
        let schema = repository.read("locales/en/schema.ftl");
        repository.write(
            "locales/es/schema.ftl",
            &schema.replace("A key", "Una clave"),
        );
        assert_eq!(repository.problems(), Vec::<String>::new());
        repository
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    /// Adds `text` to the end of `path`.
    fn add(&self, path: &str, text: &str) {
        let before = self.read(path);
        self.write(path, &format!("{before}{text}"));
    }

    fn problems(&self) -> Vec<String> {
        problems(&self.0).unwrap()
    }
}

/// A file of the error catalog.
const ERROR: &str = "# MG-0101 - It failed\n\n- Exit code: 1\n\n## Cause\nWhat happened.\n";

#[test]
fn mg_req_1318_this_repository_passes() {
    // What it generates is what the repository has, so the check after it finds nothing.
    crate::check("messages-generate").unwrap();
    crate::check("messages").unwrap();
}

#[test]
fn mg_req_1318_5_the_check_fails_with_what_is_wrong() {
    let repository = Repository::new("fails");
    check(&repository.0).unwrap();
    repository.add("locales/en/a.ftl", "a-more = more\n");
    let failure = format!("{:?}", check(&repository.0).unwrap_err());
    assert!(failure.contains("a-more"), "{failure}");
}

#[test]
fn mg_req_1318_5_a_key_of_a_file_of_tests_is_none_of_the_code() {
    let repository = Repository::new("test-files");
    let code = "fn t() { text!(\"a-none\") }\n";
    for file in ["tests.rs", "run_tests.rs", "tests/run.rs"] {
        repository.write(&format!("crates/mergus-a/src/{file}"), code);
    }
    assert_eq!(repository.problems(), Vec::<String>::new());
    repository.write("crates/mergus-a/src/run.rs", code);
    assert_eq!(repository.problems().len(), 1);
}

#[test]
fn mg_req_1318_3_the_prose_and_the_lists_of_a_section_are_translated() {
    let repository = Repository::new("sections");
    let errors = "crates/mergus-cli/errors";
    let text = |prose: &str, item: &str| {
        let sections = format!("{prose}\n\n## Cause\n{prose}\n- {item}\n\n## Fix\n- {item}\n");
        format!("# MG-0101 - It failed\n\n- Exit code: 1\n\n{sections}")
    };
    repository.write(&format!("{errors}/MG-0101.md"), &text("Why.", "Try."));
    let translated = text("Porque.", "Prueba.");
    repository.write(&format!("{errors}/es/MG-0101.md"), &translated);
    assert_eq!(repository.problems(), Vec::<String>::new());
}

#[test]
fn mg_req_1318_5_a_key_of_the_code_that_english_lacks_fails() {
    let repository = Repository::new("asked");
    let code = "fn g() { Text::new(\n    \"a-none\") }\n// text!(\"a-comment\")\n\
                #[cfg(test)]\nmod outside;\nfn h() { message!(\"a-late\") }\n\
                #[cfg(test)]\nmod tests {\n    fn t() { text!(\"a-test\") }\n}\n";
    repository.add("crates/mergus-a/src/lib.rs", code);
    repository.add("ui/src/page.ts", "text('ui-none');\n");
    // A key of the crate is asked for anywhere in it.
    let table = "const KEYS: [&str; 2] = [\"a-plain\", \"a-table\"];\n";
    repository.write("crates/mergus-a/src/table.rs", table);
    repository.write("ui/src/page.test.ts", "text('ui-test');\n");
    repository.write("crates/mergus-a/tests/a/main.rs", "text!(\"a-test\")");
    assert_eq!(
        repository.problems(),
        [
            "crates/mergus-a/src/lib.rs: `a-late` is not in `en`",
            "crates/mergus-a/src/lib.rs: `a-none` is not in `en`",
            "crates/mergus-a/src/table.rs: `a-table` is not in `en`",
            "ui/src/page.ts: `ui-none` is not in `en`",
        ]
    );
}

#[test]
fn mg_req_1318_5_a_key_that_no_code_uses_fails() {
    let repository = Repository::new("unused");
    for language in ["en", "es"] {
        // A message that only an unused one shows is unused, and a term is not a key.
        let text = "a-other = { a-deep }\na-deep = Deep\n-run = run\n";
        repository.add(&format!("locales/{language}/a.ftl"), text);
    }
    // The interface may compute a part of a key.
    for language in ["en", "es"] {
        let text = "sure-one-more = 1\nsure--more = 2\nsure-one = 3\n";
        repository.add(&format!("locales/{language}/ui/page.ftl"), text);
    }
    repository.write("ui/scripts/a.ts", "text(`sure-${name}-more`)\n");
    assert_eq!(
        repository.problems(),
        [
            "locales/en/a.ftl: `a-deep` is unused",
            "locales/en/a.ftl: `a-other` is unused",
            "locales/en/ui/page.ftl: `sure--more` is unused",
            "locales/en/ui/page.ftl: `sure-one` is unused",
        ]
    );
}

#[test]
fn mg_req_1318_5_a_key_of_one_language_and_other_variables_fail() {
    let repository = Repository::new("languages");
    let english = "a-count = { $count ->\n    [one] { $row }\n   *[other] { NUMBER($rows) }\n  }\n";
    repository.write("locales/en/a.ftl", &format!("{english}a-plain = Plain\n"));
    let spanish = "a-count = Nada\na-other = Otra\n-run = ejecuta\n";
    repository.write("locales/es/a.ftl", spanish);
    assert_eq!(
        repository.problems(),
        [
            "locales/en/a.ftl: `a-plain` is not in `es`",
            "locales/es/a.ftl: `-run` is not in `en`",
            "locales/es/a.ftl: `a-count` has the variables none, and `$count`, `$row`, `$rows` \
             in `en`",
            "locales/es/a.ftl: `a-other` is not in `en`",
        ]
    );
}

#[test]
fn mg_req_1318_5_a_file_that_does_not_parse_fails() {
    let repository = Repository::new("parse");
    repository.add("locales/es/a.ftl", "a-plain = Otra vez\nnot a message\n");
    let problems = repository.problems();
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert_eq!(problems[0], "locales/es/a.ftl: `a-plain` is written twice");
    assert!(
        problems[1].starts_with("locales/es/a.ftl: does not parse at line 5: "),
        "{problems:?}"
    );
}

#[test]
fn mg_req_1318_3_a_spanish_error_file_that_is_missing_or_differs_fails() {
    let repository = Repository::new("catalog");
    let errors = "crates/mergus-cli/errors";
    repository.write(&format!("{errors}/MG-0102.md"), ERROR);
    repository.write(&format!("{errors}/es/MG-0103.md"), ERROR);
    let translated = ERROR.replace("Exit code", "Salida");
    repository.write(&format!("{errors}/es/MG-0101.md"), &translated);
    assert_eq!(
        repository.problems(),
        [
            format!(
                "{errors}/es/MG-0101.md: its headings and list lines are not those of the \
                 English file"
            ),
            format!("{errors}/es/MG-0102.md: is missing"),
            format!("{errors}/es/MG-0103.md: is the file of no code"),
        ]
    );
}

#[test]
fn mg_req_1318_1_the_messages_of_the_schemas_are_generated() {
    let repository = Repository::new("schema");
    let schema = "{\"properties\": {\"a/b.c\": {\"description\": \"With { and }.\"}}, \
                  \"patternProperties\": {\"^x$\": {\"description\": \"One.\"}}}";
    repository.write(SCHEMAS[0], schema);
    let out = "locales/en/schema.ftl: is not what the schemas say; run `cargo xtask \
               messages-generate`";
    assert_eq!(repository.problems(), [out]);
    generate(&repository.0).unwrap();
    let text = repository.read("locales/en/schema.ftl");
    let escaped = "schema-project-schema--properties-a-b-c = With { \"{\" } and { \"}\" }.\n";
    assert!(text.contains(escaped), "{text}");
    let pattern = "schema-project-schema--patternProperties-x = One.\n";
    assert!(text.contains(pattern), "{text}");
    // Two properties whose keys are the same cannot be told apart.
    let schema = "{\"properties\": {\"a.b\": {\"description\": \"1.\"}, \
                  \"a-b\": {\"description\": \"2.\"}}}";
    repository.write(SCHEMAS[0], schema);
    let failure = format!("{:?}", generate(&repository.0).unwrap_err());
    assert!(failure.contains("two properties have the key"), "{failure}");
}
