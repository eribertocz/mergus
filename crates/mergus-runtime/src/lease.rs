//! The publisher lease of an environment (MG-REQ-0734): one run publishes to it at a time.
//! A command that moves a pointer takes the lease after its run lock and before it changes
//! anything, renews it every 30 seconds and once more before the pointer moves, and removes it
//! in its finalizer while it still holds the version it wrote last. The pointer's
//! compare-and-swap stays the guarantee; the lease avoids wasted work.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::Duration;

use mergus_catalog::{CatalogError, CatalogStore, Lease, LeaseFound, LeaseVersion};
use mergus_ports::{Clock, FileSystem, MonotonicTime, Timestamp};

use crate::run::scratch_dir;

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
    #[error(
        "`{command}` run {run_id} on `{host}` holds the publisher lease of `{environment}` \
         until {expires_at}; nothing was changed, try again once it ends"
    )]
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
    #[error(
        "run {run_id} lost the publisher lease of `{environment}`; nothing was published, \
         run it again"
    )]
    Lost {
        /// The environment.
        environment: String,
        /// The run.
        run_id: String,
    },
    /// The lease could not be read or written.
    #[error(transparent)]
    Catalog(#[from] CatalogError),
}

impl LeaseError {
    /// The `MG-####` code of the error; `None` for a failure of the catalog.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Held { .. } => Some(LEASE_HELD),
            Self::Lost { .. } => Some(LEASE_LOST),
            Self::Catalog(_) => None,
        }
    }
}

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

/// Whether the lease `lease` is dead by the first test of MG-REQ-0734.4: it was taken on this
/// machine for this project, and the run lock of its run exists and can be taken.
fn proven_dead(files: &dyn FileSystem, taker: &Taker, lease: &Lease) -> bool {
    if lease.host != taker.host || Path::new(&lease.project) != taker.project {
        return false;
    }
    let lock = scratch_dir(&taker.project, &lease.run_id).with_extension("lock");
    matches!(files.lock_existing(&lock), Ok(Some(_)))
}

/// Whether a reader that does not take the lease counts `found` live (MG-REQ-0734.4): unless
/// the first test proves it dead, or its `expires_at` is more than 90 seconds past by `now`.
#[must_use]
pub fn live_for_reader(
    files: &dyn FileSystem,
    reader: &Taker,
    found: &LeaseFound,
    now: Timestamp,
) -> Option<Lease> {
    let LeaseFound::Held(lease, _) = found else {
        return None;
    };
    let grace = i128::try_from(GRACE.as_nanos()).unwrap_or(i128::MAX);
    let stale = now.unix_nanos() > lease.expires_at.unix_nanos().saturating_add(grace);
    (!stale && !proven_dead(files, reader, lease)).then(|| lease.clone())
}

/// Takes the lease of `environment` in `catalog` for `taker` (MG-REQ-0734.1, .4, .5).
///
/// # Errors
///
/// Fails with [`LeaseError::Held`] when a live lease of another command is there, and with
/// [`LeaseError::Catalog`] when the lease cannot be read or written.
pub fn acquire<'a>(
    catalog: CatalogStore<'a>,
    files: &dyn FileSystem,
    clock: &'a dyn Clock,
    environment: &str,
    taker: Taker,
) -> Result<Held<'a>, LeaseError> {
    let found = catalog.read_lease(clock, environment)?;
    let expected = match &found {
        LeaseFound::Absent => None,
        LeaseFound::Unreadable(version) => Some(version.clone()),
        LeaseFound::Held(lease, version) => {
            let dead = proven_dead(files, &taker, lease)
                || expired_and_unchanged(&catalog, clock, environment, lease, version)?;
            if !dead {
                return Err(held(environment, lease));
            }
            Some(version.clone())
        }
    };
    let now = clock.now();
    let lease = lease_of(&taker, now, now);
    match catalog.write_lease(clock, environment, expected.as_ref(), &lease)? {
        Some(version) => Ok(Held {
            catalog,
            clock,
            environment: environment.to_owned(),
            taker,
            kept: Mutex::new(Kept {
                version,
                acquired_at: now,
                renewed: clock.monotonic(),
                lost: false,
                released: false,
            }),
        }),
        None => match catalog.read_lease(clock, environment)? {
            LeaseFound::Held(lease, _) => Err(held(environment, &lease)),
            _ => Err(LeaseError::Lost {
                environment: environment.to_owned(),
                run_id: taker.run_id,
            }),
        },
    }
}

/// The second test of MG-REQ-0734.4: `lease` is past its `expires_at` by this clock, and still
/// at `version` 90 seconds later.
fn expired_and_unchanged(
    catalog: &CatalogStore<'_>,
    clock: &dyn Clock,
    environment: &str,
    lease: &Lease,
    version: &LeaseVersion,
) -> Result<bool, LeaseError> {
    if clock.now() <= lease.expires_at {
        return Ok(false);
    }
    clock.sleep(GRACE);
    Ok(match catalog.read_lease(clock, environment)? {
        LeaseFound::Held(_, again) | LeaseFound::Unreadable(again) => &again == version,
        LeaseFound::Absent => false,
    })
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

/// The catalog of the gold at `location` of the project at `root`, where the lease of each
/// environment lies.
#[must_use]
pub fn gold_catalog<'a>(
    files: &'a dyn FileSystem,
    root: &Path,
    location: &str,
) -> CatalogStore<'a> {
    CatalogStore::local(files, &crate::stage6::resolve(root, location))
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
    /// (MG-REQ-0734.3). A refused write loses it; a failed one loses it once no renewal
    /// succeeded for 90 seconds.
    ///
    /// # Errors
    ///
    /// Fails with [`LeaseError::Lost`] once the lease is lost.
    pub fn renew(&self) -> Result<(), LeaseError> {
        self.renew_once(false)
    }

    fn renew_once(&self, strict: bool) -> Result<(), LeaseError> {
        let mut kept = lock(&self.kept);
        if kept.lost {
            return Err(self.lost());
        }
        let lease = lease_of(&self.taker, kept.acquired_at, self.clock.now());
        let written =
            self.catalog
                .write_lease(self.clock, &self.environment, Some(&kept.version), &lease);
        let unrenewed = self
            .clock
            .monotonic()
            .elapsed()
            .saturating_sub(kept.renewed.elapsed());
        match written {
            Ok(Some(version)) => {
                kept.version = version;
                kept.renewed = self.clock.monotonic();
                Ok(())
            }
            Err(_) if !strict && unrenewed < GRACE => Ok(()),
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
