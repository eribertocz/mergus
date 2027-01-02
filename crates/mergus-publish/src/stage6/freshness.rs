//! The `freshness` of each manifest entry (MG-REQ-0259): when the data a table is built from
//! was extracted, and its target as declared.

use mergus_contracts::Told;
use std::collections::BTreeMap;

use mergus_catalog::freshness;
use mergus_contracts::generated::mergus_manifest_v1::Freshness;
use mergus_ops::RawTable;
use mergus_ports::Timestamp;
use mergus_project::ReadProject;

use crate::freshness::{Lineage, fresh_text, published_names};
use crate::{PublicationStep, PublishError};

/// The freshness of each gold table of the project, by published name, as if this run wrote
/// it.
pub(super) type Members = BTreeMap<String, Freshness>;

/// The freshness of each gold table of `read` built from raw as the loads of the run left it,
/// where `extracted` is the `_extracted_at` of the newest load of each raw table: the newest
/// one its lineage reads (MG-REQ-0259.1), none for a table that reads no raw table, and its
/// `fresh` target as declared (MG-REQ-0259.2).
///
/// # Errors
///
/// Fails with an internal error for a `fresh` that is not a duration, which stage 1 refuses.
pub(super) fn members(
    read: &ReadProject,
    extracted: &BTreeMap<RawTable, Timestamp>,
    now: Timestamp,
) -> Result<Members, PublishError> {
    let published = published_names(read);
    let lineage = Lineage::new(read);
    let mut members = Members::new();
    for model in &read.models {
        let name = model.options.name.as_str();
        if !published.contains(name) {
            continue;
        }
        let newest = lineage
            .raw(name)
            .iter()
            .filter_map(|raw| extracted.get(raw).copied())
            .max();
        let fresh = fresh_text(model);
        let judged = freshness(newest, fresh.as_deref(), now).map_err(|error| {
            super::failed(PublicationStep::Commit, name, super::INTERNAL, error.text())
        })?;
        members.insert(name.to_owned(), judged.freshness);
    }
    Ok(members)
}

/// Sets the `freshness` of an entry published now: its target is the one of `declared`, and
/// its data is that of the run when it is `written`. A table that is not written keeps its
/// rows, so it keeps its `data_as_of`; one the project no longer declares keeps both.
pub(super) fn update(entry: &mut Freshness, declared: Option<&Freshness>, written: bool) {
    let Some(declared) = declared else {
        return;
    };
    entry.fresh.clone_from(&declared.fresh);
    if written {
        entry.data_as_of.clone_from(&declared.data_as_of);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mergus_cycle::{ReadPorts, read_project};
    use mergus_ports::FileSystem;
    use mergus_ports::real::RealSqlParser;
    use mergus_sim::SimFileSystem;

    use super::*;

    // size: one project and the time of each of its tables
    /// MG-REQ-0259.1 and .2: the data of a gold table is that of the newest raw table its
    /// lineage reads; one that reads none has no time, and one without a target has none.
    #[test]
    fn mg_req_0259_a_table_has_the_time_of_its_newest_raw_table() {
        let files = SimFileSystem::new();
        for (path, text) in [
            ("code/project.toml", "name = \"sales\"\n"),
            (
                "code/sources/erp.toml",
                "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.orders]\n\
                 [tables.items]\n",
            ),
            (
                "code/sources/items.model.yaml",
                "pauta: 1\nname: raw.items\nexternal: true\ncolumns: {id: int64}\n",
            ),
            (
                "code/models/lines.model.yaml",
                "pauta: 1\nname: intermediate.lines\ninputs: {items: raw.items}\n\
                 code: {duckdb: lines.sql}\ncolumns: {id: int64}\n",
            ),
            ("code/models/lines.sql", "SELECT * FROM items"),
            (
                "code/sources/orders.model.yaml",
                "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64}\n",
            ),
            (
                "code/models/gold/sales/orders.model.yaml",
                "pauta: 1\nname: gold.sales.orders\n\
                 inputs: {lines: intermediate.lines, raw_orders: raw.orders}\n\
                 code: {duckdb: orders.sql}\ncolumns: {id: int64}\n",
            ),
            (
                "code/models/gold/sales/orders.sql",
                "SELECT o.* FROM raw_orders o JOIN lines i ON true",
            ),
            (
                "code/models/gold/sales/days.model.yaml",
                "pauta: 1\nname: gold.sales.days\ncode: {duckdb: days.sql}\n\
                 columns: {day: int32}\n",
            ),
            ("code/models/gold/sales/days.sql", "SELECT 1 AS day"),
            (
                "code/models/gold/sales/mergus.toml",
                "[orders]\nfresh = \"6 hours\"\n",
            ),
        ] {
            let path = Path::new("/p").join(path);
            files.create_dir_all(path.parent().unwrap()).unwrap();
            files.write(&path, text.as_bytes()).unwrap();
        }
        let parser = RealSqlParser::new();
        let ports = ReadPorts {
            files: &files,
            parser: &parser,
            python: None,
            database: None,
        };
        let read = read_project(&ports, Path::new("/p")).unwrap();
        let at = |hours: i128| Timestamp::from_unix_nanos(hours * 3_600_000_000_000);
        let extracted = [("gold.sales.orders", 1), ("items", 2)]
            .map(|(table, hours)| (("erp".to_owned(), table.to_owned()), at(hours)));
        let found = members(&read, &extracted.into(), at(3)).unwrap();
        let expected = |data_as_of: Option<&str>, fresh: Option<&str>| Freshness {
            data_as_of: data_as_of.map(str::to_owned),
            fresh: fresh.map(str::to_owned),
        };
        let newest = "1970-01-01T02:00:00.000Z";
        let tables = [
            ("gold.sales.days", expected(None, None)),
            ("gold.sales.orders", expected(Some(newest), Some("6h"))),
        ];
        assert_eq!(found, tables.map(|(name, f)| (name.to_owned(), f)).into());
    }
}
