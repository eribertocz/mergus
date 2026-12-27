//! Contract types generated from `schemas/` by `cargo xtask contracts-generate`.
//! Do not edit.

pub mod mergus_alert_v1;
pub mod mergus_audit_at_v1;
pub mod mergus_cli_v1;
pub mod mergus_diff_v1;
pub mod mergus_events_v1;
pub mod mergus_lineage_v1;
pub mod mergus_manifest_v1;
pub mod mergus_manifest_v2;
pub mod mergus_plan_v1;
pub mod mergus_rollback_v1;
pub mod mergus_run_report_v1;
pub mod mergus_run_status_v1;
pub mod mergus_schedule_v1;
pub mod mergus_status_v1;
pub mod mergus_ui_v1;
pub mod mergus_why_v1;

/// Every contract that has a schema, sorted by name and version.
pub const CONTRACTS: &[crate::ContractSchema] = &[
    crate::ContractSchema::of::<mergus_alert_v1::MergusAlert>(),
    crate::ContractSchema::of::<mergus_audit_at_v1::MergusAuditAt>(),
    crate::ContractSchema::of::<mergus_cli_v1::MergusCli>(),
    crate::ContractSchema::of::<mergus_diff_v1::MergusDiff>(),
    crate::ContractSchema::of::<mergus_events_v1::MergusEvents>(),
    crate::ContractSchema::of::<mergus_lineage_v1::MergusLineage>(),
    crate::ContractSchema::of::<mergus_manifest_v1::MergusManifest>(),
    crate::ContractSchema::of::<mergus_manifest_v2::MergusManifest>(),
    crate::ContractSchema::of::<mergus_plan_v1::MergusPlan>(),
    crate::ContractSchema::of::<mergus_rollback_v1::MergusRollback>(),
    crate::ContractSchema::of::<mergus_run_report_v1::MergusRunReport>(),
    crate::ContractSchema::of::<mergus_run_status_v1::MergusRunStatus>(),
    crate::ContractSchema::of::<mergus_schedule_v1::MergusSchedule>(),
    crate::ContractSchema::of::<mergus_status_v1::MergusStatus>(),
    crate::ContractSchema::of::<mergus_ui_v1::MergusUi>(),
    crate::ContractSchema::of::<mergus_why_v1::MergusWhy>(),
];
