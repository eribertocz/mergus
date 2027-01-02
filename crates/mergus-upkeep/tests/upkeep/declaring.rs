//! MG-REQ-0609 on a real store and real files: what the code of a project and its store say of the
//! declaration of a table. The tests skip when the DuckDB extensions are not cached and cannot be
//! downloaded and `CI` is unset.

use std::collections::BTreeMap;
use std::path::PathBuf;

use mergus_contracts::Told as _;
use mergus_ports::FileSystem as _;
use mergus_ports::real::{RealDatabase, RealFileSystem, RealSqlParser};
use mergus_project::read_configuration;
use mergus_upkeep::{DeclareError, Declaring, Drafted};

use crate::moving::{database, side};
use crate::renaming::project;

/// A project whose store has `raw.orders`, and the folder that a person works in.
struct Shop {
    database: RealDatabase,
    root: PathBuf,
    current: PathBuf,
}

impl Shop {
    fn new(name: &str) -> Option<Self> {
        let database = database()?;
        let root = project(&database, &format!("declaring-{name}"));
        Some(Self {
            current: root.clone(),
            database,
            root,
        })
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        RealFileSystem
            .create_dir_all(path.parent().unwrap())
            .unwrap();
        RealFileSystem.write(&path, text.as_bytes()).unwrap();
    }

    fn remove(&self, path: &str) {
        RealFileSystem.remove_file(&self.root.join(path)).unwrap();
    }

    fn text(&self, path: &str) -> String {
        String::from_utf8(RealFileSystem.read(&self.root.join(path)).unwrap()).unwrap()
    }

    /// Does `work` on its declarations.
    fn on(
        &self,
        work: impl FnOnce(&Declaring<'_>, &mut mergus_load::Attach<'_>) -> Result<Drafted, DeclareError>,
    ) -> Result<Drafted, DeclareError> {
        let configuration = read_configuration(&RealFileSystem, &self.root).unwrap();
        let store = side(&self.root, "old").store;
        let declaring = Declaring {
            files: &RealFileSystem,
            parser: &RealSqlParser::new(),
            database: &self.database,
            store: Some(&store),
            root: &self.root,
            current: self.current.clone(),
            configuration: &configuration,
            seeds: &[],
            environment: "prod",
        };
        work(&declaring, &mut |_, _| panic!("no source is read in place"))
    }

    /// What is drafted of `given`.
    fn drafted(&self, given: &str, chosen: &[(&str, &str)]) -> Result<Drafted, DeclareError> {
        let pair = |(name, table): &(&str, &str)| ((*name).to_owned(), (*table).to_owned());
        let chosen: BTreeMap<String, String> = chosen.iter().map(pair).collect();
        self.on(|declaring, attach| declaring.drafted(given, &chosen, attach))
    }

    /// Why nothing is drafted of `given`.
    fn refused(&self, given: &str) -> String {
        let refused = self.drafted(given, &[]);
        refused
            .map_or_else(|error| error.text(), |drafted| panic!("{drafted:?}"))
            .to_string()
    }
}

/// The path of each file of `drafted`, and whether it is new.
fn files(drafted: &Drafted) -> Vec<(&str, bool)> {
    let files = drafted.files.iter();
    files
        .map(|file| (file.path.as_str(), file.before.is_none()))
        .collect()
}

const ORDERS: &str = "code/sources/orders.model.yaml";
const NEW: &str = "code/models/new.sql";

// size: one model drafted by each way of naming it, before and after it is written
/// The draft of a model is the same by its name, by its file and from inside its folder, and brings
/// that of the loaded table that it reads.
#[test]
fn mg_req_0609_1_a_model_is_drafted_by_its_name_or_its_file() {
    let Some(mut shop) = Shop::new("given") else {
        return;
    };
    shop.remove(ORDERS);
    shop.write(NEW, "SELECT id, email FROM Orders");
    let drafted = shop.drafted("intermediate.new", &[]).unwrap();
    assert_eq!(
        files(&drafted),
        [(ORDERS, true), ("code/models/new.model.yaml", true)]
    );
    assert_eq!(
        drafted.files[1].text,
        "pauta: 1\nname: intermediate.new\ncode: {duckdb: new.sql}\nstored: false\n\
         inputs:\n  Orders: raw.orders\ncolumns:\n  id: int64\n  email: string\n"
    );
    for given in [NEW, "code/models/new.model.yaml"] {
        if given == NEW {
            assert_eq!(shop.drafted(given, &[]).unwrap(), drafted, "{given}");
        } else {
            assert!(shop.refused(given).contains(given));
        }
    }
    shop.current = shop.root.join("code/models");
    assert_eq!(shop.drafted("new.sql", &[]).unwrap(), drafted);
    assert_eq!(shop.text(NEW), "SELECT id, email FROM Orders");
    // The personal column and the key are for a person to say.
    let left: Vec<String> = drafted.left.iter().map(ToString::to_string).collect();
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(
        left.iter().any(|it| it.contains("`email`")) && left.iter().any(|it| it.contains("key"))
    );

    // Once written, nothing more is to say of either.
    drafted.write(&RealFileSystem, &shop.root).unwrap();
    shop.current.clone_from(&shop.root);
    let paths = [NEW, "code/models/new.model.yaml", ORDERS];
    for given in ["intermediate.new", "raw.orders", "orders"]
        .into_iter()
        .chain(paths)
    {
        assert_eq!(files(&shop.drafted(given, &[]).unwrap()), [], "{given}");
    }
    // What changed in between is not written over.
    shop.write(NEW, "SELECT id, email, 1 AS one FROM Orders");
    let drafted = shop.drafted("intermediate.new", &[]).unwrap();
    assert_eq!(files(&drafted), [("code/models/new.model.yaml", false)]);
    let own = shop.text("code/models/new.model.yaml");
    shop.write("code/models/new.model.yaml", &format!("{own}# mine\n"));
    let error = drafted.write(&RealFileSystem, &shop.root).unwrap_err();
    assert!(
        matches!(error, DeclareError::Unwritable { .. }),
        "{error:?}"
    );
}

/// A declaration that is there is not changed by the draft of who reads it, and says by itself what is
/// wrong in it; what a person has to say is asked until it is said.
#[test]
fn mg_req_0609_5_what_is_declared_stays_as_it_is() {
    let Some(shop) = Shop::new("stays") else {
        return;
    };
    // It lacks a column of the loaded table, which who reads it does not add.
    shop.write(
        ORDERS,
        "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64}\n",
    );
    shop.write(NEW, "SELECT id FROM orders");
    let drafted = shop.drafted(NEW, &[]).unwrap();
    assert_eq!(files(&drafted), [("code/models/new.model.yaml", true)]);

    let orders = "pauta: 1\nname: raw.orders\nexternal: true\n\
                  columns: {id: int64, email: {type: string, personal_data: true}}\n";
    shop.write(ORDERS, orders);
    shop.write(NEW, "SELECT id, email FROM orders");
    let drafted = shop.drafted(NEW, &[]).unwrap();
    assert_eq!(files(&drafted), [("code/models/new.model.yaml", true)]);
    drafted.write(&RealFileSystem, &shop.root).unwrap();
    let asked = |shop: &Shop| {
        let drafted = shop.drafted("intermediate.new", &[]).unwrap();
        let left = drafted.left.iter().map(ToString::to_string);
        left.filter(|it| it.contains("`email`")).count()
    };
    assert_eq!(asked(&shop), 1);
    let own = shop.text("code/models/new.model.yaml");
    let said = own.replace(
        "email: string",
        "email: {type: string, personal_data: true}",
    );
    shop.write("code/models/new.model.yaml", &said);
    assert_eq!(asked(&shop), 0);

    shop.write(
        ORDERS,
        &orders.replace("external: true", "external: true\nodd: 1"),
    );
    shop.write(
        "code/models/new.model.yaml",
        "pauta: 1\nname: intermediate.new\nlost: 1\n",
    );
    let refused = shop.refused("raw.orders");
    assert!(refused.contains("`odd`"), "{refused}");
}

/// A name that two tables have is asked, and a declaration that says it is enough.
#[test]
fn mg_req_0609_1_a_name_of_two_tables_is_asked() {
    let Some(shop) = Shop::new("two") else {
        return;
    };
    shop.write("code/models/orders.sql", "SELECT id FROM orders");
    shop.write(
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
         inputs: {orders: raw.orders}\ncolumns: {id: int64}\n",
    );
    shop.write(NEW, "SELECT id FROM orders");
    let error = shop.drafted("intermediate.new", &[]).unwrap_err();
    let DeclareError::Ambiguous(found) = error else {
        panic!("{error:?}");
    };
    assert_eq!(found.list(), "`intermediate.orders`, `raw.orders`");
    let chosen = shop.drafted("intermediate.new", &[("orders", "intermediate.orders")]);
    let chosen = chosen.unwrap();
    assert!(
        chosen.files[0]
            .text
            .contains("  orders: intermediate.orders\n")
    );
    // The model that has the name does not read itself.
    assert_eq!(
        files(&shop.drafted("intermediate.orders", &[]).unwrap()),
        []
    );
}

/// What cannot be drafted says why, and what to do.
#[test]
fn mg_req_0609_6_what_is_not_known_is_an_error_that_says_it() {
    let Some(shop) = Shop::new("unknown") else {
        return;
    };
    assert!(
        shop.refused("raw.order")
            .contains("did you mean `raw.orders`")
    );
    assert!(shop.refused("code/models/none.sql").contains("no file"));
    for (path, sql, says) in [
        (NEW, "SELECT id FROM nothing", "`nothing`"),
        (NEW, "SELECT FROM WHERE", "syntax error"),
        (NEW, "PIVOT orders ON id USING count(*)", "PIVOT"),
        (NEW, "SELECT nothing FROM orders", "nothing"),
        ("code/models/a b.sql", "SELECT 1 AS id", "`a b`"),
        ("code/models/step.py", "def model(): ...", "Python"),
    ] {
        shop.write(path, sql);
        let refused = shop.refused(path);
        assert!(refused.contains(says), "{sql}: {refused}");
    }
    // A table that no load brought.
    let source = shop.text("code/sources/shop.toml");
    shop.write(
        "code/sources/shop.toml",
        &source.replace("\n[pii]", "\n[tables.returns]\nkey = \"id\"\n\n[pii]"),
    );
    assert!(shop.refused("raw.returns").contains("never loaded"));
    shop.write(NEW, "SELECT id FROM returns");
    assert!(shop.refused(NEW).contains("never loaded"));
}

/// The first load declares what a model reads, and nothing that is declared or that nobody reads.
#[test]
fn mg_req_0609_4_the_first_load_declares_what_a_model_reads() {
    let Some(shop) = Shop::new("loads") else {
        return;
    };
    let loaded = |shop: &Shop| shop.on(|declaring, attach| declaring.loaded(attach));
    assert_eq!(loaded(&shop).unwrap(), Drafted::default());
    shop.remove(ORDERS);
    shop.write(
        "code/models/sent.model.yaml",
        "pauta: 1\nname: gold.sent\ncode: {duckdb: sent.sql}\n\
         inputs: {sent: raw.orders__changes}\ncolumns: {id: int64}\n",
    );
    shop.write("code/models/sent.sql", "SELECT id FROM sent");
    let drafted = loaded(&shop).unwrap();
    let changes = "code/sources/orders__changes.model.yaml";
    assert_eq!(files(&drafted), [(ORDERS, true), (changes, true)]);
    assert_eq!(
        shop.text(ORDERS),
        "pauta: 1\nname: raw.orders\nexternal: true\nkey: [id]\ncolumns:\n  id: int64\n  \
         email: {type: string, personal_data: true}\n"
    );
    // A row that changes is more than once in the changes: they have no key.
    assert!(!shop.text(changes).contains("key:"));
    assert!(shop.text(changes).contains("op: string"));
    assert_eq!(loaded(&shop).unwrap(), Drafted::default());

    // A file that is there and cannot be read is left to who wrote it.
    shop.write(ORDERS, "pauta: [");
    let drafted = loaded(&shop).unwrap();
    assert_eq!(files(&drafted), []);
    assert_eq!(shop.text(ORDERS), "pauta: [");
}
