//! The publisher lease of an environment (MG-REQ-0734): one run publishes to it at a time.
//! A command that moves a pointer takes the lease after its run lock and before it changes
//! anything, renews it every 30 seconds and once more before the pointer moves, and removes it
//! in its finalizer while it still holds the version it wrote last. The pointer's
//! compare-and-swap stays the guarantee; the lease avoids wasted work.

use mergus_contracts::{Text, Told, displayed, text};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::Duration;

use mergus_catalog::{CatalogError, CatalogStore, Lease, LeaseFound, LeaseVersion};
use mergus_ports::{Clock, FileSystem, MonotonicTime, Timestamp};

mod dead;
mod detached;
mod said;

pub use dead::live_for_reader;
use dead::{expired_and_unchanged, proven_dead};
pub use detached::Detached;
pub use said::{LEASES, forget_leases, is_leased, say_lease};

/// The code of a live lease held by another command (MG-REQ-0734.5).
pub const LEASE_HELD: &str = "MG-0713";
/// The code of a run that lost its lease (MG-REQ-0734.6).
pub const LEASE_LOST: &str = "MG-0714";

/// How long after its write a lease expires.
pub const LEASE_TERM: Duration = Duration::from_secs(120);
/// How often the holder renews it.
pub const RENEW_EVERY: Duration = Duration::from_secs(30);
/// How long a lease may go unrenewed before it is lost, and how long past its `expires_at` a
/// lease must stay unchanged to be dead.
pub const GRACE: Duration = Duration::from_secs(90);

/// Why a lease could not be taken or kept.
#[derive(Debug, thiserror::Error)]
pub enum LeaseError {
    /// Another command holds a live lease (MG-REQ-0734.5).
    Held {
        /// The environment.
        environment: String,
        /// The run that holds it.
        run_id: String,
        /// Its command.
        command: String,
        /// Its host.
        host: String,
        /// When it expires, RFC 3339 UTC.
        expires_at: String,
    },
    /// The run lost its lease; nothing was published (MG-REQ-0734.6).
    Lost {
        /// The environment.
        environment: String,
        /// The run.
        run_id: String,
    },
    /// Another command wrote the lease between its read and this write, and it was gone
    /// again when read back (MG-REQ-0734.5).
    Contended {
        /// The environment.
        environment: String,
    },
    /// The lease could not be read or written.
    Catalog(#[from] CatalogError),
}

impl LeaseError {
    /// The `MG-####` code of the error; `None` for a failure of the catalog.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Held { .. } | Self::Contended { .. } => Some(LEASE_HELD),
            Self::Lost { .. } => Some(LEASE_LOST),
            Self::Catalog(_) => None,
        }
    }
}

impl Told for LeaseError {
    fn text(&self) -> Text {
        match self {
            Self::Held {
                environment,
                run_id,
                command,
                host,
                expires_at,
            } => text!(
                "publish-held",
                command,
                run_id,
                host,
                environment,
                expires_at
            ),
            Self::Lost {
                environment,
                run_id,
            } => text!("publish-lost", run_id, environment),
            Self::Contended { environment } => text!("publish-contended", environment),
            Self::Catalog(error) => error.text(),
        }
    }
}

displayed!(LeaseError);

/// Who takes a lease.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taker {
    /// The run.
    pub run_id: String,
    /// Its command.
    pub command: String,
    /// This machine.
    pub host: String,
    /// The absolute project root.
    pub project: PathBuf,
    /// The work folder of that project, where the lock of a run is.
    pub work: PathBuf,
    /// This process.
    pub pid: u32,
}

/// The state of a held lease.
#[derive(Debug)]
struct Kept {
    version: LeaseVersion,
    acquired_at: Timestamp,
    renewed: MonotonicTime,
    lost: bool,
    released: bool,
}

/// A lease this command holds.
pub struct Held<'a> {
    catalog: CatalogStore<'a>,
    clock: &'a dyn Clock,
    environment: String,
    taker: Taker,
    kept: Mutex<Kept>,
}

/// Locks `mutex`, whether or not a holder panicked.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether the lock that another computer holds for a run is free where both see it
/// (MG-REQ-0540.4), so that the run ended; `false` when there is no such place.
pub type Ended<'a> = &'a dyn Fn(&str) -> bool;

/// Takes the lease of `environment` in `catalog` for `taker` (MG-REQ-0734.1, .4, .5). A lease
/// whose run `ended` elsewhere is dead.
///
/// # Errors
///
/// Fails with [`LeaseError::Held`] when a live lease of another command is there, and with
/// [`LeaseError::Catalog`] when the lease cannot be read or written.
pub fn acquire<'a>(
    catalog: CatalogStore<'a>,
    (files, ended): (&dyn FileSystem, Ended<'_>),
    clock: &'a dyn Clock,
    environment: &str,
    taker: Taker,
) -> Result<Held<'a>, LeaseError> {
    // A write refused while no lease is there raced another taker: try once more.
    for _ in 0..2 {
        if let Some((version, acquired_at)) =
            take(&catalog, (files, ended), clock, environment, &taker)?
        {
            return Ok(Held {
                catalog,
                clock,
                environment: environment.to_owned(),
                taker,
                kept: Mutex::new(Kept {
                    version,
                    acquired_at,
                    renewed: clock.monotonic(),
                    lost: false,
                    released: false,
                }),
            });
        }
    }
    Err(LeaseError::Contended {
        environment: environment.to_owned(),
    })
}

/// One attempt of [`acquire`]: the version written and when; `None` when the write was
/// refused and no lease is there.
fn take(
    catalog: &CatalogStore<'_>,
    (files, ended): (&dyn FileSystem, Ended<'_>),
    clock: &dyn Clock,
    environment: &str,
    taker: &Taker,
) -> Result<Option<(LeaseVersion, Timestamp)>, LeaseError> {
    let found = catalog.read_lease(clock, environment)?;
    let expected = match &found {
        LeaseFound::Absent => None,
        LeaseFound::Unreadable(version) => Some(version.clone()),
        LeaseFound::Held(lease, version) => {
            let dead = proven_dead(files, taker, lease)
                || ended(&lease.run_id)
                || expired_and_unchanged(catalog, clock, environment, lease, version)?;
            if !dead {
                return Err(held(environment, lease));
            }
            Some(version.clone())
        }
    };
    let now = clock.now();
    let lease = lease_of(taker, now, now);
    match catalog.write_lease(clock, environment, expected.as_ref(), &lease)? {
        Some(version) => Ok(Some((version, now))),
        None => match catalog.read_lease(clock, environment)? {
            LeaseFound::Held(lease, _) => Err(held(environment, &lease)),
            _ => Ok(None),
        },
    }
}

fn held(environment: &str, lease: &Lease) -> LeaseError {
    LeaseError::Held {
        environment: environment.to_owned(),
        run_id: lease.run_id.clone(),
        command: lease.command.clone(),
        host: lease.host.clone(),
        expires_at: mergus_catalog::rfc3339(lease.expires_at),
    }
}

/// The lease `taker` writes at `now`.
fn lease_of(taker: &Taker, acquired_at: Timestamp, now: Timestamp) -> Lease {
    let term = i128::try_from(LEASE_TERM.as_nanos()).unwrap_or(i128::MAX);
    Lease {
        run_id: taker.run_id.clone(),
        command: taker.command.clone(),
        host: taker.host.clone(),
        project: taker.project.display().to_string(),
        pid: taker.pid,
        acquired_at,
        expires_at: Timestamp::from_unix_nanos(now.unix_nanos().saturating_add(term)),
    }
}

impl Drop for Held<'_> {
    /// Releases a lease its command did not release, so no path leaves it behind.
    fn drop(&mut self) {
        // Nobody is left to report to; an unreleased lease expires (MG-REQ-0734.4).
        drop(self.release());
    }
}

/// What stage 6 asks of the lease of its run before the pointer moves.
pub trait PointerLease: Sync {
    /// Renews the lease immediately before the pointer moves (MG-REQ-0734.3).
    ///
    /// # Errors
    ///
    /// Fails with [`LeaseError::Lost`] when the lease is lost or cannot be renewed now.
    fn renew_before_move(&self) -> Result<(), LeaseError>;
}

impl PointerLease for Held<'_> {
    fn renew_before_move(&self) -> Result<(), LeaseError> {
        self.renew_once(true)
    }
}

impl Held<'_> {
    /// Renews the lease by a write conditional on the version written last
    /// (MG-REQ-0734.3). A refused write loses it, and so does any renewal 90 seconds or
    /// more after the last that succeeded; a failed write is tried again at the next.
    ///
    /// # Errors
    ///
    /// Fails with [`LeaseError::Lost`] once the lease is lost.
    pub fn renew(&self) -> Result<(), LeaseError> {
        self.renew_once(false)
    }

    fn renew_once(&self, strict: bool) -> Result<(), LeaseError> {
        let mut kept = lock(&self.kept);
        // A lease not renewed for 90 seconds is lost, whether or not a write would still
        // succeed: another command may count it dead by then (MG-REQ-0734.3, .4).
        let unrenewed = self
            .clock
            .monotonic()
            .elapsed()
            .saturating_sub(kept.renewed.elapsed());
        if kept.lost || unrenewed >= GRACE {
            kept.lost = true;
            return Err(self.lost());
        }
        let lease = lease_of(&self.taker, kept.acquired_at, self.clock.now());
        let written =
            self.catalog
                .write_lease(self.clock, &self.environment, Some(&kept.version), &lease);
        match written {
            Ok(Some(version)) => {
                kept.version = version;
                kept.renewed = self.clock.monotonic();
                Ok(())
            }
            Err(_) if !strict => Ok(()),
            Ok(None) | Err(_) => {
                kept.lost = true;
                Err(self.lost())
            }
        }
    }

    /// Removes the lease while it is still at the version this command wrote last
    /// (MG-REQ-0734.7). A held lease dropped without it is released on drop.
    ///
    /// # Errors
    ///
    /// Fails with [`LeaseError::Catalog`] when the lease cannot be read or removed.
    pub fn release(&self) -> Result<(), LeaseError> {
        let mut kept = lock(&self.kept);
        if kept.released {
            return Ok(());
        }
        kept.released = true;
        self.catalog
            .remove_lease(self.clock, &self.environment, &kept.version)?;
        Ok(())
    }

    /// Stops holding the lease without removing it, for a finalizer that removes it later
    /// with [`Detached::release`] (MG-REQ-1102.6): renewals end, and the lease is no longer
    /// removed on drop.
    #[must_use]
    pub fn detach(self) -> Detached {
        let mut kept = lock(&self.kept);
        kept.released = true;
        Detached {
            environment: self.environment.clone(),
            version: kept.version.clone(),
        }
    }

    /// Runs `body` while a thread renews the lease every 30 seconds; the renewals stop when
    /// `body` returns.
    pub fn renewing<R>(&self, body: impl FnOnce() -> R) -> R {
        let (stop, stopped) = mpsc::channel::<()>();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                while let Err(mpsc::RecvTimeoutError::Timeout) = stopped.recv_timeout(RENEW_EVERY) {
                    if self.renew().is_err() {
                        return;
                    }
                }
            });
            let result = body();
            drop(stop);
            result
        })
    }

    fn lost(&self) -> LeaseError {
        LeaseError::Lost {
            environment: self.environment.clone(),
            run_id: self.taker.run_id.clone(),
        }
    }
}
