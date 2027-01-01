//! The versions of the store of a project (MG-REQ-0552): listed, and named by a number, a date or a
//! time.

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter_ducklake::{DuckLakeSession, Version};
use mergus_contracts::time::rfc3339;
use mergus_contracts::{Diagnostic, Told, text};
use mergus_load::{SqlCatalog, read_store, store_of, written};
use mergus_project::{ReadProject, VersionName};

use crate::{CycleError, CyclePorts, Stop};

/// The code of a version that the store does not keep (MG-REQ-0552.4).
const NO_VERSION: &str = "MG-0518";

/// How the name of the table of the changes of one of raw ends.
const CHANGES: &str = "__changes";

/// The store of the project `read`, attached to read it; `None` before anything was written in it.
fn attached(ports: &CyclePorts<'_>, read: &ReadProject) -> Result<Option<DuckLakeSession>, Stop> {
    let (root, configuration) = (read.root.as_path(), &read.configuration);
    if !written(ports.files, &configuration.warehouse(root).catalog) {
        return Ok(None);
    }
    let store = store_of(configuration, root, &ports.catalog_secrets(), ports.files)?;
    let connection =
        read_store(ports.needed_database()?, &store).map_err(|error| unread(&error))?;
    let SqlCatalog { catalog, .. } = store;
    Ok(Some(DuckLakeSession::on(connection, &catalog)))
}

/// Why the versions cannot be read.
fn unread(error: &dyn Told) -> Stop {
    CycleError::Unreadable(error.text()).into()
}

/// The versions that the store of the project `read` keeps, the newest first and at most `limit`;
/// with `table`, only those that changed it (MG-REQ-0552.2).
///
/// # Errors
///
/// Fails when the store cannot be read.
pub fn versions(
    ports: &CyclePorts<'_>,
    read: &ReadProject,
    table: Option<&str>,
    limit: usize,
) -> Result<Vec<Version>, Stop> {
    let Some(session) = attached(ports, read)? else {
        return Ok(Vec::new());
    };
    let mut versions = session.versions().map_err(|error| unread(&error))?;
    if let Some(table) = table {
        let changes = session.changes().map_err(|error| unread(&error))?;
        let of_table = changed(changes, table);
        versions.retain(|version| of_table.contains(&version.number));
    }
    versions.truncate(limit);
    Ok(versions)
}

/// The versions of `changes` that changed `table`, in any of the tables that hold its rows.
fn changed(changes: BTreeMap<String, BTreeSet<i64>>, table: &str) -> BTreeSet<i64> {
    changes
        .into_iter()
        .filter(|(physical, _)| holds(physical, table))
        .flat_map(|(_, numbers)| numbers)
        .collect()
}

/// Whether `physical` holds rows of `table`: it is its table, that of its changes, or one Mergus
/// made of a definition of its model, whose name ends in `__` and eight hexadecimal digits.
fn holds(physical: &str, table: &str) -> bool {
    let (physical, table) = (physical.to_lowercase(), table.to_lowercase());
    let Some(end) = physical.strip_prefix(&table) else {
        return false;
    };
    let hash = end.strip_prefix("__").unwrap_or_default();
    end.is_empty()
        || end == CHANGES
        || (hash.len() == 8 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// The version that `name`, written `given`, names in the store of the project `read`
/// (MG-REQ-0552.3): the one of a number, the one in force at a time, or the last one of a day.
///
/// # Errors
///
/// Stops with `MG-0518` when the store does not keep it, and never takes another one in its place
/// (MG-REQ-0552.4). Fails when the store cannot be read.
pub fn version_at(
    ports: &CyclePorts<'_>,
    read: &ReadProject,
    (given, name): (&str, &VersionName),
) -> Result<Version, Stop> {
    let mut versions = match attached(ports, read)? {
        Some(session) => session.versions().map_err(|error| unread(&error))?,
        None => Vec::new(),
    };
    versions.reverse();
    let day = |version: &Version| {
        let schedule = read.configuration.schedule();
        schedule.day_of(version.at.unix_nanos())
    };
    let position = match name {
        VersionName::Number(number) => versions.iter().position(|it| it.number == *number),
        // The clock says which version is in force until now only.
        VersionName::Instant(at) if *at > ports.clock.now().unix_nanos() => None,
        VersionName::Instant(at) => {
            let last = versions.iter().rposition(|it| it.at.unix_nanos() <= *at);
            last.filter(|last| is_followed(&versions, *last))
        }
        VersionName::Day(wanted) => {
            let last = versions
                .iter()
                .rposition(|it| day(it).as_ref() == Some(wanted));
            last.filter(|last| is_followed(&versions, *last))
        }
    };
    match position.and_then(|position| versions.get(position)) {
        Some(version) => Ok(version.clone()),
        None => Err(vec![none(given, versions.first())].into()),
    }
}

/// Whether the version after the one at `position` of `versions`, the oldest first, is kept, or
/// there is none: otherwise one that is gone may be the one that was in force.
fn is_followed(versions: &[Version], position: usize) -> bool {
    match (versions.get(position), versions.get(position + 1)) {
        (Some(version), Some(next)) => next.number == version.number + 1,
        _ => true,
    }
}

/// That the store does not keep the version `given`, whose `oldest` one it says.
fn none(given: &str, oldest: Option<&Version>) -> Diagnostic {
    let message = match oldest {
        Some(oldest) => text!(
            "cycle-no-version",
            given,
            oldest = oldest.number,
            at = rfc3339(oldest.at.unix_nanos())
        ),
        None => text!("cycle-no-version-yet", given),
    };
    Diagnostic {
        hint: Some(text!("cycle-list-versions")),
        ..Diagnostic::of_code(NO_VERSION, message)
    }
}

#[cfg(test)]
mod tests {
    use mergus_adapter_ducklake::Version;
    use mergus_ports::Timestamp;

    use super::{holds, is_followed};

    fn version(number: i64) -> Version {
        Version {
            number,
            at: Timestamp::from_unix_nanos(0),
            reason: None,
            by: None,
            run_id: None,
        }
    }

    #[test]
    fn mg_req_0552_2_the_tables_of_a_table() {
        let table = "raw.sales";
        for physical in [
            table,
            "raw.Sales",
            "raw.sales__changes",
            "raw.sales__0a1b2c3d",
        ] {
            assert!(holds(physical, table), "{physical}");
        }
        for physical in [
            "raw.sale",
            "raw.sales_old",
            "raw.sales__",
            "raw.sales__more",
            "raw.sales__0a1b2c3",
            "raw.sales__0a1b2c3x",
            "gold.sales",
        ] {
            assert!(!holds(physical, table), "{physical}");
        }
    }

    /// MG-REQ-0552.4: maintenance left 4 and 7, so nobody knows which one was in force after 4.
    #[test]
    fn mg_req_0552_4_a_version_before_one_that_is_gone() {
        let kept = [version(3), version(4), version(7)];
        let known = [0, 1, 2].map(|position| is_followed(&kept, position));
        assert_eq!(known, [true, false, true]);
    }
}
