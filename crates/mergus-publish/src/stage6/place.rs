//! Where stage 6 reads each gold table: in the gold it publishes to, at the version it
//! publishes, or, for an entry copied from the `prod` manifest of another gold, in the gold of
//! `prod` at the pin of the entry (MG-REQ-1202.1, MG-REQ-0234.3).

use mergus_contracts::{Text, Told, text};
use std::collections::BTreeSet;

use mergus_adapter::VersionRef;
use mergus_adapter_ducklake::{
    DuckLakeSession, STORE, SqlCatalog, manifest_location, qualified_table,
};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_ports::{DuckLakeAccess, DuckLakeCatalog, SqlText, SqlValue, sql};
use mergus_project::ReadProject;

use super::documents::gold_columns;
use super::gold::placed_today;
use super::tables::{PlanTable, Start};
use super::{Stores, failed};
use crate::freshness::published_names;
use crate::{PROD_UNREADABLE, PinnedTable, ProdUnreadable, PublicationStep, PublishError};

/// The name the gold of `prod` is attached as, when it is not the one published to.
pub(super) const PROD_ALIAS: &str = "mergus_prod_gold";

/// Where the rows of a table are, quoted, when the publication wrote them and did not commit them
/// yet.
pub(super) type Staged<'s> = &'s dyn Fn(&str) -> Option<SqlText>;

/// Where one gold table is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place<'t> {
    /// The catalog its table is in.
    pub(super) alias: &'static str,
    /// Its table there.
    pub(super) physical: &'t str,
    /// The snapshot of the gold of `prod` it is read at; `None` in the gold published to.
    pin: Option<&'t str>,
}

impl<'t> Place<'t> {
    /// The table `physical` of the gold published to.
    pub(super) fn own(physical: &'t str) -> Self {
        Self {
            alias: STORE,
            physical,
            pin: None,
        }
    }

    /// The table of `entry` in the gold of `prod`.
    pub(super) fn of_prod(entry: &'t Table) -> Self {
        Self {
            alias: PROD_ALIAS,
            physical: &entry.physical,
            pin: entry.pin.snapshot_id.as_deref(),
        }
    }

    /// The version it is read at by a publication of `version`.
    pub(super) fn at(&self, version: &VersionRef) -> VersionRef {
        self.pinned().unwrap_or_else(|| version.clone())
    }

    /// The version its entry pins; `None` in the gold published to.
    pub(super) fn pinned(&self) -> Option<VersionRef> {
        self.pin.map(VersionRef::new)
    }

    /// Its table, quoted, as a query names it.
    pub(super) fn relation(&self) -> SqlText {
        qualified_table(self.alias, self.physical)
    }

    /// How a session reads it by the logical `name`, in a publication of `version`, given where
    /// the rows `staged` are.
    pub(super) fn table(
        &self,
        name: &str,
        version: &VersionRef,
        staged: Staged<'_>,
    ) -> PinnedTable {
        PinnedTable {
            name: name.to_owned(),
            table: self.physical.to_owned(),
            version: self.at(version),
            staged: self.pin.is_none().then(|| staged(self.physical)).flatten(),
        }
    }

    /// What a query reads it from, with the values to bind: at its pin, else at `version`, whose
    /// rows are those `staged` when it is the one that the publication is about to commit
    /// (MG-REQ-0906.1); as it is now without a version.
    ///
    /// # Errors
    ///
    /// Fails, with a message, when the version is not a snapshot.
    pub(super) fn source(
        &self,
        version: Option<&VersionRef>,
        staged: Staged<'_>,
    ) -> Result<(SqlText, Vec<SqlValue>), Text> {
        let table = self.relation();
        let Some(version) = self.pinned().or_else(|| version.cloned()) else {
            return Ok((table, Vec::new()));
        };
        if version.is_next() {
            return Ok((staged(self.physical).unwrap_or(table), Vec::new()));
        }
        let snapshot: i64 = version
            .as_str()
            .parse()
            .map_err(|_| text!("publish-not-a-snapshot", version = version.as_str()))?;
        let at = sql!("{table} AT (VERSION => ?)", table);
        Ok((at, vec![SqlValue::Integer(snapshot)]))
    }
}

/// The gold of `prod`, when the run publishes to another one.
pub(super) struct ProdGold {
    /// The store of `prod`, whose name a failure to read it gives, attached as
    /// [`PROD_ALIAS`].
    store: SqlCatalog,
}

impl ProdGold {
    /// The gold of `prod` that a run which publishes in `stores` copies the entries of the
    /// manifest `prod` from; `None` when it copies none, or publishes in that store.
    pub(super) fn of(prod: Option<&MergusManifest>, stores: &Stores) -> Option<Self> {
        prod?;
        let mut store = stores.prod.clone()?;
        PROD_ALIAS.clone_into(&mut store.catalog.alias);
        Some(Self { store })
    }

    /// The catalog of its store.
    pub(super) fn catalog(&self) -> &DuckLakeCatalog {
        &self.store.catalog
    }

    /// Its location in a manifest (MG-REQ-0254.8).
    pub(super) fn at(&self) -> String {
        manifest_location(&self.store.catalog)
    }

    /// The manifest `prod`, whose tables are all in this gold, with the place it has today
    /// (MG-REQ-0530.2).
    pub(super) fn placed(&self, prod: &MergusManifest) -> MergusManifest {
        placed_today(prod.clone(), &self.store.catalog)
    }

    /// `previous`, the current manifest of the environment that publishes to `own`, with the
    /// place each gold has today: its tables are in `own` or, copied from the manifest `prod` or
    /// an earlier one, in this gold (MG-REQ-0530.2).
    pub(super) fn place_both(
        &self,
        previous: &mut MergusManifest,
        prod: Option<&MergusManifest>,
        own: &DuckLakeCatalog,
    ) {
        let (here, own) = (self.at(), manifest_location(own));
        let named = |location: &str| {
            let mut tables = prod.into_iter().flat_map(|prod| &prod.tables);
            location == here || tables.any(|table| table.location == location)
        };
        for table in &mut previous.tables {
            let at = table.location.as_str();
            // Both moved together, and `prod` published since: the folders they are in tell which
            // one an old place was.
            let copied = at != own && (named(at) || shared_end(at, &here) > shared_end(at, &own));
            table.location.clone_from(if copied { &here } else { &own });
        }
    }

    /// Whether the table of `entry` is in this gold.
    pub(super) fn holds(&self, entry: &Table) -> bool {
        entry.location == self.at()
    }

    /// Attaches it on `session`, read-only: only `prod` writes to it. Then finds each table of `places` that is in it at its pin.
    ///
    /// # Errors
    ///
    /// Fails with `MG-1203` when it, or one of the tables, cannot be read (MG-REQ-1203.3).
    pub(super) fn attach<'t>(
        &self,
        session: &DuckLakeSession,
        places: impl Iterator<Item = Place<'t>>,
    ) -> Result<(), PublishError> {
        let unreadable = |reason: Text| {
            let location = self.store.name.clone();
            let message = ProdUnreadable { location, reason }.text();
            failed(PublicationStep::Tests, "gold", PROD_UNREADABLE, message)
        };
        let access = DuckLakeAccess {
            read_only: true,
            snapshot: None,
        };
        let mut connection = session.connection();
        connection
            .attach_ducklake(&self.store.catalog, &access)
            .map_err(|error| unreadable(error.text()))?;
        for place in places.filter(|place| place.alias == PROD_ALIAS) {
            gold_columns(connection.as_mut(), place, None, &|_| None).map_err(unreadable)?;
        }
        Ok(())
    }
}

/// How many of the last parts of the paths `one` and `other` are the same.
fn shared_end(one: &str, other: &str) -> usize {
    let parts = |path: &str| {
        let parts = path.rsplit(['/', '\\']).map(str::to_owned);
        parts.collect::<Vec<_>>()
    };
    let (one, other) = (parts(one), parts(other));
    one.iter().zip(&other).take_while(|(a, b)| a == b).count()
}

/// The tables of the current manifest that `planned`, the models of the plan, leaves out and
/// that were copied from the `prod` manifest of another gold: each is the `prod` entry of now,
/// as the manifest pins that gold at one snapshot (MG-REQ-0258.4), and one `prod` no longer has
/// leaves the publication.
pub(super) fn left_out(
    read: &ReadProject,
    planned: &[PlanTable],
    ((previous, prod), _, gold): Start<'_>,
) -> Vec<PlanTable> {
    let (Some(previous), Some(prod), Some(gold)) = (previous, prod, gold) else {
        return Vec::new();
    };
    let held = |name: &str| {
        let mut tables = previous.tables.iter();
        tables.any(|table| table.name == name && gold.holds(table))
    };
    published_names(read)
        .into_iter()
        .filter(|name| held(name) && !planned.iter().any(|table| table.name == *name))
        .filter_map(|name| {
            let entry = prod.tables.iter().find(|table| table.name == name)?;
            Some(PlanTable {
                model: name.to_owned(),
                name: name.to_owned(),
                physical: entry.physical.clone(),
                definition: entry.definition.clone()?,
                fingerprint: entry.fingerprint.clone()?,
                rows: None,
                previous: Some(entry.clone()),
                copied: true,
                reused: false,
                elsewhere: true,
            })
        })
        .collect()
}

/// The names of `planned` that are in `gold`, the one of `prod`, when `before`, the tables of the
/// current manifest, reads them in the gold published to, and the reverse.
pub(super) fn crossed(
    planned: &[PlanTable],
    before: &[Table],
    gold: Option<&ProdGold>,
) -> BTreeSet<String> {
    let was = |name: &str| {
        let mut before = before.iter();
        before.any(|table| table.name == name && gold.is_some_and(|gold| gold.holds(table)))
    };
    let crossed = planned.iter().filter(|it| it.elsewhere != was(&it.name));
    crossed.map(|table| table.name.clone()).collect()
}

#[cfg(test)]
mod tests;
