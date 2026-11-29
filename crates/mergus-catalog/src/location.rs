//! A table location names where a table is read from, never how to log in to it
//! (MG-REQ-0254).

/// The prefix of a secret reference (MG-REQ-1001).
const SECRET: &str = "secret:";

/// The words that mark a query parameter as carrying a credential, compared with its name in
/// ASCII lower case.
const CREDENTIAL_WORDS: [&str; 9] = [
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "key",
    "sig",
    "credential",
    "auth",
];

/// Why a location is refused. It never holds the value of the location, which may be a
/// credential.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LocationError {
    /// The location holds a secret reference `secret:<name>`.
    #[error("a table location must not contain a secret reference")]
    SecretReference,
    /// The authority of the location holds user information, such as `user:password@`.
    #[error("a table location must not contain a user name or password before `@`")]
    UserInfo,
    /// A query parameter of the location carries a credential.
    #[error("a table location must not carry a credential in its query parameter `{0}`")]
    CredentialParameter(String),
}

/// Checks that the table location `location` contains no credential, no secret reference and
/// no query parameter that carries one (MG-REQ-0254).
///
/// A query parameter carries a credential when its name contains one of the words
/// `password`, `passwd`, `pwd`, `secret`, `token`, `key`, `sig`, `credential` or `auth`,
/// whatever their case.
///
/// # Errors
///
/// Fails with the [`LocationError`] of the first problem found.
pub fn check_location(location: &str) -> Result<(), LocationError> {
    if location.to_ascii_lowercase().contains(SECRET) {
        return Err(LocationError::SecretReference);
    }
    let (before_query, query) = match location.split_once('?') {
        Some((before, query)) => (before, Some(query)),
        None => (location, None),
    };
    if let Some((_, rest)) = before_query.split_once("://") {
        let authority = rest.split(['/', '#']).next().unwrap_or_default();
        if authority.contains('@') {
            return Err(LocationError::UserInfo);
        }
    }
    let query = query.map(|query| query.split('#').next().unwrap_or_default());
    for parameter in query.into_iter().flat_map(|query| query.split('&')) {
        let name = parameter.split('=').next().unwrap_or_default();
        let lower = name.to_ascii_lowercase();
        if CREDENTIAL_WORDS.iter().any(|word| lower.contains(word)) {
            return Err(LocationError::CredentialParameter(name.to_owned()));
        }
    }
    Ok(())
}
