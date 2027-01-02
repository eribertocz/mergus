//! The names that change in the files of a project, and only them.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_sim::{SimFileSystem, WrittenModel};

use super::{Rename, RenameError, Renamed, toml_text, yaml_text};
use mergus_project::{read_configuration, read_layout};

const ROOT: &str = "/project";

/// The files of a project with one connection, `models`, and `more`.
fn project(models: &[WrittenModel], more: &[(&str, &str)]) -> SimFileSystem {
    let files = SimFileSystem::new();
    let mut texts = vec![
        ("code/project.toml".to_owned(), "name = \"shop\"\n".to_owned()),
        (
            "code/sources/erp.toml".to_owned(),
            "kind = \"files\"\nlocation = \"erp\"\n\n[tables.orders] # all of them\npath = \"o.csv\"\nformat = \"csv\"\n"
                .to_owned(),
        ),
    ];
    texts.extend(models.iter().flat_map(WrittenModel::files));
    let more = more.iter();
    texts.extend(more.map(|(path, text)| ((*path).to_owned(), (*text).to_owned())));
    for (path, text) in texts {
        let path = Path::new(ROOT).join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    }
    files
}

fn plan(files: &SimFileSystem, from: &str, to: &str) -> Result<Rename, RenameError> {
    let root = Path::new(ROOT);
    let layout = read_layout(files, root).unwrap();
    let configuration = read_configuration(files, root).unwrap();
    let project = Renamed {
        files,
        root,
        layout: &layout,
        configuration: &configuration,
    };
    project.plan(from, to)
}

/// The paths and the texts that `rename` gives, by the path before.
fn texts(rename: &Rename) -> Vec<(&str, &str, &str)> {
    let files = rename.files.iter();
    files
        .map(|file| (file.path.as_str(), file.to.as_str(), file.text.as_str()))
        .collect()
}

// size: one project: each file before and after
#[test]
fn mg_req_0387_4_a_model_takes_another_name_in_every_file_that_says_it() {
    let sales = WrittenModel::sql(
        "gold.Ventas",
        &["o: raw.orders"],
        &["id: int64"],
        "SELECT id FROM o",
    )
    .at("code/models/shop");
    let reader = WrittenModel::sql(
        "gold.totals",
        &["s: gold.Ventas", "o: raw.orders"],
        &["id: int64"],
        "SELECT id FROM s",
    )
    .with("checks: [{type: reference, columns: [id], to: {table: \"gold.Ventas\", columns: [id]}}]")
    .with("# gold.Ventas is where it comes from");
    let options =
        "# The hours\n[ventas]\nevery = \"1h\"\n\n[ventas.warnings]\nfreshness = \"2h\"\n";
    let files = project(
        &[
            sales,
            reader,
            WrittenModel::external("raw.orders", &["id: int64"]),
        ],
        &[("code/models/shop/mergus.toml", options)],
    );
    let found = plan(&files, "gold.ventas", "gold.sold.Año").unwrap();
    assert_eq!(found.readers, ["gold.totals"]);
    let texts = texts(&found);
    let paths: Vec<(&str, &str)> = texts.iter().map(|(from, to, _)| (*from, *to)).collect();
    assert_eq!(
        paths,
        [
            (
                "code/models/shop/Ventas.model.yaml",
                "code/models/shop/Año.model.yaml"
            ),
            ("code/models/shop/Ventas.sql", "code/models/shop/Año.sql"),
            (
                "code/models/shop/mergus.toml",
                "code/models/shop/mergus.toml"
            ),
            (
                "code/models/totals.model.yaml",
                "code/models/totals.model.yaml"
            ),
        ]
    );
    assert_eq!(
        texts[0].2,
        "pauta: 1\nname: gold.sold.Año\ninputs:\n  o: raw.orders\ncode: {duckdb: Año.sql}\n\
         columns:\n  id: int64\n"
    );
    assert_eq!(texts[1].2, "SELECT id FROM o", "the code stays");
    assert_eq!(
        texts[2].2,
        "# The hours\n[\"Año\"]\nevery = \"1h\"\n\n[\"Año\".warnings]\nfreshness = \"2h\"\n"
    );
    assert!(texts[3].2.contains("s: gold.sold.Año\n  o: raw.orders\n"));
    assert!(
        texts[3]
            .2
            .contains("to: {table: \"gold.sold.Año\", columns: [id]}")
    );
    assert!(
        texts[3]
            .2
            .ends_with("# gold.Ventas is where it comes from\n")
    );
    let line = found.lines.iter().find(|line| line.path.contains("totals"));
    let line = line.unwrap();
    assert_eq!(
        (line.line, line.before.as_str(), line.after.as_str()),
        (4, "  s: gold.Ventas", "  s: gold.sold.Año")
    );
}

#[test]
fn mg_req_0390_2_a_loaded_table_takes_its_name_in_its_connection_and_its_readers() {
    let models = [
        WrittenModel::external("raw.orders", &["id: int64"]),
        WrittenModel::external("raw.orders__changes", &["id: int64"]),
        WrittenModel::sql(
            "gold.sales",
            &["raw.orders", "c: {from: raw.orders__changes}"],
            &["id: int64"],
            "SELECT id FROM orders",
        ),
    ];
    let files = project(&models, &[]);
    let found = plan(&files, "raw.orders", "raw.sold").unwrap();
    assert_eq!(found.readers, ["gold.sales"]);
    let texts = texts(&found);
    let paths: Vec<&str> = texts.iter().map(|(_, to, _)| *to).collect();
    assert_eq!(
        paths,
        [
            "code/models/sales.model.yaml",
            "code/sources/erp.toml",
            "code/sources/sold.model.yaml",
            "code/sources/sold__changes.model.yaml",
        ]
    );
    let inputs = "inputs:\n  orders: raw.sold\n  c: {from: raw.sold__changes}\n";
    assert!(texts[0].2.contains(inputs));
    assert!(texts[1].2.ends_with(
        "[tables.orders] # all of them\nname = \"sold\"\npath = \"o.csv\"\nformat = \"csv\"\n"
    ));
    let added = found
        .lines
        .iter()
        .filter(|line| line.path.ends_with("toml"));
    assert_eq!(added.count(), 1, "one line is added and no other changes");
    // The name that the option gives changes in its place.
    let again = toml_text::named(texts[1].2, &["tables", "orders"], "sales").unwrap();
    assert!(again.contains("# all of them\nname = \"sales\"\npath"));
}

#[test]
fn mg_req_0387_4_a_name_that_is_taken_or_unknown_changes_nothing() {
    let model = |name| WrittenModel::sql(name, &[], &["id: int32"], "SELECT 1 AS id");
    let files = project(
        &[
            model("gold.a"),
            model("gold.b").at("code/models/b"),
            WrittenModel::external("raw.orders", &["id: int64"]),
        ],
        &[
            (
                "code/models/d.model.yaml",
                "pauta: 1\nname: gold.d\ncode: {duckdb: c.sql}\ncolumns: {id: int32}\n",
            ),
            ("code/models/c.sql", "SELECT 1 AS id"),
        ],
    );
    let taken = |from: &str, to: &str| match plan(&files, from, to) {
        Err(RenameError::Taken { path, .. }) => path,
        other => panic!("{other:?}"),
    };
    assert_eq!(taken("gold.a", "gold.B"), "code/models/b/b.model.yaml");
    assert_eq!(taken("gold.a", "gold.c"), "code/models/c.sql");
    // A model is not of raw, and no table takes the name of the changes of another.
    for (from, to) in [
        ("gold.a", "raw.orders__changes"),
        ("raw.orders", "raw.lines__changes"),
        ("raw.orders", "gold.orders"),
        ("raw.orders", "raw.the orders"),
        ("gold.a", "gold.the a"),
        ("gold.a", "a"),
    ] {
        let refused = plan(&files, from, to).unwrap_err();
        assert!(
            matches!(refused, RenameError::NotAName { .. }),
            "{refused:?}"
        );
    }
    let unknown = plan(&files, "gold.x", "gold.y").unwrap_err();
    let expected = RenameError::Unknown {
        name: "gold.x".to_owned(),
        closest: Some("gold.a".to_owned()),
    };
    assert_eq!(unknown, expected);
}

#[test]
fn mg_req_0387_4_a_name_written_in_another_form_is_told_by_its_line() {
    assert_eq!(
        toml_text::key_renamed("a = 1\n[x]\nb = 2\n", &["x"], "y"),
        Ok("a = 1\n[y]\nb = 2\n".to_owned())
    );
    assert_eq!(
        toml_text::key_renamed("x.b = 2\n", &["x"], "y"),
        Ok("y.b = 2\n".to_owned())
    );
    let inline = "a = 1\nt = {x = {b = 2}}\n";
    assert_eq!(toml_text::key_renamed(inline, &["t", "x"], "y"), Err(2));
    let escaped = WrittenModel::sql("gold.a", &[], &["id: int32"], "SELECT 1 AS id");
    let mut escaped = escaped.files();
    escaped[0].1 = escaped[0].1.replace("gold.a", "\"gold.\\x61\"");
    let more: Vec<(&str, &str)> = escaped
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let files = project(
        &[WrittenModel::external("raw.orders", &["id: int64"])],
        &more,
    );
    assert_eq!(
        plan(&files, "gold.a", "gold.b"),
        Err(RenameError::ByHand {
            path: "code/models/a.model.yaml".to_owned(),
            line: 2,
        })
    );
}

#[test]
fn mg_req_0387_4_only_the_key_of_the_path_changes() {
    for (text, path, new, changed) in [
        (
            "[a.x]\n[b.x]\n[a]\n",
            &["a", "x"][..],
            "y",
            Some("[a.y]\n[b.x]\n[a]\n"),
        ),
        ("[\"a b\".x]\n", &["a b", "x"], "y", Some("[\"a b\".y]\n")),
        ("[x]\n", &["x"], "", Some("[\"\"]\n")),
        ("[a_b.x-y]\n", &["a_b", "x-y"], "z", Some("[a_b.z]\n")),
        // The other key is there.
        ("[x]\n[y]\n", &["x"], "y", None),
        ("x = {}\ny = 1\n", &["x"], "y", None),
    ] {
        let renamed = toml_text::key_renamed(text, path, new);
        assert_eq!(renamed.ok().as_deref(), changed, "{text}");
    }
    assert_eq!(
        toml_text::named("[t]", &["t"], "n"),
        Ok("[t]\nname = \"n\"\n".to_owned())
    );
    assert_eq!(toml_text::named("a = 1\nt = {}\n", &["t"], "n"), Err(2));
}

#[test]
fn mg_req_0387_4_only_the_whole_name_changes_in_its_line() {
    let place = [(1, "gold.a".to_owned())];
    for (text, new, changed) in [
        (
            "name: gold.a # not xgold.a nor gold.ab\n",
            "gold.b",
            "name: gold.b # not xgold.a nor gold.ab\n",
        ),
        ("name: 'gold.a'\n", "gold.b", "name: 'gold.b'\n"),
        ("name: gold.a\n", "a: b", "name: \"a: b\"\n"),
    ] {
        let renamed = yaml_text::replaced(text, &place, new);
        assert_eq!(renamed.as_deref(), Ok(changed), "{text}");
    }
    assert_eq!(yaml_text::replaced("name: [\n", &place, "gold.b"), Err(2));
    // A longer text of the same line would change too.
    let tagged = "{pauta: 1, name: gold.a, tags: [\"see gold.a\"]}\n";
    assert_eq!(yaml_text::replaced(tagged, &place, "gold.b"), Err(1));
}

#[test]
fn mg_req_0387_4_code_in_a_folder_and_the_identifier_follow_the_name() {
    let files = project(
        &[WrittenModel::external("raw.orders", &["id: int64"])],
        &[
            (
                "code/models/a.model.yaml",
                "pauta: 1\nname: gold.a\ncode: {duckdb: sql/a.sql}\ncolumns: {id: int32}\n",
            ),
            ("code/models/sql/a.sql", "SELECT 1 AS id"),
            (
                "code/ids.toml",
                "[model]\n\"gold.a\" = \"mdl_76ws4jngudanb3dn\"\n",
            ),
        ],
    );
    let found = plan(&files, "gold.a", "gold.b").unwrap();
    let texts = texts(&found);
    let paths: Vec<&str> = texts.iter().map(|(_, to, _)| *to).collect();
    assert_eq!(
        paths,
        [
            "code/ids.toml",
            "code/models/b.model.yaml",
            "code/models/sql/b.sql"
        ]
    );
    assert!(texts[1].2.contains("code: {duckdb: sql/b.sql}"));
    assert!(texts[0].2.starts_with("[model]\n\"gold.b\" = "));
}

/// Two models of a folder with one table share the section of its options: a person divides it.
#[test]
fn mg_req_0387_4_a_shared_section_changes_by_hand() {
    let other = |folder: &str| {
        let declared =
            "pauta: 1\nname: silver.A\ncode: {duckdb: other.sql}\ncolumns: {id: int32}\n";
        [
            (format!("{folder}/A.model.yaml"), declared.to_owned()),
            (format!("{folder}/other.sql"), "SELECT 1 AS id".to_owned()),
            (
                "code/models/mergus.toml".to_owned(),
                "[a]\nevery = \"1h\"\n".to_owned(),
            ),
        ]
    };
    let planned = |folder: &str| {
        let more = other(folder);
        let more: Vec<(&str, &str)> = more.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
        let own = WrittenModel::sql("gold.a", &[], &["id: int32"], "SELECT 1 AS id");
        plan(&project(&[own], &more), "gold.a", "gold.b")
    };
    let path = "code/models/mergus.toml".to_owned();
    assert_eq!(
        planned("code/models"),
        Err(RenameError::ByHand { path, line: 1 })
    );
    let apart = planned("code/models/apart").unwrap();
    let changed = texts(&apart)
        .into_iter()
        .find(|(path, ..)| path.ends_with("toml"));
    assert!(changed.unwrap().2.starts_with("[b]\n"));
}

/// The line that a connection gains at the end of its file is told by its number.
#[test]
fn mg_req_0390_2_a_line_added_at_the_end_is_told() {
    let source = "kind = \"database\"\nconnection = { secret = \"db\" }\n[tables.items]\n";
    let items = WrittenModel::external("raw.items", &["id: int64"]);
    let files = project(&[items], &[("code/sources/db.toml", source)]);
    let found = plan(&files, "raw.items", "raw.things").unwrap();
    let line = found.lines.iter().find(|it| it.path.ends_with("toml"));
    let line = line.unwrap();
    assert_eq!((line.line, line.before.as_str()), (4, ""));
    assert_eq!(line.after, "name = \"things\"");
}
