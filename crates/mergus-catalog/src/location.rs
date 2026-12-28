//! A table location names where a table is read from, never how to log in to it
//! (MG-REQ-0254).

use mergus_contracts::{Text, Told, displayed, text};

/// The text of a secret reference (MG-REQ-1001), compared in ASCII lower case.
const SECRET: &str = "secret:";

/// The schemes whose authority `<container>@<account>` is allowed (MG-REQ-0254.3).
const CONTAINER_SCHEMES: [&str; 4] = ["abfs", "abfss", "wasb", "wasbs"];

/// The keys of a parameter that carries a credential, normalized (MG-REQ-0254.5).
const CREDENTIAL_KEYS: [&str; 24] = [
    "password",
    "passwd",
    "pwd",
    "sslpassword",
    "secret",
    "client_secret",
    "token",
    "access_token",
    "session_token",
    "access_key",
    "secret_key",
    "accountkey",
    "sharedaccesssignature",
    "sas",
    "sig",
    "signature",
    "x_amz_signature",
    "x_amz_credential",
    "x_amz_security_token",
    "x_goog_signature",
    "x_goog_credential",
    "api_key",
    "apikey",
    "key",
];

/// Why a location is refused: the check that failed. It never holds the value of the
/// location, nor any part of it but the key of a parameter.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LocationError {
    /// The location contains `secret:`, in any letter case (MG-REQ-0254.2).
    SecretReference,
    /// An authority of the location holds user information before `@` (MG-REQ-0254.3).
    UserInfo,
    /// A parameter of the location carries a credential (MG-REQ-0254.4, MG-REQ-0254.5).
    CredentialParameter(String),
}

impl Told for LocationError {
    fn text(&self) -> Text {
        match self {
            Self::SecretReference => text!("catalog-secret-reference"),
            Self::UserInfo => text!("catalog-user-info"),
            Self::CredentialParameter(detail) => text!("catalog-credential-parameter", detail),
        }
    }
}

displayed!(LocationError);

/// Checks that the table or catalog location `location` contains no credential, no secret
/// reference and no parameter that carries one, with the checks of MG-REQ-0254.2 to
/// MG-REQ-0254.5 and only those.
///
/// # Errors
///
/// Fails with the [`LocationError`] of the first check that fails, in that order.
pub fn check_location(location: &str) -> Result<(), LocationError> {
    if location.to_ascii_lowercase().contains(SECRET) {
        return Err(LocationError::SecretReference);
    }
    if has_user_info(location) {
        return Err(LocationError::UserInfo);
    }
    match parameter_keys(location)
        .into_iter()
        .find(|key| CREDENTIAL_KEYS.contains(&normalize(key).as_str()))
    {
        Some(key) => Err(LocationError::CredentialParameter(key.to_owned())),
        None => Ok(()),
    }
}

/// MG-REQ-0254.3: whether the authority after some `://` holds `@`, but for the
/// `<container>@<account>` of the schemes of [`CONTAINER_SCHEMES`].
fn has_user_info(location: &str) -> bool {
    location.match_indices("://").any(|(start, separator)| {
        let rest = &location[start + separator.len()..];
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let Some(at) = rest[..end].rfind('@') else {
            return false;
        };
        let scheme = scheme_before(&location[..start]).to_ascii_lowercase();
        !(CONTAINER_SCHEMES.contains(&scheme.as_str()) && !rest[..at].contains(':'))
    })
}

/// The scheme that ends `text`: its trailing run of ASCII letters, digits, `+`, `-` and `.`.
fn scheme_before(text: &str) -> &str {
    let start = text
        .rfind(|character: char| {
            !(character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.'))
        })
        .map_or(0, |index| index + 1);
    &text[start..]
}

/// MG-REQ-0254.4: the keys of the parameters of `location`, as written: the items of its
/// query and of its fragment, then its keyword pairs.
fn parameter_keys(location: &str) -> Vec<&str> {
    let (before, fragment) = match location.split_once('#') {
        Some((before, fragment)) => (before, Some(fragment)),
        None => (location, None),
    };
    let query = before.split_once('?').map(|(_, query)| query);
    let items = query
        .into_iter()
        .chain(fragment)
        .flat_map(|part| part.split('&'))
        .map(|item| item.split_once('=').map_or(item, |(key, _)| key));
    items.chain(keyword_keys(location)).collect()
}

/// The keys of the keyword pairs of `location`: a run of ASCII letters, digits, `_` and `-`
/// that starts it or follows a space, a tab, `:` or `;`, followed by optional spaces and `=`.
fn keyword_keys(location: &str) -> Vec<&str> {
    let bytes = location.as_bytes();
    let is_key = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-';
    let mut keys = Vec::new();
    for start in 0..bytes.len() {
        let follows = start == 0 || matches!(bytes[start - 1], b' ' | b'\t' | b':' | b';');
        if !follows || !is_key(bytes[start]) {
            continue;
        }
        let end = (start..bytes.len())
            .find(|&index| !is_key(bytes[index]))
            .unwrap_or(bytes.len());
        let after = (end..bytes.len())
            .find(|&index| bytes[index] != b' ')
            .map(|index| bytes[index]);
        if after == Some(b'=') {
            keys.push(&location[start..end]);
        }
    }
    keys
}

/// MG-REQ-0254.5: `key` percent-decoded, in ASCII lower case, with every `-` written `_`.
fn normalize(key: &str) -> String {
    let bytes = key.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = (bytes[index] == b'%')
            .then(|| key.get(index + 1..index + 3))
            .flatten()
            .filter(|hex| hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let Some(byte) = escaped {
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded)
        .to_ascii_lowercase()
        .replace('-', "_")
}
