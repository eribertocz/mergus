//! The environment of a program that needs the person's own configuration (MG-REQ-1067).

use mergus_ports::Environment;

use crate::witness::SECRET_VARIABLE;

/// The credential variables of the cloud SDKs and of PostgreSQL (MG-REQ-1003.2).
const CREDENTIALS: [&str; 20] = [
    "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "AWS_SECURITY_TOKEN",
    "AWS_WEB_IDENTITY_TOKEN_FILE",
    "AWS_CONTAINER_CREDENTIALS_FULL_URI",
    "AWS_CONTAINER_AUTHORIZATION_TOKEN",
    "AZURE_CLIENT_SECRET",
    "AZURE_CLIENT_CERTIFICATE_PATH",
    "AZURE_CLIENT_CERTIFICATE_PASSWORD",
    "AZURE_PASSWORD",
    "AZURE_STORAGE_KEY",
    "AZURE_STORAGE_CONNECTION_STRING",
    "AZURE_STORAGE_SAS_TOKEN",
    "GOOGLE_APPLICATION_CREDENTIALS",
    "GOOGLE_OAUTH_ACCESS_TOKEN",
    "CLOUDSDK_AUTH_ACCESS_TOKEN",
    "CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE",
    "PGPASSWORD",
    "PGPASSFILE",
];

/// Whether the variable `name` holds or names a secret. Windows does not tell the case of a name
/// apart, so neither does this.
fn is_secret(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with(SECRET_VARIABLE) || CREDENTIALS.contains(&name.as_str())
}

/// Returns the whole of `environment` but its secrets, sorted by name: no `MERGUS_SECRET_*`
/// variable and no credential of a cloud SDK or of PostgreSQL is in it (MG-REQ-1067). It is the
/// `env`, with `clear_env`, of a program that needs the person's own configuration, as `git`.
#[must_use]
pub fn inherited_environment(environment: &dyn Environment) -> Vec<(String, String)> {
    let names = environment.names().into_iter();
    names
        .filter(|name| !is_secret(name))
        .filter_map(|name| {
            let value = environment.var(&name)?;
            Some((name, value))
        })
        .collect()
}
