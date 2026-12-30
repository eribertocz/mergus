//! MG-REQ-0116: an edge that stops listening leaves no command half done.

use mergus_contracts::Text;
use std::cell::Cell;
use std::path::Path;

use mergus_ops::audit_log;
use mergus_sim::{SeenDatabase, SimRandom};

use super::{FileOps, on_a_project, operations};
use crate::{CommandError, Listener, Message, Request, RunRequest, Transcript, run};

/// Hears every message but the ones from `leaves` on, and says what it heard.
struct Leaving {
    leaves: usize,
    heard: usize,
}

impl Listener for Leaving {
    fn hear(&mut self, _: Message<'_>) -> Result<(), CommandError> {
        self.heard += 1;
        if self.heard > self.leaves {
            return Err(CommandError::Internal(Text::verbatim("the socket closed")));
        }
        Ok(())
    }

    fn transcript(&mut self) -> Transcript {
        Transcript::default()
    }

    fn replay(&mut self, _: &Transcript) -> Result<(), CommandError> {
        Ok(())
    }
}

/// Runs the project for a listener that leaves after `leaves` messages; returns whether it
/// left before the end.
fn left_after(leaves: usize) -> bool {
    let left = Cell::new(false);
    on_a_project(|machine, call, listener| {
        let engine = FileOps::new();
        let ops = SeenDatabase::new(&engine, machine.files);
        let ports = crate::Ports {
            ops_database: Some(&ops),
            ..*machine
        };
        let request = RunRequest::new([]).unwrap();
        let mut leaving = Leaving { leaves, heard: 0 };
        let ended = run(&ports, call, &request, &mut leaving);
        left.set(leaving.heard > leaves);
        assert_eq!(ended.is_err(), left.get(), "{leaves}: {ended:?}");
        if let Err(stopped) = ended {
            assert_eq!(stopped.0.exit_code, 10, "{leaves}");
            let error = stopped.0.diagnostics.last().unwrap();
            assert_eq!(error.code, "MG-1304", "{leaves}");
        }
        let root = Path::new("/work/shop");
        let settings = operations(root);
        let audit = audit_log(&ops, ports.files, &settings).unwrap();
        assert_eq!(audit.lines().count(), 1, "{leaves}: {audit}");
        // Neither a journal nor its lock, neither a run lock nor a scratch directory is left.
        for directory in [settings.journals(), settings.work.join("runs")] {
            let kept = ports.files.list_dir(&directory).unwrap_or_default();
            assert!(kept.is_empty(), "{leaves}: {kept:?}");
        }
        // The next run of the same process takes the same locks.
        let ports = crate::Ports {
            random: &SimRandom::new(8),
            ..ports
        };
        let done = run(&ports, call, &request, listener).unwrap();
        assert_eq!(done.exit_code, 0, "{leaves}");
    });
    left.get()
}

#[test]
fn mg_req_0116_a_listener_that_leaves_never_leaves_a_run_half_done() {
    let mut leaves = 0;
    while left_after(leaves) {
        leaves += 1;
    }
    assert!(leaves > 5, "{leaves}");
}
