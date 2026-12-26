//! `mergus ui` (MG-REQ-1430): serves the interface of the project to the browser of the person
//! who started it, until Ctrl-C.
//!
//! The server is the edge's ([`Interface`]). Here one thread watches the project and tells the
//! pages what changes ([`watcher`]), another does what they ask ([`runs`]) and closes the door
//! behind the browser ([`door`]), and the thread of the command listens to the terminal.

mod door;
mod runs;
mod watcher;

use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use mergus_contracts::generated::mergus_ui_v1::MergusUi;
use mergus_contracts::{Contract, Diagnostic, validate};
use mergus_ports::CancelToken;
use serde_json::Value;

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::table::{BASE, MANIFEST, NO_OPEN, PORT};
use crate::commands::{project, run_id};
use crate::{Answer, Asked, Interface, ListenError, Listening, Outcome};
use door::Door;
use runs::Runs;
use watcher::Watcher;

/// How long the requests that write have to end after Ctrl-C (MG-REQ-1430.4).
const LAST_REQUESTS: Duration = Duration::from_secs(10);

/// How often a thread that waits looks again.
const POLL: Duration = Duration::from_millis(100);

/// What a person can do while it serves.
const HOW: &str = "Whoever opens this address can see and do everything here, as you. \
                   Press Enter for a new address, or Ctrl-C to stop.";

/// The private files of the servers of a project: the page that leads to an address, and the
/// output of the runs they started (MG-REQ-1430.4, MG-REQ-1431.7).
const PLACE: &str = ".mergus/work/ui";

/// Runs `ui` for `invocation`, until Ctrl-C.
///
/// # Errors
///
/// Fails outside a project, when the port is in use, and when it cannot listen, draw a secret
/// or write its private files or its output.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CommandError> {
    let interface = ports
        .interface
        .ok_or_else(|| CommandError::Internal("this program has no interface".to_owned()))?;
    if invocation.flag(MANIFEST) {
        let base = invocation.value(BASE).unwrap_or_default();
        output.outcome(Outcome::Pieces(pieces(interface, base)?))?;
        return Ok(Vec::new());
    }
    let root = project::find(ports.environment, ports.files)?;
    let port = invocation
        .value(PORT)
        .and_then(mergus_command::values::port);
    let stream = run_id::draw(ports.random);
    let listening = interface
        .listen(port, &stream)
        .map_err(|error| match (error, port) {
            (ListenError::InUse, Some(port)) => CommandError::PortInUse { port },
            (error, _) => CommandError::Internal(format!("the server cannot listen: {error}")),
        })?;
    let served = serve(
        ports,
        &root,
        listening.as_ref(),
        !invocation.flag(NO_OPEN),
        output,
    );
    // Whatever ended it, nothing listens any more.
    listening.stop(Duration::ZERO);
    served.map(|()| Vec::new())
}

/// The manifest of the pieces, whose API a host reaches at `base` (MG-REQ-1440).
fn pieces(interface: &dyn Interface, base: &str) -> Result<Value, CommandError> {
    let text = interface.manifest().ok_or(CommandError::NoPieces)?;
    let wrong = |what: &str| CommandError::Internal(format!("the manifest of the pieces {what}"));
    let mut manifest: Value =
        serde_json::from_slice(text).map_err(|error| wrong(&format!("is not JSON: {error}")))?;
    let backend = manifest
        .get_mut("backend")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| wrong("names no `backend`"))?;
    backend.insert("base".to_owned(), base.into());
    Ok(manifest)
}

/// Serves the project at `root` with `listening` until Ctrl-C, and opens a browser when
/// `browser` is true.
fn serve(
    ports: &Ports<'_>,
    root: &Path,
    listening: &dyn Listening,
    browser: bool,
    output: &mut Output<'_>,
) -> Result<(), CommandError> {
    let place = place(ports, root)?;
    let mut watcher = Watcher::new(ports, root, listening);
    let mut runs = Runs::new(ports, root, &place);
    let door = Door::new(ports, listening, &place);
    let address = door.address()?;
    say(&address, output)?;
    if browser {
        door.open(&address);
    }
    let ended = CancelToken::new();
    let clock = ports.clock;
    thread::scope(|scope| {
        scope.spawn(|| {
            while !ended.is_cancelled() {
                watcher.look();
                clock.sleep(POLL);
            }
        });
        scope.spawn(|| {
            while !ended.is_cancelled() {
                if let Some(request) = listening.asked(POLL) {
                    runs.start(request);
                }
                runs.look();
                door.look();
            }
        });
        // Dropped last, however the command ends: a thread left would keep it here for ever.
        let _threads = Ends(&ended);
        let listened = listen(ports, listening, &door, output);
        // What was asked before is still done, and answered, while the last requests end.
        listening.stop(LAST_REQUESTS);
        listened
    })?;
    door.close();
    log(listening, output)
}

/// Ends the threads that look at its token when it is dropped.
struct Ends<'a>(&'a CancelToken);

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// Waits for Ctrl-C, meanwhile giving a new address to a person who presses Enter
/// (MG-REQ-1431.1) and saying what was served.
fn listen(
    ports: &Ports<'_>,
    listening: &dyn Listening,
    door: &Door<'_>,
    output: &mut Output<'_>,
) -> Result<(), CommandError> {
    let mut person = ports.who_answers(Asked::Address).filter(|_| !output.json());
    while !ports.cancel.is_cancelled() {
        match person {
            Some(someone) => match someone.answer(Asked::Address, &ports.cancel) {
                Answer::Text(_) => say(&door.address()?, output)?,
                Answer::Nothing => person = None,
                Answer::Cancelled => break,
            },
            None => ports.clock.sleep(POLL),
        }
        log(listening, output)?;
    }
    Ok(())
}

/// Says the address to open (MG-REQ-1430.1, MG-REQ-1430.5).
fn say(address: &str, output: &mut Output<'_>) -> Result<(), CommandError> {
    let document = validate(&MergusUi {
        contract: MergusUi::NAME.to_owned(),
        contract_version: i64::from(MergusUi::VERSION),
        address: address.to_owned(),
    })
    .map_err(|error| CommandError::Internal(error.to_string()))?;
    output.outcome(Outcome::Document(document))?;
    output.note(HOW)
}

/// Writes one log line per request answered since the last call (MG-REQ-1458.1).
fn log(listening: &dyn Listening, output: &mut Output<'_>) -> Result<(), CommandError> {
    let served = listening.served();
    served.iter().try_for_each(|served| output.served(served))
}

/// The private directory of the servers of the project at `root`, which only the person reads.
fn place(ports: &Ports<'_>, root: &Path) -> Result<PathBuf, CommandError> {
    let place = root.join(PLACE);
    ports
        .files
        .create_private_dir(&place)
        .map_err(|error| CommandError::Unwritable {
            path: PLACE.to_owned(),
            message: error.to_string(),
        })?;
    Ok(place)
}

/// The files of `place` whose name is `prefix`, then anything.
fn left_in(files: &dyn mergus_ports::FileSystem, place: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut left = files.list_dir(place).unwrap_or_default();
    left.retain(|path| {
        path.file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(prefix))
    });
    left
}
