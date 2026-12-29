//! What DuckDB finds of the machine or of its container, and the limits of a session
//! (MG-REQ-0716).

use std::num::NonZeroU32;

use duckdb::{Config, Connection};

use super::{RealDatabase, failed};
use crate::{PortError, Resources, SessionLimit, message, sql};

impl RealDatabase {
    /// The resources DuckDB finds when a session opens: its default `memory_limit` is 80 % of
    /// the memory of the machine, or of the control group of the process when that is less,
    /// and its default `threads` the processors of either.
    pub(super) fn found(&self) -> Result<Resources, PortError> {
        let config = Self {
            limit: None,
            ..self.clone()
        }
        .config()?;
        let connection = Connection::open_in_memory_with_flags(config).map_err(failed)?;
        let query = sql!(
            "SELECT current_setting('memory_limit')::VARCHAR, \
             current_setting('threads')::BIGINT"
        );
        let row = |row: &duckdb::Row<'_>| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?));
        let (memory, threads) = connection
            .query_row(query.as_str(), [], row)
            .map_err(failed)?;
        let limit = bytes(&memory)
            .ok_or_else(|| PortError::Failed(message!("ports-memory-limit", memory)))?;
        let processors = u32::try_from(threads).ok().and_then(NonZeroU32::new);
        Ok(Resources {
            memory: limit.saturating_div(4).saturating_mul(5),
            processors: processors.unwrap_or(NonZeroU32::MIN),
        })
    }
}

/// `config` with the memory and the threads of `limit`, when there is one.
///
/// # Errors
///
/// Fails with [`PortError::Failed`] when DuckDB refuses one.
pub(super) fn limited(config: Config, limit: Option<SessionLimit>) -> Result<Config, PortError> {
    let Some(limit) = limit else {
        return Ok(config);
    };
    config
        .with("memory_limit", limit.memory())
        .and_then(|config| config.with("threads", limit.threads.to_string()))
        .map_err(failed)
}

impl SessionLimit {
    /// The memory, as DuckDB reads it.
    pub(super) fn memory(self) -> String {
        format!("{}B", self.memory)
    }
}

/// The bytes of `text`, a size as DuckDB writes it, such as `12.4 GiB`: its digits are cut,
/// never rounded up.
fn bytes(text: &str) -> Option<u64> {
    let (number, unit) = text.trim().split_once(' ')?;
    let scale: u64 = match unit {
        "byte" | "bytes" => 1,
        "KiB" => 1 << 10,
        "MiB" => 1 << 20,
        "GiB" => 1 << 30,
        "TiB" => 1 << 40,
        "PiB" => 1 << 50,
        _ => return None,
    };
    let (whole, tenths) = number.split_once('.').unwrap_or((number, "0"));
    let whole = whole.parse::<u64>().ok()?.checked_mul(scale)?;
    let tenths = tenths.get(..1)?.parse::<u64>().ok()?;
    whole.checked_add(scale.checked_mul(tenths)?.checked_div(10)?)
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;
    use std::path::Path;

    use super::bytes;
    use crate::real::RealDatabase;
    use crate::{Database, DatabaseLocation, SessionLimit, sql};

    #[test]
    fn mg_req_0716_the_sizes_duckdb_writes_are_read() {
        assert_eq!(bytes("0 bytes"), Some(0));
        assert_eq!(bytes("512 bytes"), Some(512));
        assert_eq!(bytes("1.5 KiB"), Some(1_536));
        assert_eq!(bytes("953.6 MiB"), Some(999_922_073));
        assert_eq!(bytes("12.0 GiB"), Some(12 << 30));
        assert_eq!(bytes("2.5 TiB"), Some(5 << 39));
        assert_eq!(bytes("1.0 PiB"), Some(1 << 50));
        for other in ["", "12", "12.4 GB", "x GiB", "1. GiB"] {
            assert_eq!(bytes(other), None, "{other}");
        }
    }

    /// The memory of the machine and of the control group of this process, whichever is less.
    #[cfg(target_os = "linux")]
    fn memory() -> u64 {
        let read = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
        let machine = read("/proc/meminfo")
            .lines()
            .find_map(|line| {
                line.strip_prefix("MemTotal:")?
                    .trim()
                    .strip_suffix(" kB")?
                    .parse()
                    .ok()
            })
            .map(|kilobytes: u64| kilobytes * 1_024)
            .unwrap();
        [
            "/sys/fs/cgroup/memory.max",
            "/sys/fs/cgroup/memory/memory.limit_in_bytes",
        ]
        .into_iter()
        .filter_map(|path| read(path).trim().parse::<u64>().ok())
        .fold(machine, u64::min)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn mg_req_0716_duckdb_finds_the_memory_of_the_machine_or_container() {
        let database = RealDatabase::new(Path::new("unused"));
        let found = database.resources().unwrap().unwrap();
        let memory = memory();
        assert!(found.memory <= memory, "{found:?} of {memory}");
        // DuckDB writes one decimal of its unit.
        assert!(found.memory >= memory / 10 * 8, "{found:?} of {memory}");
        let processors = std::thread::available_parallelism().unwrap();
        assert!(found.processors.get() as usize <= processors.get().max(1));
    }

    #[test]
    fn mg_req_0716_every_session_has_its_limit() {
        let limit = SessionLimit {
            memory: 64 << 20,
            threads: NonZeroU32::MIN,
        };
        let database = RealDatabase::new(Path::new("unused"));
        assert_eq!(database.session_limit(), None);
        let limited = database.limited_to(limit).unwrap();
        assert_eq!(limited.session_limit(), Some(limit));
        // The resources are those of the machine, whatever the limit.
        assert_eq!(limited.resources().unwrap(), database.resources().unwrap());
        let spill = std::env::temp_dir();
        let spilling = limited.spilling_to(&spill).unwrap();
        for database in [&limited, &spilling] {
            let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
            let query = sql!(
                "SELECT 1 WHERE current_setting('memory_limit')::VARCHAR = '64.0 MiB' \
                 AND current_setting('threads')::BIGINT = 1"
            );
            let rows = session.query_arrow(&query, &[]).unwrap();
            assert_eq!(rows.iter().map(|batch| batch.num_rows()).sum::<usize>(), 1);
        }
    }
}
