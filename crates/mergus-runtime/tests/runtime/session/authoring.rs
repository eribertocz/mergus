//! The commands that write the files of a project, and the secrets.

use std::path::Path;

use mergus_ports::FileSystem as _;
use mergus_sim::SimEnvironment;

use super::{Answer, Answering, Machine, ROOT, ask, assert_story, flag, option, word};

#[test]
fn mg_req_1301_a_project_is_made_once() {
    let mut machine = Machine::new(&[]);
    ask!(machine, init, InitRequest, flag("--dry-run"));
    ask!(machine, init, InitRequest, option("--data", "lake"));
    ask!(machine, init, InitRequest);
    assert_story!(machine, "init");
}

#[test]
fn mg_req_1301_a_person_is_asked_for_what_the_words_do_not_say() {
    let mut machine = Machine::new(&[]);
    machine.person = Answering(Answer::Text("bakery".to_owned()));
    ask!(machine, init, InitRequest);
    machine.person = Answering(Answer::Cancelled);
    ask!(machine, init, InitRequest);
    ask!(
        machine,
        init,
        InitRequest,
        option("--name", "bakery"),
        flag("--demo"),
        flag("--yes")
    );
    assert_story!(machine, "init_asks");
}

#[test]
fn mg_req_1304_a_source_and_a_model_are_added_once() {
    let mut machine = Machine::new(&[("code/project.toml", "name = \"shop\"\n")]);
    ask!(
        machine,
        add_source,
        AddSourceRequest,
        word("till"),
        flag("--dry-run")
    );
    ask!(machine, add_source, AddSourceRequest, word("till"));
    ask!(machine, add_source, AddSourceRequest, word("till"));
    ask!(machine, add_source, AddSourceRequest, word("Till 2"));
    ask!(
        machine,
        new_model,
        NewModelRequest,
        word("sales"),
        flag("--dry-run")
    );
    ask!(machine, new_model, NewModelRequest, word("sales"));
    ask!(
        machine,
        new_model,
        NewModelRequest,
        word("sales"),
        flag("--py")
    );
    ask!(
        machine,
        new_model,
        NewModelRequest,
        word("days"),
        flag("--py"),
        option("--gold", "trade")
    );
    ask!(machine, new_model, NewModelRequest, word("Sales Day"));
    assert_story!(machine, "add");
}

#[test]
fn mg_req_0699_the_models_take_their_canonical_form() {
    let mut machine = Machine::new(&[
        ("code/project.toml", "name = \"shop\"\n"),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "select 1 as id"),
        (
            "code/models/broken.model.yaml",
            "pauta: 1\nname: intermediate.broken\ncode: {duckdb: broken.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/broken.sql", "select from from"),
    ]);
    ask!(machine, fmt, FmtRequest);
    machine.write(
        "code/models/broken.model.yaml",
        "pauta: 1\nname: intermediate.broken\ninputs: {orders: intermediate.orders}\n\
         code: {duckdb: broken.sql}\ncolumns: {id: int32}\n",
    );
    machine.write("code/models/broken.sql", "SELECT id FROM orders\n");
    ask!(machine, fmt, FmtRequest, flag("--check"));
    ask!(machine, fmt, FmtRequest, flag("--dry-run"));
    ask!(machine, fmt, FmtRequest);
    ask!(machine, fmt, FmtRequest, flag("--check"));
    assert_story!(machine, "fmt");
}

#[test]
fn mg_req_1007_a_secret_is_kept_and_never_told() {
    let mut machine = Machine::new(&[
        ("code/project.toml", "name = \"shop\"\n"),
        (
            "code/sources/till.toml",
            "kind = \"database\"\nengine = \"postgresql\"\n\
             connection = { secret = \"till\" }\n[tables.sales]\n",
        ),
    ]);
    ask!(machine, secret_set, SecretSetRequest, word("till"));
    ask!(machine, doctor, DoctorRequest);
    machine.person = Answering(Answer::Text("postgresql://till:hunter2@db/till".to_owned()));
    ask!(machine, secret_set, SecretSetRequest, word("till"));
    ask!(machine, doctor, DoctorRequest);
    ask!(machine, doctor, DoctorRequest, option("--source", "tills"));
    ask!(machine, secret_set, SecretSetRequest, word("a b"));
    let story = machine.story();
    assert!(!story.contains("hunter2"), "{story}");
    assert_story!(machine, "secret");
}

#[test]
fn mg_req_1346_doctor_says_where_each_setting_comes_from() {
    let mut machine = Machine::new(&[
        (
            "code/project.toml",
            "name = \"shop\"\n[warehouse]\nlocation = \"gold\"\n\
             [environments.staging.warehouse]\nlocation = \"staging\"\n\
             [environments.dev-ana]\n",
        ),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT 1 AS id\n"),
    ]);
    ask!(machine, doctor, DoctorRequest);
    ask!(machine, doctor, DoctorRequest, option("--env", "staging"));
    ask!(machine, doctor, DoctorRequest, option("--env", "dev-ana"));
    // No program of this machine can be confined.
    machine.write(
        "code/models/rated.model.yaml",
        "pauta: 1\nname: intermediate.rated\ninputs: {orders: intermediate.orders}\n\
         code: {python: {file: rated.py, function: rated}}\ncolumns: {id: int32}\n",
    );
    machine.write(
        "code/models/rated.py",
        "def rated(orders):\n    return orders\n",
    );
    ask!(machine, doctor, DoctorRequest);
    // The user's own settings.
    let settings = Path::new("/home/ana/.config/mergus/config.toml");
    let folder = settings.parent().unwrap();
    machine.files.create_dir_all(folder).unwrap();
    machine
        .files
        .write(settings, b"max_parallel = 3\n")
        .unwrap();
    machine.environment =
        SimEnvironment::new([("PATH", "/usr/bin")], Some("/home/ana/.config".into()))
            .with_current_dir(ROOT);
    ask!(machine, doctor, DoctorRequest);
    assert_story!(machine, "doctor");
}
