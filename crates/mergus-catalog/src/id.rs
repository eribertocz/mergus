//! The identifier of a manifest (MG-REQ-0253.5).

use std::fmt;

use mergus_ports::Random;

/// The number of hexadecimal characters of an identifier.
const LENGTH: usize = 32;

/// The identifier of a manifest: 32 lowercase hexadecimal characters, not all zero.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ManifestId(String);

impl ManifestId {
    /// Draws a new identifier from `random` when the manifest is built, as `run_id` is
    /// drawn (MG-REQ-0253.5).
    #[must_use]
    pub fn draw(random: &dyn Random) -> Self {
        let mut bytes = [0_u8; LENGTH / 2];
        for _ in 0..8 {
            random.fill(&mut bytes);
            if bytes.iter().any(|byte| *byte != 0) {
                break;
            }
        }
        if bytes.iter().all(|byte| *byte == 0) {
            bytes[LENGTH / 2 - 1] = 1;
        }
        Self(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    /// Returns the identifier written `text`, or `None` when `text` is not 32 lowercase
    /// hexadecimal characters, or is all zero.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.len() == LENGTH
            && text
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        (hex && text.bytes().any(|byte| byte != b'0')).then(|| Self(text.to_owned()))
    }

    /// Returns the identifier as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ManifestId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
