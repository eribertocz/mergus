//! The encoding of a value for a path (MG-REQ-0245.3).

use std::fmt::Write as _;

/// Encodes `value` for a path: ASCII letters, digits, `-` and `_` are kept, and every other
/// byte of its UTF-8 text is written as `%` and two uppercase hexadecimal digits (RFC 3986
/// percent-encoding). `ducklake:prod` is `ducklake%3Aprod`.
#[must_use]
pub fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_' {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}
