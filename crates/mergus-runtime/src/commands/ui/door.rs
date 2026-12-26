//! How the browser of the person gets in: the address with its token, and the private page that
//! leads to it (MG-REQ-1431).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use mergus_ports::{Child, Environment, ProcessCommand};

use super::left_in;
use crate::commands::error::CommandError;
use crate::commands::ports::Ports;
use crate::commands::run_id;
use crate::{Listening, Offer};

/// How long a token is worth, and the page that carries it is kept (MG-REQ-1431.7).
const WORTH: Duration = Duration::from_secs(60);

/// The start of the name of that page.
const PAGE: &str = "open-";

/// The variables a program that opens a browser needs, when they are set: where the screen is,
/// which browser the person chose and where it keeps its profile. A secret of Mergus is never
/// among them (MG-REQ-1067).
const PASSED: [&str; 39] = [
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "LANG",
    "LC_ALL",
    "TMPDIR",
    BROWSER,
    DISPLAY[0],
    DISPLAY[1],
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
    "XDG_CONFIG_DIRS",
    "XDG_DATA_HOME",
    "XDG_DATA_DIRS",
    "XDG_CACHE_HOME",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_TYPE",
    "DESKTOP_SESSION",
    "KDE_FULL_SESSION",
    "KDE_SESSION_VERSION",
    "GNOME_DESKTOP_SESSION_ID",
    "WSL_DISTRO_NAME",
    "WSL_INTEROP",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "USERPROFILE",
    "USERNAME",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "TEMP",
    "TMP",
    "HOMEDRIVE",
    "HOMEPATH",
];

/// The variable that names a browser.
const BROWSER: &str = "BROWSER";

/// The variables that say where the screen is, on a system that has them.
const DISPLAY: [&str; 2] = ["WAYLAND_DISPLAY", "DISPLAY"];

/// The way in, for the browser of the person who started the server and for no other.
pub(super) struct Door<'a> {
    ports: crate::Ports<'a>,
    listening: &'a dyn Listening,
    place: &'a Path,
    /// When the last token stops being worth anything, on the monotonic clock.
    until: Mutex<Duration>,
    page: Mutex<Option<Page>>,
}

/// The private page that leads to an address.
struct Page {
    path: PathBuf,
    /// The program that opens it.
    opener: Box<dyn Child>,
}

impl<'a> Door<'a> {
    /// The door of `listening`, whose private pages are in `place`. The pages that a server
    /// killed at once left there are removed: their tokens are worth nothing.
    pub(super) fn new(ports: &Ports<'a>, listening: &'a dyn Listening, place: &'a Path) -> Self {
        let now = ports.clock.now().unix_nanos();
        for page in left_in(ports.files, place, PAGE) {
            let old = ports
                .files
                .entry(&page)
                .is_ok_and(|entry| now.saturating_sub(entry.modified.unix_nanos()) > nanos(WORTH));
            if old {
                // One that cannot be removed now is by the next server.
                let _ = ports.files.remove_file(&page);
            }
        }
        Self {
            ports: ports.machine(),
            listening,
            place,
            until: Mutex::default(),
            page: Mutex::new(None),
        }
    }

    /// A new address, whose token opens one session within 60 seconds; the one before it opens
    /// none any more (MG-REQ-1431.1).
    pub(super) fn address(&self) -> Result<String, CommandError> {
        let token = self.secret()?;
        let session = self.secret()?;
        let address = format!("{}#{token}", self.listening.address());
        let mut until = lock(&self.until);
        *until = self.ports.clock.monotonic().elapsed() + WORTH;
        self.listening.offer(Offer { token, session });
        Ok(address)
    }

    /// 256 bits of the randomness of the system, in hexadecimal.
    fn secret(&self) -> Result<String, CommandError> {
        let mut bytes = [0_u8; 32];
        self.ports
            .random
            .fill_secret(&mut bytes)
            .map_err(|error| CommandError::Internal(error.to_string()))?;
        Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    /// Opens `address` in the browser of the person, when there is one. No program gets it as an
    /// argument, which another account of the computer could read: the browser gets a private
    /// page that leads to it (MG-REQ-1431.7). The address was printed, so a browser that does
    /// not open is no error.
    pub(super) fn open(&self, address: &str) {
        let Some((program, mut args)) = opener(self.ports.environment) else {
            return;
        };
        let path = self
            .place
            .join(format!("{PAGE}{}.html", run_id::draw(self.ports.random)));
        if self
            .ports
            .files
            .write_new(&path, page(address).as_bytes())
            .is_err()
        {
            return;
        }
        args.push(path.display().to_string());
        let passed = PASSED.iter().filter_map(|name| {
            let value = self.ports.environment.var(name)?;
            Some(((*name).to_owned(), value))
        });
        let command = ProcessCommand {
            program: program.to_owned(),
            args,
            env: passed.collect(),
            clear_env: true,
            ..ProcessCommand::default()
        };
        match self.ports.spawner.detach(&command, None) {
            Ok(opener) => *lock(&self.page) = Some(Page { path, opener }),
            Err(_) => drop(self.ports.files.remove_file(&path)),
        }
    }

    /// Makes the token worth nothing after its minute, and removes the page then, or once the
    /// token is used.
    pub(super) fn look(&self) {
        let over = {
            // Held, so that a token offered meanwhile is not the one withdrawn.
            let until = lock(&self.until);
            let over = self.ports.clock.monotonic().elapsed() >= *until;
            if over {
                self.listening.withdraw();
            }
            over
        };
        let mut page = lock(&self.page);
        let Some(open) = page.as_mut() else {
            return;
        };
        // Only so that the system forgets a program that ended.
        let _ = open.opener.try_wait();
        if (over || self.listening.taken()) && self.removed(&open.path) {
            *page = None;
        }
    }

    /// Removes the page, whatever its token is worth: nothing listens any more.
    pub(super) fn close(&self) {
        if let Some(open) = lock(&self.page).take() {
            self.removed(&open.path);
        }
    }

    /// Removes the file at `path`; false when it is still there, as when Windows reads it.
    fn removed(&self, path: &Path) -> bool {
        self.ports.files.remove_file(path).is_ok()
            || matches!(self.ports.files.exists(path), Ok(false))
    }
}

/// What `mutex` holds, whatever happened to a thread that held it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `duration` in nanoseconds.
fn nanos(duration: Duration) -> i128 {
    i128::try_from(duration.as_nanos()).unwrap_or(i128::MAX)
}

/// The program that opens a file in the browser of the person, with its first arguments; `None`
/// when there is no screen to open it on.
fn opener(environment: &dyn Environment) -> Option<(&'static str, Vec<String>)> {
    if cfg!(target_os = "macos") {
        return Some(("open", Vec::new()));
    }
    if cfg!(windows) {
        let handler = "url.dll,FileProtocolHandler".to_owned();
        return Some(("rundll32", vec![handler]));
    }
    let set = |name: &str| environment.var(name).is_some_and(|value| !value.is_empty());
    let screen = DISPLAY.into_iter().any(set) || set(BROWSER);
    screen.then(|| ("xdg-open", Vec::new()))
}

/// The page that leads to `address`, which holds only characters that HTML takes as they are.
fn page(address: &str) -> String {
    format!(
        "<!doctype html>\n<meta charset=\"utf-8\">\n<meta name=\"referrer\" content=\"no-referrer\">\n\
         <meta http-equiv=\"refresh\" content=\"0;url={address}\">\n<title>Mergus</title>\n\
         <a href=\"{address}\">Mergus</a>\n"
    )
}
