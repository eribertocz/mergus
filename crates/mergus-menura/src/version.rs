//! The comparison of Menura's version with the pin (MG-REQ-0299.4).

use mergus_contracts::names::MENURA_VERSION;

/// Parses `<major>.<minor>.<patch>`.
fn parse(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.').map(|part| part.parse::<u64>().ok());
    let parsed = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(parsed)
}

/// Whether `found` has the pin's major version and is not older than the pin.
pub(crate) fn accepted(found: &str) -> bool {
    match (parse(found), parse(MENURA_VERSION)) {
        (Some(found), Some(pin)) => found.0 == pin.0 && found >= pin,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::accepted;

    #[test]
    fn same_major_not_older() {
        assert!(accepted("1.3.0"));
        assert!(accepted("1.3.1"));
        assert!(!accepted("1.2.9"));
        assert!(accepted("1.10.0"));
        assert!(!accepted("1.1.99"));
        assert!(!accepted("2.0.0"));
        assert!(!accepted("1.2"));
        assert!(!accepted(""));
    }
}
