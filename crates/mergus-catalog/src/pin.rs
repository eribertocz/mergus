//! The pin recipe of each table entry (MG-REQ-0249) and the one snapshot of each DuckLake
//! catalog (MG-REQ-0258).

use std::collections::BTreeMap;

use mergus_adapter::{PinRecipe, VersionRef};
use mergus_contracts::generated::mergus_manifest_v1::{
    Catalog, MergusManifest, Pin, PinKind, Table, TableLevel,
};
use mergus_contracts::{Text, Told, canonical_json, displayed, text};
use serde_json::{Map, Value, json};

/// The storage format and the `engine` of a DuckLake table and catalog.
const DUCKLAKE: &str = "ducklake";

/// The keys of a pin recipe, sorted (MG-REQ-0298).
const RECIPE_KEYS: [&str; 3] = ["format", "table", "version"];

/// Why a pin recipe or the catalogs of a manifest are refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PinError {
    /// The adapter's recipe is not the object of MG-REQ-0298 for a known format.
    Recipe {
        /// The recipe.
        recipe: String,
        /// What is wrong with it.
        reason: Text,
    },
    /// The table's pin has a kind that Mergus cannot read yet.
    Unreadable {
        /// The logical name of the table.
        table: String,
        /// Why.
        reason: Text,
    },
    /// The tables of one DuckLake catalog are not all pinned at its one snapshot, or the
    /// manifest's `catalogs[]` does not hold exactly one entry per DuckLake location
    /// (MG-REQ-0258.1, MG-REQ-0258.4).
    Catalog {
        /// The location of the catalog.
        location: String,
        /// What breaks it.
        reason: Text,
    },
}

impl Told for PinError {
    fn text(&self) -> Text {
        match self {
            Self::Recipe { recipe, reason } => text!("catalog-recipe", recipe, reason),
            Self::Unreadable { table, reason } => text!("catalog-unreadable", table, reason),
            Self::Catalog { location, reason } => text!("catalog-catalog", location, reason),
        }
    }
}

displayed!(PinError);

/// The pin of a table entry from the recipe its adapter returned (MG-REQ-0249,
/// MG-REQ-0253.2): a DuckLake recipe {`format`, `table`, `version`} becomes
/// {`kind`: `ducklake_snapshot`, `snapshot_id`: `version`}.
///
/// # Errors
///
/// Fails with [`PinError::Recipe`] when the recipe is not the canonical JSON of exactly
/// `format`, `table` and `version` (MG-REQ-0298), or its format is not `ducklake`.
pub fn pin(recipe: &PinRecipe) -> Result<Pin, PinError> {
    let (format, _, version) = parse_recipe(recipe)?;
    if format != DUCKLAKE {
        return Err(refused(recipe, text!("catalog-format-unknown", format)));
    }
    Ok(Pin {
        kind: PinKind::DucklakeSnapshot,
        snapshot_id: Some(version),
        version: None,
        files: None,
        table: None,
    })
}

/// One table of a manifest and how to read it pinned, from the manifest alone
/// (MG-REQ-0249).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedTable {
    /// The logical name of the table.
    pub name: String,
    /// Where its store is: the `location` of the entry.
    pub location: String,
    /// The physical table the store reads.
    pub table: String,
    /// The version it is read at.
    pub version: VersionRef,
}

impl PinnedTable {
    /// The recipe of the pinned read, as its adapter describes it (MG-REQ-0298).
    #[must_use]
    pub fn recipe(&self) -> PinRecipe {
        let recipe = json!({
            "format": DUCKLAKE,
            "table": self.table,
            "version": self.version.as_str(),
        });
        PinRecipe::new(canonical_json(&recipe))
    }
}

/// Returns how to read every table of `manifest` at its pin, from the manifest alone
/// (MG-REQ-0249), after checking its DuckLake catalogs (MG-REQ-0258).
///
/// # Errors
///
/// Fails with [`PinError::Unreadable`] for a table whose pin is not a DuckLake snapshot,
/// and with the errors of [`check_catalogs`].
pub fn pinned_tables(manifest: &MergusManifest) -> Result<Vec<PinnedTable>, PinError> {
    check_catalogs(manifest)?;
    manifest
        .tables
        .iter()
        .map(|table| {
            let unreadable = |reason: Text| PinError::Unreadable {
                table: table.name.clone(),
                reason: reason,
            };
            if !in_ducklake(table) {
                return Err(unreadable(text!("catalog-only-ducklake")));
            }
            let version = table
                .pin
                .snapshot_id
                .as_ref()
                .ok_or_else(|| unreadable(text!("catalog-no-snapshot")))?;
            Ok(PinnedTable {
                name: table.name.clone(),
                location: table.location.clone(),
                table: table.physical.clone(),
                version: VersionRef::new(version.clone()),
            })
        })
        .collect()
}

/// Returns the `catalogs[]` of a manifest whose entries are `tables`: one entry
/// {`ducklake`, `location`, `data_path`, `snapshot_id`} per distinct DuckLake `location`,
/// sorted by location, at the snapshot every table of that catalog is pinned at
/// (MG-REQ-0258.1, MG-REQ-0258.4). The `data_path` of a catalog is its entry in
/// `data_paths`, by location, and is absent when it has none (MG-REQ-0254.8).
///
/// # Errors
///
/// Fails with [`PinError::Catalog`] when two tables of one catalog are pinned at different
/// snapshots, a table has no pinned version, or its `data_token` is newer than the snapshot.
pub fn ducklake_catalogs(
    tables: &[Table],
    data_paths: &BTreeMap<String, String>,
) -> Result<Vec<Catalog>, PinError> {
    let mut snapshots: BTreeMap<&str, &str> = BTreeMap::new();
    for table in tables.iter().filter(|table| in_ducklake(table)) {
        let version = pinned_version(table)?;
        let snapshot = *snapshots.entry(&table.location).or_insert(version);
        check_table(table, snapshot)?;
    }
    Ok(snapshots
        .into_iter()
        .map(|(location, snapshot)| Catalog {
            engine: DUCKLAKE.to_owned(),
            location: location.to_owned(),
            data_path: data_paths.get(location).cloned(),
            snapshot_id: snapshot.to_owned(),
        })
        .collect())
}

/// Checks that the `catalogs[]` of `manifest` has exactly one entry per distinct DuckLake
/// `location` of its tables, and that every table of a catalog is pinned at its
/// `snapshot_id` with a `data_token` never newer (MG-REQ-0258.1, MG-REQ-0258.4).
///
/// # Errors
///
/// Fails with [`PinError::Catalog`] naming the first catalog that breaks the rule.
pub fn check_catalogs(manifest: &MergusManifest) -> Result<(), PinError> {
    let mut catalogs: BTreeMap<&str, &str> = BTreeMap::new();
    for catalog in &manifest.catalogs {
        let location = catalog.location.as_str();
        if catalog.engine != DUCKLAKE {
            return Err(catalog_error(location, text!("catalog-other-engine")));
        }
        if catalogs.insert(location, &catalog.snapshot_id).is_some() {
            return Err(catalog_error(location, text!("catalog-listed-twice")));
        }
    }
    let ducklake = manifest.tables.iter().filter(|table| in_ducklake(table));
    for table in ducklake.clone() {
        let snapshot = catalogs
            .get(table.location.as_str())
            .ok_or_else(|| catalog_error(&table.location, text!("catalog-not-listed")))?;
        check_table(table, snapshot)?;
    }
    if let Some(location) = catalogs
        .keys()
        .find(|location| !ducklake.clone().any(|table| table.location == **location))
    {
        return Err(catalog_error(location, text!("catalog-no-table")));
    }
    Ok(())
}

/// Checks that `table` is pinned at `snapshot` and that its `data_token` is not newer.
fn check_table(table: &Table, snapshot: &str) -> Result<(), PinError> {
    let version = pinned_version(table)?;
    if version != snapshot {
        let reason = text!(
            "catalog-pinned-elsewhere",
            table = &table.name,
            version,
            snapshot
        );
        return Err(catalog_error(&table.location, reason));
    }
    let versioned = matches!(
        table.level,
        TableLevel::A | TableLevel::AExt | TableLevel::B
    );
    if let (true, Some(token)) = (versioned, table.data_token.as_deref())
        && !not_newer(token, snapshot)
    {
        let reason = text!("catalog-token-newer", token, token2 = &table.name, snapshot);
        return Err(catalog_error(&table.location, reason));
    }
    Ok(())
}

/// Whether `table` is read from a DuckLake catalog: its pin is a DuckLake snapshot, gold and
/// `connect` tables alike (MG-REQ-0258.1).
fn in_ducklake(table: &Table) -> bool {
    table.pin.kind == PinKind::DucklakeSnapshot
}

/// The snapshot a DuckLake table's pin reads.
fn pinned_version(table: &Table) -> Result<&str, PinError> {
    table.pin.snapshot_id.as_deref().ok_or_else(|| {
        let reason = text!("catalog-not-pinned", table = &table.name);
        catalog_error(&table.location, reason)
    })
}

/// Whether the decimal version `token` is not greater than the decimal version `snapshot`.
fn not_newer(token: &str, snapshot: &str) -> bool {
    let digits = |text: &str| text.trim_start_matches('0').len();
    (digits(token), token.trim_start_matches('0'))
        <= (digits(snapshot), snapshot.trim_start_matches('0'))
}

/// Parses a recipe into its format, table and version.
fn parse_recipe(recipe: &PinRecipe) -> Result<(String, String, String), PinError> {
    let text = recipe.as_str();
    let value: Value = serde_json::from_str(text)
        .map_err(|error| refused(recipe, text!("catalog-pin-not-json", error)))?;
    if canonical_json(&value) != text {
        return Err(refused(recipe, text!("catalog-pin-not-canonical")));
    }
    let members: &Map<String, Value> = value
        .as_object()
        .ok_or_else(|| refused(recipe, text!("catalog-pin-not-an-object")))?;
    if !members.keys().map(String::as_str).eq(RECIPE_KEYS) {
        return Err(refused(recipe, text!("catalog-pin-keys")));
    }
    let string = |key: &str| {
        members
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| refused(recipe, text!("catalog-pin-not-a-string", key)))
    };
    let version = string("version")?;
    if version.is_empty() || !version.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(refused(recipe, text!("catalog-pin-version")));
    }
    Ok((string("format")?, string("table")?, version))
}

fn refused(recipe: &PinRecipe, reason: Text) -> PinError {
    PinError::Recipe {
        recipe: recipe.as_str().to_owned(),
        reason: reason,
    }
}

fn catalog_error(location: &str, reason: Text) -> PinError {
    PinError::Catalog {
        location: location.to_owned(),
        reason: reason,
    }
}
