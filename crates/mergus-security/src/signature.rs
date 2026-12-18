//! The signature of an alert: `sha256=<hex>`, the HMAC-SHA256 of the exact bytes sent, keyed
//! by the secret `signing_key` of `[alerts]` (MG-REQ-1124.3).

use hmac::{Hmac, Mac};
use secrecy::{ExposeSecret, SecretString};
use sha2::Sha256;

/// The value of the header `X-Mergus-Signature` of `body` signed with `key`: `sha256=` and the
/// lowercase hex of the HMAC-SHA256 of `body`, keyed by the UTF-8 bytes of `key`.
#[must_use]
pub fn sign(key: &SecretString, body: &[u8]) -> String {
    let mut signature = String::from("sha256=");
    // HMAC accepts a key of any length, so this never fails.
    if let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(key.expose_secret().as_bytes()) {
        mac.update(body);
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in mac.finalize().into_bytes() {
            signature.push(char::from(HEX[usize::from(byte >> 4)]));
            signature.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    signature
}

#[cfg(test)]
mod tests {
    use secrecy::SecretString;

    use super::sign;

    #[test]
    fn signs_with_hmac_sha256() {
        // RFC 4231, test case 2.
        let key = SecretString::from("Jefe");
        assert_eq!(
            sign(&key, b"what do ya want for nothing?"),
            "sha256=5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }
}
