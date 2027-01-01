//! The manifest entries and gold tables of a small publication.

use mergus_adapter::WriteMode;
use mergus_contracts::generated::mergus_manifest_v1::{
    Freshness, Health, HealthStatus, Pin, PinKind, Quality, QualityStatus, Table, TableLevel,
};
use mergus_publish::GoldTable;

use super::fixture::stream;

/// The manifest entry of `name`, stored as `gold.<name>`, before stage 6 fills its level,
/// version, token and pin.
pub fn entry(name: &str) -> Table {
    Table {
        name: name.to_owned(),
        physical: format!("gold.{name}"),
        definition: None,
        fingerprint: None,
        level: TableLevel::C,
        engine: "ducklake".to_owned(),
        location: "/gold/lake/".to_owned(),
        encrypted: false,
        data_version: None,
        data_token: None,
        row_count: Some(3),
        live: false,
        older_inputs: None,
        lineage: None,
        lineage_cause: None,
        freshness: Freshness {
            data_as_of: None,
            fresh: None,
        },
        pin: Pin {
            kind: PinKind::Live,
            snapshot_id: None,
            version: None,
            files: None,
            table: None,
        },
        quality: Quality {
            status: QualityStatus::Passed,
            passed: 0,
            warned: 0,
            failed: 0,
        },
        health: Health {
            status: HealthStatus::Healthy,
            reason: None,
        },
        pii: None,
    }
}

/// The gold table of model `name`, written with three rows.
pub fn written(name: &str) -> GoldTable<'static> {
    GoldTable {
        model: name.to_owned(),
        entry: entry(name),
        write: Some((WriteMode::Replace, stream(3).into())),
    }
}

/// The gold table of model `name`, not written by this run.
pub fn kept(name: &str) -> GoldTable<'static> {
    GoldTable {
        model: name.to_owned(),
        entry: entry(name),
        write: None,
    }
}
