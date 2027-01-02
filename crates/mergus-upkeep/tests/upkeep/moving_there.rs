//! MG-REQ-0535 with a PostgreSQL that needs no server: the catalog goes there and comes back, what
//! a person has there is kept, and what a stopped move left is ended.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use mergus_adapter_ducklake::SqlCatalog;
use mergus_contracts::Told as _;
use mergus_ops::{OpsPlace, OpsSettings};
use mergus_ports::real::{RealClock, RealFileSystem};
use mergus_ports::{DuckLakeCatalog, FileSystem as _};
use mergus_project::{Configuration, read_configuration};
use mergus_security::SecretString;
use mergus_upkeep::{
    Copied, MoveError, Moving, ProjectMove, Side, former, left_behind, moved_project, remembered,
    used,
};

use crate::moving::{AT_ONCE, FORMER, content, database, names, project, side};
use crate::server::{CONNECTION, PASSWORD, Server};

/// The reference of the secret of the server, as a configuration holds it.
const LAKE: &str = "{ secret = \"lake\" }";

/// The file that says which catalog the project was about to name.
const NAMING: &str = "mergus/operations/moving";

/// The project whose store is the one that [`project`] makes.
pub(crate) const TOML: &str =
    "name = \"shop\"\n\n[warehouse]\nlocation = \"old\"\ndata = \"data\"\n";

/// Both schemas of a project.
const BOTH: [&str; 2] = ["operations", "warehouse"];

/// A project with a store in SQLite, beside an empty server.
pub(crate) struct World {
    pub(crate) root: PathBuf,
    server: Server,
    clock: RealClock,
}

impl World {
    /// `None` where the extensions of DuckDB cannot be had.
    pub(crate) fn new(name: &str) -> Option<Self> {
        let root = project(&database()?, name);
        let toml = root.join("code/project.toml");
        RealFileSystem.write(&toml, TOML.as_bytes()).unwrap();
        let folder = root.join("server");
        RealFileSystem.create_dir_all(&folder).unwrap();
        let server = Server::new(&folder);
        let clock = RealClock::new();
        Some(Self {
            root,
            server,
            clock,
        })
    }

    /// The side in the server.
    fn there(&self) -> Side {
        let store = SqlCatalog {
            catalog: DuckLakeCatalog {
                metadata: format!("postgres:{CONNECTION}"),
                ..side(&self.root, "old").store.catalog
            },
            name: LAKE.to_owned(),
            snapshot: None,
        };
        let place = OpsPlace::Postgres {
            connection: Arc::new(SecretString::from(CONNECTION)),
            name: LAKE.to_owned(),
        };
        Side::new(store, OpsSettings::new(place, self.root.join("work"), None))
    }

    /// The side of `configuration`.
    fn of(&self, configuration: &Configuration) -> Side {
        let catalog = configuration.warehouse(&self.root).catalog;
        if catalog.name() == LAKE {
            self.there()
        } else {
            side(&self.root, "old")
        }
    }

    /// The configuration and the text of the project once its catalog is that of `secret`.
    pub(crate) fn moved(
        &self,
        from: &Configuration,
        secret: Option<&str>,
    ) -> (String, Configuration) {
        moved_project(&RealFileSystem, &self.root, from, secret)
            .unwrap()
            .unwrap()
    }

    pub(crate) fn read(&self) -> Configuration {
        read_configuration(&RealFileSystem, &self.root).unwrap()
    }

    /// Moves the project to the catalog of `secret`, and returns what it copied and kept.
    pub(crate) fn goes(&self, secret: Option<&str>) -> Result<(Copied, Vec<String>), MoveError> {
        let from = self.read();
        let (text, to) = self.moved(&from, secret);
        let project = self.between((&from, &to), &text);
        let moving = self.moving(&project);
        let copied = moving.check()?;
        moving.copy()?;
        project.remember(false).unwrap();
        project.write().unwrap();
        let (kept, warning) = project.retire(&moving);
        assert_eq!(warning, None);
        project.remember(true).unwrap();
        Ok((copied, kept))
    }

    pub(crate) fn between<'a>(
        &'a self,
        (from, to): (&'a Configuration, &'a Configuration),
        text: &'a str,
    ) -> ProjectMove<'a> {
        ProjectMove {
            files: &RealFileSystem,
            root: &self.root,
            from,
            to,
            text,
        }
    }

    fn moving<'a>(&'a self, project: &'a ProjectMove<'a>) -> Moving<'a> {
        let side = |of: &Configuration| Ok::<_, MoveError>(self.of(of));
        project.moving(&self.server, &self.clock, side).unwrap()
    }

    /// What `check` says of a move to the server.
    pub(crate) fn check(&self) -> Result<Copied, MoveError> {
        let from = self.read();
        let (text, to) = self.moved(&from, Some("lake"));
        self.moving(&self.between((&from, &to), &text)).check()
    }

    /// The former catalogs, each with its size.
    pub(crate) fn former(&self) -> Vec<(String, Option<u64>)> {
        let ports = (&RealFileSystem as _, Some(&self.server as _));
        former(ports, &self.root, &self.read(), |of| Some(self.of(of)))
    }
}

/// The error that `result` is.
fn told<T>(result: Result<T, MoveError>) -> String {
    let error = result.err().unwrap();
    assert_eq!(error.code(), "MG-0516");
    let told = error.text().to_string();
    assert!(!told.contains(PASSWORD), "{told}");
    told
}

/// The former `schemas` of the server of `world` are told with their size, which a server that does
/// not answer does not tell.
fn assert_former(world: &World, schemas: &[&str]) {
    let found = world.former();
    let sized = |name: &&str| (format!("{LAKE}: {name}"), Some(8192));
    let mut sized = schemas.iter().map(sized);
    assert!(sized.all(|of| found.contains(&of)), "{found:?}");
    world.server.stop(true);
    let found = world.former();
    assert!(found.contains(&(LAKE.to_owned(), None)), "{found:?}");
    world.server.stop(false);
}

#[test]
fn mg_req_0535_a_catalog_goes_to_a_server_and_comes_back() {
    let Some(world) = World::new("there") else {
        return;
    };
    let before = content(&world.server, &side(&world.root, "old"));
    let (copied, kept) = world.goes(Some("lake")).unwrap();
    assert_eq!((copied.tables, copied.versions), (2, before[3] + 1));
    assert_eq!(copied.operations, 3);
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert_eq!(names(&world.root, "old"), FORMER);
    assert_eq!(world.server.schemas(), BOTH);
    assert_eq!(BOTH.map(|name| world.server.comment(name)), [None, None]);
    assert_eq!(content(&world.server, &world.there())[..3], before[..3]);
    let text = RealFileSystem.read(&world.root.join("code/project.toml"));
    let text = String::from_utf8(text.unwrap()).unwrap();
    assert!(text.contains(&format!("catalog = {LAKE}")), "{text}");
    assert_eq!(remembered(&RealFileSystem, &world.root), None);

    // A place where a project works takes no other one.
    let error = world.check().unwrap_err();
    assert!(matches!(error, MoveError::NotEmpty { .. }), "{error}");

    let (_, kept) = world.goes(None).unwrap();
    let schemas = ["operations_before_sqlite", "warehouse_before_sqlite"];
    assert_eq!(world.server.schemas(), schemas);
    assert!(
        kept.iter().any(|kept| kept.contains(schemas[1])),
        "{kept:?}"
    );
    let back = content(&world.server, &side(&world.root, "old"));
    assert_eq!(back[..3], before[..3]);
    let secret = remembered(&RealFileSystem, &world.root);
    assert_eq!(secret, Some((LAKE.to_owned(), true)));
    assert_former(&world, &schemas);

    // The names of before are taken: the next ones have a number.
    world.goes(Some("lake")).unwrap();
    world.goes(None).unwrap();
    world.goes(Some("lake")).unwrap();
    world.goes(None).unwrap();
    let named = |name: &str| world.server.schemas().contains(&name.to_owned());
    let kept = names(&world.root, "old");
    for number in ["", "-2", "-3"] {
        let name = format!("operations.before-postgresql{number}.sqlite");
        assert!(kept.contains(&name), "{kept:?}");
    }
    assert!(named("warehouse_before_sqlite_2") && named("operations_before_sqlite_3"));
}

/// MG-REQ-0535.1 and MG-REQ-0018.3: a move does not begin where it cannot write, nor over what is
/// of someone else.
#[test]
fn mg_req_0535_1_a_server_that_cannot_be_used_is_refused_before_anything_is_written() {
    let Some(world) = World::new("refused") else {
        return;
    };
    world.server.stop(true);
    let told_of = told(world.check());
    assert!(told_of.contains("Postgres"), "{told_of}");
    world.server.stop(false);
    for name in BOTH {
        world.server.make(name, None);
        world.server.hold(name);
        let error = world.goes(Some("lake")).unwrap_err();
        assert!(matches!(error, MoveError::NotEmpty { .. }), "{error}");
        assert!(told(Err::<(), _>(error)).contains(LAKE));
        assert!(world.server.schemas().contains(&name.to_owned()));
        world.server.forget(name);
    }
    // One that is empty is taken, whatever it says.
    world.server.make("warehouse", Some("of a person"));
    assert_eq!(world.check().unwrap().tables, 2);
    world.server.read_only();
    let error = world.check().unwrap_err();
    assert!(matches!(error, MoveError::MayNotCreate { .. }), "{error}");
    assert!(told(Err::<(), _>(error)).contains(LAKE));
    assert_eq!(
        names(&world.root, "old"),
        ["catalog.sqlite", "operations.sqlite"]
    );
}

/// MG-REQ-0535.3: each statement of the server fails in turn, and the same move ends then.
#[test]
fn mg_req_0535_3_a_move_that_the_server_stops_begins_again() {
    let statements = [
        "DROP SCHEMA",
        "CREATE SCHEMA \"operations\"",
        "COMMENT ON SCHEMA \"warehouse\" IS 'mergus",
        "ducklake_flush_inlined_data",
        "INSERT INTO \"new_warehouse\"",
        "SELECT count(*) FROM ((",
        "ducklake_snapshots",
        "CREATE TABLE IF NOT EXISTS \"operations\"",
    ];
    // Several at once, each with a project and a server of its own.
    for some in statements.chunks(AT_ONCE) {
        thread::scope(|scope| {
            for statement in some {
                scope.spawn(|| stopped_by(statement));
            }
        });
    }
}

/// Makes `statement` fail in the server while a move goes there, and moves again.
fn stopped_by(statement: &str) {
    let Some(world) = World::new("stopped-there") else {
        return;
    };
    let before = content(&world.server, &side(&world.root, "old"));
    world.server.refuse(statement);
    let Err(error) = world.goes(Some("lake")) else {
        panic!("{statement} did not fail");
    };
    assert!(
        matches!(error, MoveError::Failed { .. }),
        "{statement}: {error}"
    );
    assert!(!RealFileSystem.exists(&world.root.join(NAMING)).unwrap());
    assert_ne!(world.read().warehouse(&world.root).catalog.name(), LAKE);
    world.server.allow_all();
    let (copied, _) = world.goes(Some("lake")).unwrap();
    assert_eq!(copied.tables, 2, "{statement}");
    let there = content(&world.server, &world.there());
    assert_eq!(there[..3], before[..3], "{statement}");
}

/// MG-REQ-0535.3: `project.toml` names the server, and the move stopped before it took off its mark
/// and renamed the former side.
#[test]
fn mg_req_0535_3_a_move_that_stopped_once_it_was_named_is_ended() {
    let Some(world) = World::new("named-there") else {
        return;
    };
    let from = world.read();
    let (text, to) = world.moved(&from, Some("lake"));
    let project = world.between((&from, &to), &text);
    let moving = world.moving(&project);
    moving.copy().unwrap();
    let marks = BOTH.map(|name| world.server.comment(name));
    assert_eq!(marks, [Some(project.mark()), Some(project.mark())]);
    project.write().unwrap();
    let now = world.read();
    let left = left_behind(&RealFileSystem, &world.root, &now).unwrap();
    assert_eq!(world.of(&left).store.name, "old");

    let ports = (&RealFileSystem as _, Some(&world.server as _));
    let side = || Ok::<_, MoveError>(world.there());
    // What names the former one says nothing of a mark.
    used(ports, &world.root, &from, side).unwrap();
    assert_eq!(BOTH.map(|name| world.server.comment(name)), marks);
    used(ports, &world.root, &now, side).unwrap();
    assert_eq!(BOTH.map(|name| world.server.comment(name)), [None, None]);
    // Nothing is left to take off.
    used(ports, &world.root, &now, || Err(MoveError::Busy)).unwrap();

    // A server that does not rename the former side leaves a warning, and no error.
    let back = world.moved(&now, None);
    let project = world.between((&now, &back.1), &back.0);
    world.server.refuse("ALTER SCHEMA");
    let (kept, warning) = project.retire(&world.moving(&project));
    assert_eq!(kept, [""; 0]);
    let warning = warning.unwrap();
    assert!(warning.warning, "{warning:?}");
    assert_eq!(warning.code, "MG-0516");
    let told = warning.message.to_string();
    assert!(told.contains("uses its new catalog"), "{told}");
    project.remember(false).unwrap();
    let left = left_behind(&RealFileSystem, &world.root, &back.1).unwrap();
    assert_eq!(left.warehouse(&world.root).catalog.name(), LAKE);
    project.remember(true).unwrap();
    assert_eq!(left_behind(&RealFileSystem, &world.root, &back.1), None);
}

/// MG-REQ-0535.3: what a stopped move left holds tables, and it is not of someone else: a server
/// that does not drop it fails for that, and not because a person uses it.
#[test]
fn mg_req_0535_3_a_stopped_copy_that_stays_is_not_of_a_person() {
    let Some(world) = World::new("stays-there") else {
        return;
    };
    world.server.refuse("SELECT count(*) FROM ((");
    world.goes(Some("lake")).unwrap_err();
    assert_eq!(world.server.schemas(), BOTH);
    world.server.allow_all();
    world.server.refuse("DROP SCHEMA");
    let error = world.goes(Some("lake")).unwrap_err();
    assert!(matches!(error, MoveError::Failed { .. }), "{error}");
}
