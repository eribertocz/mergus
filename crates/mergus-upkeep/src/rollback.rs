//! `mergus rollback <env>` (MG-REQ-1226): the pointer of an environment moves back, by
//! compare-and-swap, to the first earlier manifest that was never withdrawn, once the current
//! manifest is marked withdrawn. Data is not touched: the next incremental run fills what
//! arrived in between.

use mergus_contracts::{Text, Told, displayed, text};
use std::path::Path;

use mergus_adapter_ducklake::{Profile, Zone, resolve_location, zone_storage};
use mergus_catalog::{CatalogError, CatalogStore, ManifestId, Rollback, parse_rfc3339};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::{Clock, FileSystem, Timestamp};
use mergus_project::Configuration;
use mergus_publish::Previous;

/// The code of an environment without a current manifest (MG-REQ-1229).
const NEVER_PUBLISHED: &str = "MG-1206";

/// The code of an environment with no earlier manifest that was never withdrawn
/// (MG-REQ-1226.1).
pub const NO_PREVIOUS_MANIFEST: &str = "MG-1211";

/// The code of a previous manifest whose `readable_until` has passed (MG-REQ-1226.2).
pub const PREVIOUS_EXPIRED: &str = "MG-1212";

/// The code of a rollback whose pointer moved before it could be swapped (MG-REQ-1226.3).
pub const ROLLBACK_MOVED: &str = "MG-1213";

/// The `reason` of the withdrawn marker a rollback writes (MG-REQ-1226.3).
const REASON: &str = "rollback";

/// Why a rollback moved nothing.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RollbackError {
    /// The environment has no current manifest (MG-REQ-1229).
    NeverPublished {
        /// The environment.
        environment: String,
    },
    /// No manifest before the current one is free of a withdrawn marker (MG-REQ-1226.1).
    NoPrevious {
        /// The environment.
        environment: String,
        /// Its current manifest.
        current: String,
    },
    /// The previous manifest is outside the rollback window (MG-REQ-1226.2).
    Expired {
        /// The previous manifest.
        manifest_id: String,
        /// Its `readable_until`.
        readable_until: String,
    },
    /// The pointer moved before it could be swapped (MG-REQ-1226.3).
    Moved {
        /// The environment.
        environment: String,
        /// The manifest the pointer was expected to name.
        expected: String,
    },
    /// The gold, a pointer, a manifest or a marker cannot be read or written.
    Unreadable {
        /// The environment.
        environment: String,
        /// Why.
        reason: Text,
    },
}

impl RollbackError {
    /// The `MG-####` code of the error; `None` for a store that cannot be used, which the
    /// caller reports as its own.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::NeverPublished { .. } => Some(NEVER_PUBLISHED),
            Self::NoPrevious { .. } => Some(NO_PREVIOUS_MANIFEST),
            Self::Expired { .. } => Some(PREVIOUS_EXPIRED),
            Self::Moved { .. } => Some(ROLLBACK_MOVED),
            Self::Unreadable { .. } => None,
        }
    }
}

impl Told for RollbackError {
    fn text(&self) -> Text {
        match self {
            Self::NeverPublished { environment } => text!("upkeep-never-published", environment),
            Self::NoPrevious {
                environment,
                current,
            } => text!("upkeep-no-previous", environment, current),
            Self::Expired {
                manifest_id,
                readable_until,
            } => text!("upkeep-expired", manifest_id, readable_until),
            Self::Moved {
                environment,
                expected,
            } => text!("upkeep-moved", environment, expected),
            Self::Unreadable {
                environment,
                reason,
            } => text!("upkeep-chain-unreadable", environment, reason),
        }
    }
}

displayed!(RollbackError);

/// What a rollback withdraws and where it moves the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct RollbackPlan {
    environment: String,
    current: ManifestId,
    /// When the current manifest was published.
    current_published_at: String,
    target: ManifestId,
    manifest: MergusManifest,
}

impl RollbackPlan {
    /// The environment rolled back.
    #[must_use]
    pub fn environment(&self) -> &str {
        &self.environment
    }

    /// The current manifest, which the rollback withdraws.
    #[must_use]
    pub fn withdrawn_manifest_id(&self) -> &str {
        self.current.as_str()
    }

    /// When the current manifest, which the rollback withdraws, was published.
    #[must_use]
    pub fn withdrawn_published_at(&self) -> &str {
        &self.current_published_at
    }

    /// The previous manifest, which the pointer moves to.
    #[must_use]
    pub fn manifest_id(&self) -> &str {
        self.target.as_str()
    }

    /// When the previous manifest was published.
    #[must_use]
    pub fn published_at(&self) -> &str {
        &self.manifest.published_at
    }
}

/// The catalog of the gold of `environment`, its relative location resolved against `root`.
fn gold_store<'f>(
    files: &'f dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
    environment: &str,
) -> Result<CatalogStore<'f>, RollbackError> {
    let never = || RollbackError::NeverPublished {
        environment: environment.to_owned(),
    };
    let gold = zone_storage(configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
        .ok_or_else(never)?;
    if gold.profile == Profile::Cloud {
        return Err(unreadable(environment, text!("upkeep-cloud-gold")));
    }
    Ok(CatalogStore::local(
        files,
        &resolve_location(root, &gold.location),
    ))
}

/// A store that cannot be used.
fn unreadable(environment: &str, reason: Text) -> RollbackError {
    RollbackError::Unreadable {
        environment: environment.to_owned(),
        reason,
    }
}

/// Finds the rollback of `environment`, whose gold `configuration` declares, at `now`: its
/// current manifest (MG-REQ-1229), the first manifest before it, following
/// `previous_manifest_id`, that has no withdrawn marker (MG-REQ-1226.1), whose
/// `readable_until` has not passed (MG-REQ-1226.2). Nothing is written.
///
/// # Errors
///
/// Fails with [`RollbackError::NeverPublished`], [`RollbackError::NoPrevious`],
/// [`RollbackError::Expired`], or [`RollbackError::Unreadable`] when the store cannot be read.
pub fn find_rollback(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
    environment: &str,
    now: Timestamp,
) -> Result<RollbackPlan, RollbackError> {
    let store = gold_store(files, root, configuration, environment)?;
    let failed = |error: Text| unreadable(environment, error);
    let current = Previous::read(&store, environment)
        .map_err(|error| failed(error.text()))?
        .ok_or_else(|| RollbackError::NeverPublished {
            environment: environment.to_owned(),
        })?;
    let (target, manifest) =
        previous(&store, environment, current.manifest())?.ok_or_else(|| {
            RollbackError::NoPrevious {
                environment: environment.to_owned(),
                current: current.id().as_str().to_owned(),
            }
        })?;
    let readable = parse_rfc3339(&manifest.readable_until);
    if readable.is_none_or(|until| until <= now) {
        return Err(RollbackError::Expired {
            manifest_id: target.as_str().to_owned(),
            readable_until: manifest.readable_until,
        });
    }
    Ok(RollbackPlan {
        environment: environment.to_owned(),
        current: current.id().clone(),
        current_published_at: current.manifest().published_at.clone(),
        target,
        manifest,
    })
}

/// The first manifest before `current`, following `previous_manifest_id`, that has no
/// withdrawn marker in `environment`; `None` when there is none. A chain that comes back to a
/// manifest it met names none.
fn previous(
    store: &CatalogStore<'_>,
    environment: &str,
    current: &MergusManifest,
) -> Result<Option<(ManifestId, MergusManifest)>, RollbackError> {
    let failed = |error: Text| unreadable(environment, error);
    let mut seen = std::collections::BTreeSet::new();
    let mut next = current.previous_manifest_id.clone();
    while let Some(text) = next.take() {
        let id =
            ManifestId::parse(&text).ok_or_else(|| failed(text!("upkeep-not-a-manifest", text)))?;
        if !seen.insert(id.clone()) {
            return Ok(None);
        }
        let bytes = store
            .read_manifest(&id)
            .map_err(|error| failed(error.text()))?;
        let manifest: MergusManifest = serde_json::from_slice(&bytes)
            .map_err(|error| failed(Text::verbatim(error.to_string())))?;
        let withdrawal = store
            .withdrawal(environment, &id)
            .map_err(|error| failed(error.text()))?;
        if withdrawal.is_none() {
            return Ok(Some((id, manifest)));
        }
        next = manifest.previous_manifest_id;
    }
    Ok(None)
}

/// Rolls `plan` back at `now` (MG-REQ-1226.3): writes the withdrawn marker of the current
/// manifest, with `replaced_by` the previous one and `reason` `rollback`, then moves the
/// pointer to the previous manifest by compare-and-swap against the current one. No manifest
/// and no data is changed.
///
/// # Errors
///
/// Fails with [`RollbackError::Moved`] when the pointer no longer names the current manifest,
/// and with [`RollbackError::Unreadable`] when the store cannot be used.
pub fn roll_back(
    files: &dyn FileSystem,
    clock: &dyn Clock,
    (root, configuration): (&Path, &Configuration),
    plan: &RollbackPlan,
) -> Result<(), RollbackError> {
    let environment = plan.environment.as_str();
    let store = gold_store(files, root, configuration, environment)?;
    let withdrawn = [plan.current.clone()];
    let rollback = Rollback {
        environment,
        current: &plan.current,
        target: &plan.target,
        withdrawn: &withdrawn,
        reason: REASON,
        at: clock.now(),
        clock,
    };
    match store.roll_back(&rollback) {
        Ok(()) => Ok(()),
        Err(CatalogError::Conflict { .. }) => Err(RollbackError::Moved {
            environment: environment.to_owned(),
            expected: plan.current.as_str().to_owned(),
        }),
        Err(error) => Err(unreadable(environment, Text::verbatim(error.to_string()))),
    }
}
