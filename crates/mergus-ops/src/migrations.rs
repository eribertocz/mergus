//! The numbered migrations of the ops schema (MG-REQ-1547.1): each change to an ops table
//! moves the `mergus_ops` version that `ops.contract` carries from one version to the next.

use mergus_ports::{SqlText, sql};
use std::cmp::Ordering;

use crate::error::OpsError;
use crate::tables::CONTRACT_VERSION;

/// One migration of the ops schema: the statements that move a database of the version
/// `from` to the version `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Migration {
    /// Its number, from 1, in the order the migrations are applied.
    pub number: u32,
    /// The `mergus_ops` version it applies to.
    pub from: &'static str,
    /// The `mergus_ops` version it leaves.
    pub to: &'static str,
    /// Its statements, on a connection that uses the schema `ops`.
    pub statements: &'static [SqlText],
}

/// Every migration, in order.
pub const MIGRATIONS: [Migration; 1] = [Migration {
    number: 1,
    from: "1.0.0",
    to: "1.1.0",
    // MG-REQ-0275: 1.1.0 appends the `environment` of `ops.alerts` and `ops.incidents`.
    statements: &[
        sql!(r#"ALTER TABLE "alerts" ADD COLUMN IF NOT EXISTS "environment" VARCHAR"#),
        sql!(r#"ALTER TABLE "incidents" ADD COLUMN IF NOT EXISTS "environment" VARCHAR"#),
    ],
}];

/// Compares two `mergus_ops` versions, `<major>.<minor>.<patch>`; `None` when either is not
/// in that form.
#[must_use]
pub fn compare(left: &str, right: &str) -> Option<Ordering> {
    Some(parse(left)?.cmp(&parse(right)?))
}

fn parse(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.').map(|part| part.parse::<u64>().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

/// The migrations that move a database of the version `found` to [`CONTRACT_VERSION`], in
/// order; none when it is of that version.
///
/// # Errors
///
/// Fails with [`OpsError::NewerDatabase`] when `found` is newer than [`CONTRACT_VERSION`]
/// (MG-REQ-1547.3), and with [`OpsError::UnknownVersion`] when no chain of migrations leads
/// from it to [`CONTRACT_VERSION`].
pub fn missing(path: &str, found: &str) -> Result<Vec<Migration>, OpsError> {
    match compare(found, CONTRACT_VERSION) {
        Some(Ordering::Equal) => return Ok(Vec::new()),
        Some(Ordering::Greater) => {
            return Err(OpsError::NewerDatabase {
                path: path.to_owned(),
                found: found.to_owned(),
                binary: CONTRACT_VERSION.to_owned(),
            });
        }
        Some(Ordering::Less) | None => {}
    }
    let mut version = found;
    let mut chain = Vec::new();
    while version != CONTRACT_VERSION {
        let Some(next) = MIGRATIONS
            .iter()
            .find(|migration| migration.from == version)
        else {
            return Err(OpsError::UnknownVersion {
                path: path.to_owned(),
                found: found.to_owned(),
            });
        };
        chain.push(*next);
        version = next.to;
    }
    Ok(chain)
}
