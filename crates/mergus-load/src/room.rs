//! The room a load needs on the disk that keeps what it reads (MG-REQ-0469.5).

use mergus_contracts::{Text, Told, displayed, text};
use mergus_source::{AttachedSource, DeclaredTable, SourceColumn, estimated_rows};

use crate::parts::PartFiles;

/// The bytes the metadata columns of one row take: the load id and two instants.
const METADATA_BYTES: u64 = 64;

/// The disk of the work folder has no room for what a load would read. Nothing was read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct NoRoom {
    /// The source.
    pub source_name: String,
    /// The declared table.
    pub table: String,
    /// The bytes the load is estimated to need.
    pub needed: u64,
    /// The bytes free on the disk.
    pub free: u64,
    /// The folder the load would write in.
    pub folder: String,
}

impl NoRoom {
    /// The `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub const fn code(&self) -> &'static str {
        "MG-0429"
    }
}

impl Told for NoRoom {
    fn text(&self) -> Text {
        text!(
            "load-no-room",
            table = &self.table,
            source_name = &self.source_name,
            folder = &self.folder,
            needed = megabytes(self.needed),
            free = self.free / MEGABYTE,
            missing = megabytes(self.needed.saturating_sub(self.free))
        )
    }
}

displayed!(NoRoom);

/// The bytes of a megabyte.
const MEGABYTE: u64 = 1_000_000;

/// `bytes` in whole megabytes, rounded up.
fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(MEGABYTE)
}

/// Checks that the disk of `kept` has `needed` bytes free for the load of `table` of
/// `source_name`; a disk that does not say what it has is let pass.
pub(crate) fn check_room(
    kept: PartFiles<'_>,
    (source_name, table): (&str, &str),
    needed: u64,
) -> Result<(), NoRoom> {
    match kept.files.disk(kept.folder).free {
        Some(free) if free < needed => Err(NoRoom {
            source_name: source_name.to_owned(),
            table: table.to_owned(),
            needed,
            free,
            folder: kept.folder.display().to_string(),
        }),
        _ => Ok(()),
    }
}

/// The bytes that `rows` rows of `columns` take, as they are kept until they are in the store.
pub(crate) fn room_of(rows: u64, columns: &[SourceColumn]) -> u64 {
    let width: u64 = columns.iter().map(|column| width(&column.data_type)).sum();
    rows.saturating_mul(width.saturating_add(METADATA_BYTES))
}

/// The bytes a value of the DuckDB type `data_type` takes; a text is taken for a short one.
fn width(data_type: &str) -> u64 {
    let name = data_type.split('(').next().unwrap_or_default();
    match name.trim().to_ascii_uppercase().as_str() {
        "BOOLEAN" | "TINYINT" | "UTINYINT" => 1,
        "SMALLINT" | "USMALLINT" => 2,
        "INTEGER" | "UINTEGER" | "FLOAT" | "DATE" => 4,
        "BIGINT" | "UBIGINT" | "DOUBLE" | "TIME" | "TIMESTAMP" | "TIMESTAMP WITH TIME ZONE" => 8,
        "HUGEINT" | "UHUGEINT" | "DECIMAL" | "UUID" | "INTERVAL" => 16,
        _ => 24,
    }
}

/// The rows the source of `attached` estimates `table` holds. The estimate is a help: a source
/// that gives none is read as if it said nothing.
pub(crate) fn estimated(attached: &mut AttachedSource, table: &DeclaredTable) -> Option<u64> {
    estimated_rows(attached, table).ok().flatten()
}

#[cfg(test)]
mod tests {
    use mergus_source::SourceColumn;

    use super::{NoRoom, room_of};

    /// What is needed and missing is never told smaller than it is.
    #[test]
    fn mg_req_0469_5_the_room_that_is_missing_is_told() {
        let error = NoRoom {
            source_name: "erp".to_owned(),
            table: "sales".to_owned(),
            needed: 5_100_000,
            free: 1_900_000,
            folder: "/work".to_owned(),
        };
        let told = error.to_string();
        for part in ["about 6 MB", "has 1 MB free", "4 MB are missing"] {
            assert!(told.contains(part), "{told}");
        }
    }

    #[test]
    fn mg_req_0469_the_room_is_that_of_every_column_of_every_row() {
        let of = |types: &[&str]| -> Vec<SourceColumn> {
            types
                .iter()
                .map(|data_type| SourceColumn {
                    name: "c".to_owned(),
                    data_type: (*data_type).to_owned(),
                })
                .collect()
        };
        assert_eq!(room_of(0, &of(&["BIGINT"])), 0);
        assert_eq!(room_of(10, &of(&["BIGINT", "DATE", "VARCHAR"])), 1_000);
        for (data_type, width) in [
            ("BOOLEAN", 1),
            ("smallint", 2),
            ("DATE", 4),
            ("TIMESTAMP WITH TIME ZONE", 8),
            ("DECIMAL(18,2)", 16),
            ("VARCHAR", 24),
        ] {
            assert_eq!(room_of(1, &of(&[data_type])), 64 + width, "{data_type}");
        }
        assert_eq!(room_of(u64::MAX, &of(&["BIGINT"])), u64::MAX);
    }
}
