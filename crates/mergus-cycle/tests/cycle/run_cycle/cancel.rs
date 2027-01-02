//! MG-REQ-0708: Ctrl-C while an engine runs. The token reaches the Polars child, which the
//! port kills, and the run ends cancelled with exit code 7, its work zone cleaned.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_cycle::{
    CANCELLED_EXIT_CODE, Executed, PolarsModel, PolarsParameter, PolarsSource, PolarsStep,
    PolarsWork, Run,
};
use mergus_ports::{
    CancelToken, Conversation, FileSystem, Message, PortError, ProcessOutput, Python, PythonTree,
    Talk,
};
use mergus_publish::CANDIDATES;

use crate::run_cycle::fixture::{
    COUNT, Log, at, cleared, database, end, fingerprint, models, orders, plan, read, tree,
    work as folder,
};

/// An interpreter whose child runs until Ctrl-C, then is killed, as the real port does.
#[cfg(test)]
struct CtrlC;

#[cfg(test)]
impl Python for CtrlC {
    fn parse(&self, _: &str) -> Result<PythonTree, PortError> {
        Err(PortError::Failed(Message::said("not parsed here")))
    }

    fn run(&self, _: &str, _: &[String], _: &Path) -> Result<ProcessOutput, PortError> {
        Err(PortError::Failed(Message::said("no program runs here")))
    }

    fn converse(
        &self,
        conversation: &Conversation<'_>,
        _: &mut Talk<'_>,
    ) -> Result<ProcessOutput, PortError> {
        conversation.cancel.cancel();
        Err(PortError::Cancelled)
    }
}

/// `orders_big` as a Polars step of one function, `big`, which reads `stg_orders`, run by
/// [`CtrlC`].
#[cfg(test)]
fn polars_big(files: &dyn FileSystem) -> PolarsWork<'_> {
    let module = at("code/models/orders_big.py");
    files.write(&module, b"").unwrap();
    PolarsWork {
        python: &CtrlC,
        files,
        model: PolarsModel {
            name: "intermediate.orders_big".to_owned(),
            module,
            lib: PathBuf::from("/p/lib"),
            steps: vec![PolarsStep {
                name: "big".to_owned(),
                parameters: vec![PolarsParameter {
                    name: "orders".to_owned(),
                    source: PolarsSource::Input("stg_orders".to_owned()),
                }],
            }],
        },
        schemas: BTreeMap::new(),
        raw: BTreeMap::new(),
        output: None,
        personal: false,
    }
}

#[test]
fn mg_req_0708_cancel_kills_polars_child_and_exits_7() {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    let cancel = CancelToken::new();
    let run = Run::begin(&files, folder(), "run1", cancel.clone()).unwrap();
    let planned = plan(&project, run.available(), 1);
    let log = Log::default();
    let mut work = models(&files, &database, &project, &log, None);
    // `orders_big` is a Polars step whose child is running when Ctrl-C arrives.
    work.models.insert(
        "intermediate.orders_big".to_owned(),
        Box::new(polars_big(&files)),
    );
    let executed = run
        .execute(&run.adopt(&planned).unwrap(), &cleared(), &mut work)
        .unwrap();
    assert!(cancel.is_cancelled());
    assert_eq!(executed, Executed::Cancelled);
    assert_eq!(executed.exit_code(), CANCELLED_EXIT_CODE);
    assert_eq!(CANCELLED_EXIT_CODE, 7);
    // `orders_count` never started.
    assert_eq!(
        log.events(),
        [
            "start intermediate.stg_orders",
            "end intermediate.stg_orders"
        ]
    );
    let scratch = run.scratch().to_path_buf();
    end(run);
    assert!(
        !tree(&files, &scratch)
            .iter()
            .any(|path| path.contains("polars"))
    );
    assert!(tree(&files, &at("work/runs")).is_empty());
    let stg = format!(
        "work/{CANDIDATES}/{}",
        fingerprint(&planned, "intermediate.stg_orders")
    );
    assert_eq!(
        tree(&files, &folder().join(CANDIDATES)),
        [
            stg.clone(),
            format!("{stg}/complete.json"),
            format!("{stg}/result.arrow")
        ]
    );
}
