//! Tests of the keys of a table of a `files` source (MG-REQ-0451).

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{LayoutError, read_configuration};
use mergus_sim::SimFileSystem;

const ROOT: &str = "/project";

const FILES: &str = "kind = \"files\"\nlocation = \"data/exports\"\n";

/// The `(code, key)` of each problem of a project whose one source file holds `source`; a
/// failure to read it gives one `MG-0000` entry with its message, which no assertion expects.
fn found(source: &str) -> Vec<(String, String)> {
    let fs = SimFileSystem::new();
    let root = Path::new(ROOT);
    let read = fs
        .create_dir_all(&root.join("code/sources"))
        .and_then(|()| fs.write(&root.join("code/project.toml"), b"name = \"sales\"\n"))
        .and_then(|()| fs.write(&root.join("code/sources/exports.toml"), source.as_bytes()))
        .map_err(LayoutError::from)
        .and_then(|()| read_configuration(&fs, root));
    match read {
        Ok(_) => Vec::new(),
        Err(LayoutError::Invalid(problems)) => problems
            .iter()
            .map(|p| (p.code().to_owned(), p.key().unwrap_or_default().to_owned()))
            .collect(),
        Err(other) => vec![("MG-0000".to_owned(), other.to_string())],
    }
}

/// The problems of a `files` source with one table `orders` that holds `lines`.
fn table(lines: &str) -> Vec<(String, String)> {
    found(&format!("{FILES}[tables.orders]\n{lines}"))
}

fn invalid(key: &str) -> Vec<(String, String)> {
    vec![("MG-0305".to_owned(), format!("tables.orders.{key}"))]
}

fn unknown(key: &str) -> Vec<(String, String)> {
    vec![("MG-0304".to_owned(), format!("tables.orders.{key}"))]
}

#[test]
fn mg_req_0451_file_table_keys() {
    paths();
    common_keys();
    csv_keys();
    header_and_names();
    text_forms();
    excel_keys();
    no_incremental_keys();
    local_location_only();
}

/// MG-REQ-0451.1: `path` is required, one glob or a non-empty list of globs.
fn paths() {
    assert_eq!(table("path = \"orders/*.csv\"\nformat = \"csv\"\n"), []);
    let list = "path = [\"orders/*.csv\", \"archive/**/orders_*.csv.gz\"]\nformat = \"csv\"\n";
    assert_eq!(table(list), []);
    assert_eq!(table("format = \"csv\"\n"), invalid("path"));
    assert_eq!(table("path = []\nformat = \"csv\"\n"), invalid("path"));
    assert_eq!(table("path = [\"\"]\nformat = \"csv\"\n"), invalid("path"));
    assert_eq!(table("path = 3\nformat = \"csv\"\n"), invalid("path"));
}

/// MG-REQ-0451.2: `vanished`, `columns`, `rename` and `hive_partitioning`, with `format`
/// and `key`.
fn common_keys() {
    let full = "path = \"events/**/*.parquet\"\nformat = \"parquet\"\nkey = [\"id\", \"day\"]\n\
                vanished = \"delete\"\nhive_partitioning = true\n\
                columns = { placed_at = \"TIMESTAMP\", amount = \"DECIMAL(18,2)\" }\n\
                rename = { \"Fecha de alta\" = \"signup_date\" }\n";
    assert_eq!(table(full), []);
    let base = "path = \"o/*\"\nformat = \"json\"\n";
    for (line, key) in [
        ("vanished = \"drop\"\n", "vanished"),
        ("hive_partitioning = \"yes\"\n", "hive_partitioning"),
        ("columns = { placed = \"\" }\n", "columns.placed"),
        ("columns = { placed = 1 }\n", "columns.placed"),
        ("columns = \"DATE\"\n", "columns"),
    ] {
        assert_eq!(table(&format!("{base}{line}")), invalid(key), "{line}");
    }
    assert_eq!(table(&format!("{base}filter = \"x\"\n")), unknown("filter"));
    // MG-REQ-0455.5: `columns` and `rename` take raw names as the file gives them.
    let upper = format!(
        "{base}columns = {{ \"Placed At\" = \"DATE\" }}\nrename = {{ \"A b\" = \"A b\" }}\n"
    );
    assert_eq!(table(&upper), []);
    let empty = format!("{base}rename = {{ \"\" = \"a\" }}\n");
    assert_eq!(table(&empty), unknown("rename."));
}

/// MG-REQ-0451.3: the dialect keys of a CSV table, refused with another format.
fn csv_keys() {
    let csv = "path = \"legacy/*.txt\"\nformat = \"csv\"\ndelimiter = \"|\"\nquote = \"'\"\n\
               escape = \"\\\\\"\nheader = true\nnull = \"NA\"\nencoding = \"latin-1\"\n";
    assert_eq!(table(csv), []);
    for (line, key) in [
        ("delimiter = \"||\"\n", "delimiter"),
        ("delimiter = \"\"\n", "delimiter"),
        ("quote = 1\n", "quote"),
        ("escape = \"ab\"\n", "escape"),
        ("header = \"no\"\n", "header"),
        ("null = 0\n", "null"),
        ("encoding = \"utf-32\"\n", "encoding"),
    ] {
        let source = format!("path = \"o/*\"\nformat = \"csv\"\n{line}");
        assert_eq!(table(&source), invalid(key), "{line}");
    }
    assert_eq!(
        table("path = \"o/*\"\nformat = \"csv\"\ndelimiter = \"é\"\n"),
        []
    );
    for format in ["parquet", "json"] {
        for line in [
            "delimiter = \",\"\n",
            "quote = \"'\"\n",
            "escape = \"'\"\n",
            "header = true\n",
            "null = \"\"\n",
            "encoding = \"utf-8\"\n",
        ] {
            let source = format!("path = \"o/*\"\nformat = \"{format}\"\n{line}");
            let key = line.split(' ').next().unwrap_or_default();
            assert_eq!(table(&source), unknown(key), "{format} {line}");
        }
    }
}

/// MG-REQ-0451.3: `names` is required when `header = false` and refused otherwise.
fn header_and_names() {
    let base = "path = \"legacy/*.txt\"\nformat = \"csv\"\n";
    let named = format!("{base}header = false\nnames = [\"id\", \"amount\", \"day\"]\n");
    assert_eq!(table(&named), []);
    assert_eq!(table(&format!("{base}header = false\n")), invalid("names"));
    for header in ["", "header = true\n"] {
        let source = format!("{base}{header}names = [\"id\"]\n");
        assert_eq!(table(&source), unknown("names"), "{header}");
    }
    assert_eq!(
        table(&format!("{base}header = \"no\"\n")),
        invalid("header")
    );
    for names in ["[]", "[\"Id\"]", "\"id\""] {
        let source = format!("{base}header = false\nnames = {names}\n");
        let problems = table(&source);
        assert!(!problems.is_empty(), "{names}");
        assert!(
            problems
                .iter()
                .all(|(code, key)| code == "MG-0305" && key.starts_with("tables.orders.names")),
            "{names}: {problems:?}"
        );
    }
    let json = "path = \"o/*\"\nformat = \"json\"\nheader = false\nnames = [\"id\"]\n";
    let problems = table(json);
    assert_eq!(problems, [unknown("header"), unknown("names")].concat());
}

/// MG-REQ-0461.4: `dates` and `decimal`, with `csv` and `excel` only.
fn text_forms() {
    let forms = "dates = \"%d/%m/%Y\"\ndecimal = \",\"\n";
    for format in ["csv", "excel"] {
        let base = format!("path = \"o/*\"\nformat = \"{format}\"\n");
        assert_eq!(table(&format!("{base}{forms}")), [], "{format}");
        for (line, key) in [
            ("dates = \"%d/%m\"\n", "dates"),
            ("dates = \"%d/%m/%Y %Z\"\n", "dates"),
            ("dates = \"dd/mm/yyyy\"\n", "dates"),
            ("decimal = \";\"\n", "decimal"),
        ] {
            assert_eq!(table(&format!("{base}{line}")), invalid(key), "{line}");
        }
    }
    let json = format!("path = \"o/*\"\nformat = \"json\"\n{forms}");
    assert_eq!(
        table(&json),
        [unknown("dates"), unknown("decimal")].concat()
    );
}

/// MG-REQ-0461 to MG-REQ-0463: the keys of an Excel table, refused with another format.
fn excel_keys() {
    let base = "path = \"ventas/*.xlsx\"\nformat = \"excel\"\n";
    let keys = "sheet = [\"Enero\", \"Feb*\"]\nheader_rows = 2\nrequired = \"Id Venta\"\n\
                errors = \"null\"\nkey = \"Id Venta\"\n";
    assert_eq!(table(base), []);
    assert_eq!(table(&format!("{base}{keys}header_row = 4\n")), []);
    assert_eq!(table(&format!("{base}{keys}range = \"$B$4:H\"\n")), []);
    let both = format!("{base}range = \"B4:H\"\nheader_row = 4\n");
    assert_eq!(table(&both), unknown("header_row"));
    for (line, key) in [
        ("sheet = []\n", "sheet"),
        ("header_row = 0\n", "header_row"),
        ("header_rows = 4\n", "header_rows"),
        ("range = \"4:9\"\n", "range"),
        ("range = \"B4\"\n", "range"),
        ("required = []\n", "required"),
        ("errors = \"zero\"\n", "errors"),
    ] {
        assert_eq!(table(&format!("{base}{line}")), invalid(key), "{line}");
    }
    assert_eq!(
        table(&format!("{base}delimiter = \";\"\n")),
        unknown("delimiter")
    );
    let csv = "path = \"o/*\"\nformat = \"csv\"\nsheet = \"Hoja1\"\n";
    assert_eq!(table(csv), unknown("sheet"));
}

/// MG-REQ-0451.4: the incremental keys are refused, and `deletes` is `none` or
/// `{ column = "<name>" }`.
fn no_incremental_keys() {
    let base = "path = \"o/*\"\nformat = \"parquet\"\n";
    for key in ["incremental", "overlap", "delete_check", "delete_window"] {
        let value = if key == "delete_check" {
            "daily"
        } else {
            "1 hour"
        };
        let source = format!("{base}{key} = \"{value}\"\n");
        assert_eq!(table(&source), unknown(key), "{key}");
    }
    // MG-REQ-0455.5: the column is a raw name as the file gives it.
    for deletes in [
        "\"none\"",
        "{ column = \"deleted\" }",
        "{ column = \"Deleted\" }",
        "{ column = \"Is Deleted\" }",
    ] {
        let source = format!("{base}deletes = {deletes}\n");
        assert_eq!(table(&source), [], "{deletes}");
    }
    for deletes in ["\"compare\"", "\"column:deleted\"", "{ column = \"\" }"] {
        let source = format!("{base}deletes = {deletes}\n");
        assert_eq!(table(&source), invalid("deletes"), "{deletes}");
    }
}

/// MG-REQ-0451.5: a `files` source in `copy` mode, the default, reads a local directory,
/// not an object-store URL; `connect` and `live` keep their URL.
fn local_location_only() {
    assert_eq!(found(&format!("{FILES}mode = \"copy\"\n")), []);
    for location in [
        "s3://bucket/crm/",
        "gs://bucket/crm",
        "az://container/crm",
        "https://example.com/crm/",
    ] {
        let source = format!("kind = \"files\"\nlocation = \"{location}\"\n");
        let expected = [("MG-0305".to_owned(), "location".to_owned())];
        assert_eq!(found(&source), expected, "{location}");
    }
    for mode in ["connect", "live"] {
        let source =
            format!("kind = \"files\"\nlocation = \"s3://bucket/crm/\"\nmode = \"{mode}\"\n");
        assert_eq!(found(&source), [], "{mode}");
        let local = format!("{FILES}mode = \"{mode}\"\n");
        assert_eq!(found(&local), [], "{mode}");
    }
    let copy = "kind = \"files\"\nlocation = \"s3://bucket/crm/\"\nmode = \"copy\"\n";
    let expected = [("MG-0305".to_owned(), "location".to_owned())];
    assert_eq!(found(copy), expected);
    let wrong = format!("{FILES}mode = \"stream\"\n");
    assert_eq!(found(&wrong), [("MG-0305".to_owned(), "mode".to_owned())]);
    let empty = "kind = \"files\"\nlocation = \"\"\nmode = \"live\"\n";
    assert_eq!(
        found(empty),
        [("MG-0305".to_owned(), "location".to_owned())]
    );
    for location in ["data/exports", "../shared/exports", "/srv/exports"] {
        let source = format!("kind = \"files\"\nlocation = \"{location}\"\n");
        assert_eq!(found(&source), [], "{location}");
    }
}
