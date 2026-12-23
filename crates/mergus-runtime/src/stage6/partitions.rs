//! The `partitions` of a gold relation whose model has `partition_by` (MG-REQ-0218.3): its
//! column, its grain, and every period with rows with its token (MG-REQ-0213).

use std::collections::BTreeSet;

use arrow::array::{Array, AsArray};
use arrow::datatypes::Int64Type;
use mergus_adapter::VersionRef;
use mergus_catalog::{Grain, Partitioning, PeriodRows, PeriodVersion, period_tokens};
use mergus_ports::{DatabaseConnection, SqlText, SqlValue, quote_identifier, quote_qualified, sql};
use mergus_project::{Effective, PartitionBy};
use serde_json::Value;

use super::documents;
use super::gold::GOLD_ALIAS;
use crate::ReadProject;

/// The `partition_by` of the model `model` of `read`: its column and its grain.
pub(super) fn partition_by(read: &ReadProject, model: &str) -> Option<(String, Grain)> {
    let options = &read
        .models
        .iter()
        .find(|candidate| candidate.options.name == model)?
        .options;
    let Some(Effective::Single(setting)) = options.options.get("partition_by") else {
        return None;
    };
    let Value::String(text) = &setting.value else {
        return None;
    };
    let by = PartitionBy::parse(text)?;
    let grain = Grain::named(&by.grain)?;
    Some((by.column, grain))
}

/// One gold table, partitioned by `column` at `grain`.
pub(super) struct Partitioned<'a> {
    /// Its table in the gold catalog.
    pub(super) physical: &'a str,
    /// The partition column.
    pub(super) column: &'a str,
    /// The grain of its periods.
    pub(super) grain: Grain,
    /// The token a period gets when this publication wrote it: the table's `data_token`.
    pub(super) token: &'a str,
    /// Whether this publication wrote the table: every period it holds then changed.
    pub(super) written: bool,
    /// Its period tokens in the previous `catalog_state`.
    pub(super) previous: &'a [PeriodVersion],
}

/// The `partitions` of `table` at `version` (MG-REQ-0218.3): every period with rows, each
/// with the token of MG-REQ-0213. A period of a table this publication wrote gets
/// `table.token`; one it did not write keeps its previous token, or the table's `data_token`
/// when the previous state lists none, the version at which its rows last changed.
///
/// # Errors
///
/// Fails, with a message, when the table cannot be read or the tokens cannot be built.
pub(super) fn partitioning(
    connection: &mut dyn DatabaseConnection,
    table: &Partitioned<'_>,
    version: &VersionRef,
) -> Result<Partitioning, String> {
    let current = period_counts(connection, table, version)?;
    let present: BTreeSet<&str> = current.iter().map(|(period, _)| period.as_str()).collect();
    let mut previous = table.previous.to_vec();
    if !table.written {
        for (period, _) in &current {
            if !previous.iter().any(|known| &known.period == period) {
                previous.push(PeriodVersion {
                    period: period.clone(),
                    token: table.token.to_owned(),
                });
            }
        }
    }
    let mut rows: Vec<PeriodRows<'_>> = current
        .iter()
        .map(|(period, count)| PeriodRows {
            period,
            rows: *count,
            changed: table.written,
        })
        .collect();
    if table.written {
        for gone in table.previous {
            if !present.contains(gone.period.as_str()) {
                rows.push(PeriodRows {
                    period: &gone.period,
                    rows: 0,
                    changed: true,
                });
            }
        }
    }
    let mut versions =
        period_tokens(&previous, &rows, table.token).map_err(|error| error.to_string())?;
    versions.retain(|version| present.contains(version.period.as_str()));
    Ok(Partitioning {
        column: table.column.to_owned(),
        grain: table.grain,
        versions,
    })
}

/// The number of rows of each period of `table` at `version`, in UTC; a row whose partition
/// value is `NULL` is in no period.
fn period_counts(
    connection: &mut dyn DatabaseConnection,
    table: &Partitioned<'_>,
    version: &VersionRef,
) -> Result<Vec<(String, u64)>, String> {
    let period = period_expression(connection, table, version)?;
    let source = quote_qualified(&[GOLD_ALIAS, table.physical]);
    let snapshot: i64 = version
        .as_str()
        .parse()
        .map_err(|_| format!("the version `{}` is not a snapshot", version.as_str()))?;
    let sql = sql!(
        "SELECT period, count(*) AS rows FROM (SELECT {period} AS period FROM {source} \
         AT (VERSION => ?)) WHERE period IS NOT NULL GROUP BY period ORDER BY period",
        period,
        source
    );
    let batches = connection
        .query_arrow(&sql, &[SqlValue::Integer(snapshot)])
        .map_err(|error| {
            format!(
                "the periods of `{}` cannot be read: {error}",
                table.physical
            )
        })?;
    read_counts(&batches)
}

/// The expression of the canonical period of the partition column of `table`, in UTC.
fn period_expression(
    connection: &mut dyn DatabaseConnection,
    table: &Partitioned<'_>,
    version: &VersionRef,
) -> Result<SqlText, String> {
    let columns = documents::gold_columns(connection, table.physical, Some(version))?;
    let zoned = columns.iter().any(|column| {
        column.name == table.column && {
            let storage = column.storage_type.to_ascii_uppercase();
            storage.contains("WITH TIME ZONE") || storage == "TIMESTAMPTZ"
        }
    });
    let column = quote_identifier(table.column);
    let value = if zoned {
        // The instant in UTC, without the `icu` extension.
        sql!("make_timestamp(epoch_us({column}))", column)
    } else {
        column
    };
    Ok(match table.grain {
        Grain::Day => sql!("strftime({value}, '%Y-%m-%d')", value),
        Grain::Week => sql!("strftime({value}, '%G-W%V')", value),
        Grain::Month => sql!("strftime({value}, '%Y-%m')", value),
        Grain::Quarter => {
            sql!(
                "strftime({value}, '%Y') || '-Q' || CAST(quarter({value}) AS VARCHAR)",
                value
            )
        }
        Grain::Year => sql!("strftime({value}, '%Y')", value),
    })
}

/// The periods and their row counts of `batches`, the result of the query of
/// [`period_counts`].
fn read_counts(batches: &[arrow::array::RecordBatch]) -> Result<Vec<(String, u64)>, String> {
    let mut counts = Vec::new();
    for batch in batches {
        let periods = batch
            .column(0)
            .as_string_opt::<i32>()
            .ok_or("the periods are not text")?;
        let rows = batch
            .column(1)
            .as_primitive_opt::<Int64Type>()
            .ok_or("the counts are not integers")?;
        for index in 0..batch.num_rows() {
            if periods.is_valid(index) {
                let count = u64::try_from(rows.value(index)).unwrap_or_default();
                counts.push((periods.value(index).to_owned(), count));
            }
        }
    }
    Ok(counts)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use mergus_adapter::VersionRef;
    use mergus_catalog::{Grain, PeriodVersion};
    use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
    use mergus_ports::{
        Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Environment, FileSystem,
        PortError, sql,
    };

    use arrow::array::AsArray;

    use super::{Partitioned, partitioning};

    /// A connection with a DuckLake catalog attached as `gold`, or `None` outside CI when the
    /// `ducklake` extension cannot be downloaded.
    fn gold() -> Option<Box<dyn DatabaseConnection>> {
        let in_ci = RealEnvironment.var("CI").is_some();
        let cache = RealEnvironment.cache_dir()?;
        let dir =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/partitions-gold");
        let _ = RealFileSystem.remove_dir_all(&dir);
        RealFileSystem.create_dir_all(&dir.join("data")).unwrap();
        let mut connection = RealDatabase::new(&cache)
            .connect(&DatabaseLocation::InMemory)
            .unwrap();
        let catalog = DuckLakeCatalog {
            alias: "gold".to_owned(),
            metadata: dir.join("metadata.ducklake").display().to_string(),
            data_path: dir.join("data").display().to_string(),
        };
        match connection.attach_ducklake(&catalog) {
            Ok(()) => Some(connection),
            Err(error @ PortError::ExtensionUnavailable { .. }) => {
                assert!(!in_ci, "{error}");
                None
            }
            Err(error) => panic!("{error}"),
        }
    }

    fn snapshot(connection: &mut dyn DatabaseConnection) -> VersionRef {
        let batches = connection
            .query_arrow(
                &sql!("SELECT max(snapshot_id) FROM ducklake_snapshots('gold')"),
                &[],
            )
            .unwrap();
        let ids = batches[0]
            .column(0)
            .as_primitive::<arrow::datatypes::Int64Type>();
        VersionRef::new(ids.value(0).to_string())
    }

    fn version(period: &str, token: &str) -> PeriodVersion {
        PeriodVersion {
            period: period.to_owned(),
            token: token.to_owned(),
        }
    }

    /// Creates the table `gold.s.t` of three sales, one without a time, and returns the
    /// snapshot that holds it.
    fn sales(connection: &mut dyn DatabaseConnection) -> VersionRef {
        connection
            .execute(
                &sql!(
                    "CREATE TABLE gold.\"gold.s.t\" AS SELECT * FROM (VALUES \
                 (DATE '2026-01-30', TIMESTAMPTZ '2026-01-26 00:30:00+00'), \
                 (DATE '2026-01-31', TIMESTAMPTZ '2026-02-01 23:30:00+00'), \
                 (DATE '2026-01-31', NULL)) AS rows(sold_on, sold_at)"
                ),
                &[],
            )
            .unwrap();
        snapshot(connection)
    }

    #[test]
    fn mg_req_0218_3_partitions_of_partitioned_gold() {
        let Some(mut connection) = gold() else {
            return;
        };
        let connection = connection.as_mut();
        let at = sales(connection);
        let table = |column, grain, token, written, previous| Partitioned {
            physical: "gold.s.t",
            column,
            grain,
            token,
            written,
            previous,
        };

        // Written: every period with rows gets the table's token; a period left without
        // rows leaves the list.
        let gone = [version("2026-01-01", "0")];
        let written = table("sold_on", Grain::Day, at.as_str(), true, &gone);
        let partitions = partitioning(connection, &written, &at).unwrap();
        assert_eq!(partitions.column, "sold_on");
        assert_eq!(partitions.grain, Grain::Day);
        assert_eq!(
            partitions.versions,
            [
                version("2026-01-30", at.as_str()),
                version("2026-01-31", at.as_str())
            ]
        );

        // Not written: each period keeps its token, or takes the table's data token.
        let known = [version("2026-01-30", "a")];
        let kept = table("sold_on", Grain::Day, "b", false, &known);
        let partitions = partitioning(connection, &kept, &at).unwrap();
        assert_eq!(
            partitions.versions,
            [version("2026-01-30", "a"), version("2026-01-31", "b")]
        );

        // ISO weeks of a zoned column, in UTC; a NULL value is in no period.
        let weekly = table("sold_at", Grain::Week, "c", true, &[]);
        let partitions = partitioning(connection, &weekly, &at).unwrap();
        assert_eq!(partitions.versions, [version("2026-W05", "c")]);
        let quarterly = table("sold_on", Grain::Quarter, "c", true, &[]);
        let partitions = partitioning(connection, &quarterly, &at).unwrap();
        assert_eq!(partitions.versions, [version("2026-Q1", "c")]);
    }
}
