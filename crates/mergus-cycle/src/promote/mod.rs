//! `mergus promote <env> --to prod` (MG-REQ-1222 to MG-REQ-1225): the current manifest of an
//! environment that writes to the `prod` store becomes the current `prod` manifest by one
//! compare-and-swap of the `prod` pointer, without recomputing or copying data, when `prod`
//! did not move since that manifest was planned; the model and the data move together.

mod git;

use mergus_contracts::{Text, Told, displayed, text};
use std::path::Path;

use mergus_adapter_ducklake::{DuckLakeSession, Encrypted, Zone, resolve_location, zone_storage};
use mergus_catalog::{
    CatalogError, CatalogStore, DEFAULT_ROLLBACK_WINDOW, DocumentKind, ManifestId, Publication,
    readable_until, rfc3339, seal,
};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::{Clock, Database, FileSystem, Random, Timestamp};
use mergus_project::{Configuration, PROD};
use mergus_publish::{Previous, gold_lake, placed_today, prod_gold};

pub use git::{Git, on_branch, source_commit};

use crate::{CycleError, shares_prod_gold};

/// The code of a promotion from an environment that does not write to the `prod` store
/// (MG-REQ-1222.1).
pub const NOT_PROD_STORE: &str = "MG-1208";

/// The code of a promotion of a commit not on the promotion branch (MG-REQ-1225.2).
pub const NOT_ON_BRANCH: &str = "MG-1209";

/// The code of a promotion that lost the compare-and-swap of the `prod` pointer
/// (MG-REQ-1222.3).
pub const PROD_MOVED_AGAIN: &str = "MG-1210";

/// The code of an environment that never published (MG-REQ-1229).
pub const NEVER_PUBLISHED: &str = "MG-1206";

/// Why a promotion moved nothing.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PromoteError {
    /// The source is `prod`, or its gold is not `prod`'s (MG-REQ-1222.1).
    NotProdStore {
        /// The source environment.
        environment: String,
    },
    /// The source has no current manifest (MG-REQ-1229).
    NeverPublished {
        /// The source environment.
        environment: String,
    },
    /// The commit is absent, or not reachable from the promotion branch (MG-REQ-1225.2).
    NotOnBranch {
        /// The commit, `none` when there is none.
        commit: String,
        /// The promotion branch.
        branch: String,
    },
    /// The `prod` pointer moved before it could be swapped (MG-REQ-1222.3).
    ProdMoved {
        /// The manifest the pointer was expected to name, `none` when it named none.
        expected: String,
    },
    /// A pointer, a manifest or a document of the `prod` store cannot be read or written.
    Unreadable(Text),
}

impl PromoteError {
    /// The `MG-####` code of the error; `None` for a store that cannot be used, which the
    /// caller reports as its own.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::NotProdStore { .. } => Some(NOT_PROD_STORE),
            Self::NeverPublished { .. } => Some(NEVER_PUBLISHED),
            Self::NotOnBranch { .. } => Some(NOT_ON_BRANCH),
            Self::ProdMoved { .. } => Some(PROD_MOVED_AGAIN),
            Self::Unreadable(_) => None,
        }
    }
}

impl Told for PromoteError {
    fn text(&self) -> Text {
        match self {
            Self::NotProdStore { environment } => text!("cycle-not-prod-store", environment),
            Self::NeverPublished { environment } => {
                text!("cycle-promote-never-published", environment)
            }
            Self::NotOnBranch { commit, branch } => text!("cycle-not-on-branch", commit, branch),
            Self::ProdMoved { expected } => text!("cycle-prod-moved", expected),
            Self::Unreadable(detail) => text!("cycle-promote-unreadable", detail),
        }
    }
}

displayed!(PromoteError);

/// The project a promotion works on.
#[derive(Clone, Copy)]
pub struct PromoteProject<'a> {
    /// The project root.
    pub root: &'a Path,
    /// Its configuration, whatever environment is selected.
    pub configuration: &'a Configuration,
}

/// The source of a promotion: its current manifest and the current `prod` one.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    environment: String,
    manifest: MergusManifest,
    prod: Option<Previous>,
}

impl Source {
    /// The source environment.
    #[must_use]
    pub fn environment(&self) -> &str {
        &self.environment
    }

    /// Its current manifest.
    #[must_use]
    pub fn manifest(&self) -> &MergusManifest {
        &self.manifest
    }

    /// The `manifest_id` of the current `prod` manifest, `None` when `prod` never published.
    #[must_use]
    pub fn prod_id(&self) -> Option<&str> {
        self.prod.as_ref().map(|prod| prod.id().as_str())
    }

    /// When the current `prod` manifest was published, `None` when `prod` never published.
    #[must_use]
    pub fn prod_published_at(&self) -> Option<&str> {
        self.prod
            .as_ref()
            .map(|prod| prod.manifest().published_at.as_str())
    }

    /// Whether the promotion is instant: the `prod` pointer names the manifest the source
    /// was validated against, its `base_manifest_id` (MG-REQ-1222.2).
    #[must_use]
    pub fn instant(&self) -> bool {
        self.manifest.base_manifest_id.as_deref() == self.prod_id()
    }
}

/// What a promotion moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Promoted {
    /// The source manifest.
    pub source_manifest_id: String,
    /// The new `prod` manifest.
    pub manifest_id: String,
    /// The count of tables it points to.
    pub tables: usize,
}

/// The catalog of the `prod` store of `project`; `None` when `prod` has no local gold.
fn prod_store<'f>(
    files: &'f dyn FileSystem,
    project: PromoteProject<'_>,
) -> Option<CatalogStore<'f>> {
    let prod = project.configuration.for_environment(PROD).ok()?;
    let gold = zone_storage(&prod)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)?;
    Some(CatalogStore::local(
        files,
        &resolve_location(project.root, &gold.location),
    ))
}

/// Reads the source `environment` of a promotion: it must not be `prod` and its gold must be
/// `prod`'s (MG-REQ-1222.1), and it must have published (MG-REQ-1229).
///
/// # Errors
///
/// Fails with [`PromoteError::NotProdStore`], [`PromoteError::NeverPublished`], or
/// [`PromoteError::Unreadable`] when a pointer or a manifest cannot be read.
pub fn read_source(
    files: &dyn FileSystem,
    project: PromoteProject<'_>,
    environment: &str,
) -> Result<Source, PromoteError> {
    let not_prod_store = || PromoteError::NotProdStore {
        environment: environment.to_owned(),
    };
    if !shares_prod_gold(project.configuration, environment) {
        return Err(not_prod_store());
    }
    let store = prod_store(files, project).ok_or_else(not_prod_store)?;
    let read = |environment: &str| {
        Previous::read(&store, environment).map_err(|error| PromoteError::Unreadable(error.text()))
    };
    let source = read(environment)?.ok_or_else(|| PromoteError::NeverPublished {
        environment: environment.to_owned(),
    })?;
    Ok(Source {
        environment: environment.to_owned(),
        manifest: source.manifest().clone(),
        prod: read(PROD)?,
    })
}

/// Checks that `commit` is reachable from the promotion `branch` in the Git work tree of the
/// project at `root` (MG-REQ-1225).
///
/// # Errors
///
/// Fails with [`PromoteError::NotOnBranch`] when there is no commit, it is not reachable, the
/// project is outside a Git work tree, or there is no `git` program.
pub fn check_commit(
    git: Git<'_>,
    root: &Path,
    commit: Option<&str>,
    branch: &str,
) -> Result<(), PromoteError> {
    match commit {
        Some(commit) if on_branch(git, root, commit, branch) => Ok(()),
        _ => Err(PromoteError::NotOnBranch {
            commit: commit.unwrap_or("none").to_owned(),
            branch: branch.to_owned(),
        }),
    }
}

/// What a promotion writes through.
#[derive(Clone, Copy)]
pub struct PromotePorts<'a> {
    /// The files of the `prod` store.
    pub files: &'a dyn FileSystem,
    /// The clock of `published_at` and of the pointer lock.
    pub clock: &'a dyn Clock,
    /// The source of the new manifest identifier.
    pub random: &'a dyn Random,
    /// The DuckDB that makes the catalog of a gold that moved name its new place.
    pub database: Option<&'a dyn Database>,
}

/// The new `prod` manifest and who made it.
#[derive(Clone, Copy)]
pub struct Promotion<'a> {
    /// The command's run, the new manifest's `run_id`.
    pub run_id: &'a str,
    /// The Mergus version that makes it.
    pub mergus_version: &'a str,
}

/// The new `prod` manifest `id` of `source`, published at `now`, before it is sealed: the
/// source's members, with its own identity and chained to the current `prod` manifest
/// (MG-REQ-1223.1).
fn promoted_manifest(
    source: &Source,
    promotion: &Promotion<'_>,
    id: ManifestId,
    now: Timestamp,
) -> MergusManifest {
    MergusManifest {
        environment: PROD.to_owned(),
        manifest_id: id.as_str().to_owned(),
        previous_manifest_id: source.prod_id().map(str::to_owned),
        base_manifest_id: None,
        published_at: rfc3339(now),
        readable_until: rfc3339(readable_until(now, DEFAULT_ROLLBACK_WINDOW)),
        run_id: promotion.run_id.to_owned(),
        mergus_version: promotion.mergus_version.to_owned(),
        previous_hash: None,
        hash: String::new(),
        ..source.manifest.clone()
    }
}

/// `source` with the place the gold of `prod` has today, once the catalog of that gold names it
/// too when it moved since `source` was published (MG-REQ-0530.2, MG-REQ-0530.3).
fn placed(
    ports: PromotePorts<'_>,
    project: PromoteProject<'_>,
    source: &Source,
) -> Result<Source, PromoteError> {
    let mut placed = source.clone();
    let prod = project.configuration.for_environment(PROD).ok();
    let gold = prod.as_ref().and_then(|_| prod_gold(project.configuration));
    let Some(lake) = gold.and_then(|gold| gold_lake(project.root, &gold).ok()) else {
        return Ok(placed);
    };
    placed.manifest = placed_today(placed.manifest, &lake);
    if placed.manifest == source.manifest {
        return Ok(placed);
    }
    let unusable = |error: &dyn Told| PromoteError::Unreadable(error.text());
    let database = ports
        .database
        .ok_or_else(|| unusable(&CycleError::NoDatabase))?;
    if prod.is_some_and(|prod| prod.gold_encrypted()) {
        DuckLakeSession::open(&Encrypted(database), &lake)
    } else {
        DuckLakeSession::open(database, &lake)
    }
    .map_err(|error| unusable(&error))?;
    Ok(placed)
}

/// Promotes `source` instantly (MG-REQ-1223.1): the new `prod` manifest copies the source
/// manifest's catalogs, tables, documents, `model_hash` and `source_commit`, chains to the
/// current `prod` manifest, and the `prod` pointer moves to it by compare-and-swap against
/// the source's `base_manifest_id` (MG-REQ-1222.2). Nothing is recomputed or copied.
///
/// # Errors
///
/// Fails with [`PromoteError::ProdMoved`] when the `prod` pointer does not name the source's
/// base, or another writer moves it first, and with [`PromoteError::Unreadable`] when the
/// store cannot be used.
pub fn promote(
    ports: PromotePorts<'_>,
    project: PromoteProject<'_>,
    source: &Source,
    promotion: Promotion<'_>,
) -> Result<Promoted, PromoteError> {
    let moved = || PromoteError::ProdMoved {
        expected: source
            .manifest
            .base_manifest_id
            .clone()
            .unwrap_or_else(|| "none".to_owned()),
    };
    if !source.instant() {
        return Err(moved());
    }
    let source = &placed(ports, project, source)?;
    let unusable = |error: &dyn Told| PromoteError::Unreadable(error.text());
    let store = prod_store(ports.files, project)
        .ok_or_else(|| PromoteError::Unreadable(text!("cycle-prod-no-gold")))?;
    let now = ports.clock.now();
    let manifest = promoted_manifest(source, &promotion, ManifestId::draw(ports.random), now);
    let previous_hash = source
        .prod
        .as_ref()
        .map(|prod| prod.manifest().hash.as_str());
    let sealed = seal(manifest, previous_hash).map_err(|error| unusable(&error))?;
    let state = store
        .read_document(DocumentKind::State, &source.manifest.state_document_id)
        .map_err(|error| unusable(&error))?;
    let publication = Publication {
        schema: None,
        state: &state,
        manifest: &sealed,
        moved_at: now,
        clock: ports.clock,
    };
    match store.publish(&publication) {
        Ok(()) => Ok(Promoted {
            source_manifest_id: source.manifest.manifest_id.clone(),
            manifest_id: sealed.manifest_id().as_str().to_owned(),
            tables: source.manifest.tables.len(),
        }),
        Err(CatalogError::Conflict { .. }) => Err(moved()),
        Err(error) => Err(unusable(&error)),
    }
}
