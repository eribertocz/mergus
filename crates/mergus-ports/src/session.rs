//! A PostgreSQL source, and the libpq parameters of its protected session (MG-REQ-0429.2 and
//! MG-REQ-0429.3), added in memory to a connection value before it goes into the temporary
//! secret.

use std::fmt;
use std::time::Duration;

use crate::quote::quote_identifier;
use crate::{PortError, SqlText, sql};

/// A PostgreSQL source to attach read-only (MG-REQ-0196.2 and MG-REQ-0196.3).
#[derive(Clone, PartialEq, Eq)]
pub struct PostgresSource {
    /// The name the source is attached as.
    pub alias: String,
    /// The resolved connection value of the source's `connection` secret (MG-REQ-1001), a
    /// libpq connection string or URI. It is never shown by `Debug`.
    pub connection: String,
    /// The source's `max_connections`.
    pub max_connections: u32,
    /// The source's `query_timeout`.
    pub query_timeout: Duration,
}

impl fmt::Debug for PostgresSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PostgresSource")
            .field("alias", &self.alias)
            .field("connection", &"<redacted>")
            .field("max_connections", &self.max_connections)
            .field("query_timeout", &self.query_timeout)
            .finish()
    }
}

/// The parameters Mergus adds, as keyword and value.
const PARAMETERS: [(&str, &str); 2] = [
    ("application_name", "mergus"),
    ("options", "-c lock_timeout=5000"),
];

/// Returns `connection`, the connection value of the source attached as `source`, with
/// `application_name=mergus` and `options=-c lock_timeout=5000` added in its own form: as
/// percent-encoded query parameters of a `postgresql://` or `postgres://` URI, or as
/// keywords of a keyword/value string (MG-REQ-0429.2).
///
/// # Errors
///
/// Fails with [`PortError::SessionParameterSet`] when the value already sets either
/// parameter (MG-REQ-0429.3). The error never holds the value.
pub(crate) fn protected_connection(source: &str, connection: &str) -> Result<String, PortError> {
    let uri = ["postgresql://", "postgres://"]
        .iter()
        .any(|scheme| connection.starts_with(scheme));
    let keywords = if uri {
        uri_keywords(connection)
    } else {
        keyword_value_keywords(connection)
    };
    if let Some((parameter, _)) = PARAMETERS
        .iter()
        .find(|(parameter, _)| keywords.iter().any(|keyword| keyword == parameter))
    {
        return Err(PortError::SessionParameterSet {
            source_name: source.to_owned(),
            parameter: (*parameter).to_owned(),
        });
    }
    let mut protected = connection.to_owned();
    if uri {
        for (keyword, value) in PARAMETERS {
            if !protected.contains('?') {
                protected.push('?');
            } else if !protected.ends_with(['?', '&']) {
                protected.push('&');
            }
            protected.push_str(keyword);
            protected.push('=');
            protected.push_str(&percent_encode(value));
        }
    } else {
        let trimmed = protected.trim_end().len();
        protected.truncate(trimmed);
        for (keyword, value) in PARAMETERS {
            if !protected.is_empty() {
                protected.push(' ');
            }
            protected.push_str(keyword);
            protected.push('=');
            protected.push_str(&quote(value));
        }
    }
    Ok(protected)
}

/// Returns the percent-decoded keywords of the query parameters of the URI `uri`.
fn uri_keywords(uri: &str) -> Vec<String> {
    let Some((_, query)) = uri.split_once('?') else {
        return Vec::new();
    };
    query
        .split('&')
        .map(|pair| percent_decode(pair.split_once('=').map_or(pair, |(keyword, _)| keyword)))
        .collect()
}

/// Returns the keywords of the keyword/value string `text`: each `keyword = value` pair,
/// with spaces allowed around `=`, and a value that is single-quoted, with `\'` and `\\`
/// escaped, or ends at the next space.
fn keyword_value_keywords(text: &str) -> Vec<String> {
    let mut keywords = Vec::new();
    let mut chars = text.chars().peekable();
    loop {
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        let mut keyword = String::new();
        while let Some(c) = chars.next_if(|c| *c != '=' && !c.is_whitespace()) {
            keyword.push(c);
        }
        if keyword.is_empty() && chars.peek().is_none() {
            return keywords;
        }
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        if chars.next_if_eq(&'=').is_none() {
            // Not a keyword/value string libpq accepts; libpq reports it at the attach.
            return keywords;
        }
        keywords.push(keyword);
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        let quoted = chars.next_if_eq(&'\'').is_some();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    chars.next();
                }
                '\'' if quoted => break,
                c if c.is_whitespace() && !quoted => break,
                _ => {}
            }
        }
    }
}

/// Returns `value` as a keyword/value string writes it: as it is when it has no space,
/// `'` or `\`, otherwise single-quoted with `'` and `\` escaped.
fn quote(value: &str) -> String {
    let plain = !value.is_empty()
        && !value
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '\'' | '\\'));
    if plain {
        return value.to_owned();
    }
    let mut quoted = String::from('\'');
    for c in value.chars() {
        if matches!(c, '\'' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('\'');
    quoted
}

/// The upper-case hexadecimal digits.
const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// Returns `value` with every byte other than an unreserved URI character percent-encoded.
fn percent_encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}

/// Returns `text` with its `%XX` escapes decoded; an escape that is not valid is kept.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let escaped = bytes
            .get(index + 1..index + 3)
            .filter(|_| byte == b'%')
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let Some(escaped) = escaped {
            decoded.push(escaped);
            index += 3;
        } else {
            decoded.push(byte);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// Returns the name of the temporary secret of the source attached as `alias`.
pub(crate) fn secret_name(alias: &str) -> String {
    format!("mergus_source_{alias}")
}

/// Returns the statement that drops the secret of the source attached as `alias`.
pub(crate) fn drop_secret(alias: &str) -> SqlText {
    let secret = quote_identifier(&secret_name(alias));
    sql!("DROP TEMPORARY SECRET IF EXISTS {secret}", secret)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{PostgresSource, drop_secret, protected_connection};
    use crate::PortError;

    /// What Mergus adds to a keyword/value string.
    const ADDED: &str = "application_name=mergus options='-c lock_timeout=5000'";

    /// What Mergus adds to a URI.
    const ADDED_TO_URI: &str = "application_name=mergus&options=-c%20lock_timeout%3D5000";

    /// The parameter `connection` sets itself, which Mergus refuses.
    fn refused(connection: &str) -> String {
        match protected_connection("crm", connection) {
            Err(PortError::SessionParameterSet {
                source_name,
                parameter,
            }) => {
                assert_eq!(source_name, "crm");
                parameter
            }
            other => panic!("{connection}: {other:?}"),
        }
    }

    #[test]
    fn mg_req_0429_2_a_keyword_string_gets_the_parameters_after_its_own() {
        for (connection, own) in [
            ("host=db user=me", "host=db user=me "),
            ("host=db \n", "host=db "),
            ("", ""),
            // A value that names a parameter, or holds `=`, is a value.
            (
                r"password='options=1 application_name = it\'s' host=db",
                r"password='options=1 application_name = it\'s' host=db ",
            ),
            (
                r"password=a\ options=1 host=db",
                r"password=a\ options=1 host=db ",
            ),
            ("password=it's options2=1", "password=it's options2=1 "),
        ] {
            assert_eq!(
                protected_connection("crm", connection).unwrap(),
                format!("{own}{ADDED}"),
                "{connection}"
            );
        }
    }

    #[test]
    fn mg_req_0429_2_a_uri_gets_the_parameters_in_its_query() {
        for (connection, own) in [
            ("postgresql://me@db/crm", "postgresql://me@db/crm?"),
            ("postgres://db/crm?", "postgres://db/crm?"),
            (
                "postgres://db/crm?sslmode=require",
                "postgres://db/crm?sslmode=require&",
            ),
            ("postgres://db/crm?a=1&", "postgres://db/crm?a=1&"),
            // The value of another parameter, and what is before the query, name none.
            (
                "postgres://options/crm?a=options",
                "postgres://options/crm?a=options&",
            ),
            // An escape that is not one stays as it is.
            (
                "postgres://db/crm?%6=1&%zz=2&option%7=3",
                "postgres://db/crm?%6=1&%zz=2&option%7=3&",
            ),
        ] {
            assert_eq!(
                protected_connection("crm", connection).unwrap(),
                format!("{own}{ADDED_TO_URI}"),
                "{connection}"
            );
        }
    }

    #[test]
    fn mg_req_0429_3_a_connection_that_sets_a_parameter_is_refused() {
        for connection in [
            "options=-csearch_path=x",
            "host=db options = '-c a=b'",
            "host = db  options=x",
            "password='a b' options=x",
            r"password='it\'s' options=x",
            r"password=a\'b options=x",
            "password='' options=x",
            "password=it's options=x",
            "=nameless options=x",
            "postgres://db/crm?options=x",
            "postgresql://db/crm?sslmode=require&options",
            // The keyword is read as the server reads it: decoded.
            "postgres://db/crm?option%73=x",
            "postgres://db/crm?%6Fptions=x",
            "postgres://db/crm?%6f%70tions=x",
        ] {
            assert_eq!(refused(connection), "options", "{connection}");
        }
        for connection in [
            "host=db application_name=me",
            "postgres://db/crm?application%5Fname=me",
        ] {
            assert_eq!(refused(connection), "application_name", "{connection}");
        }
        // Not a keyword/value string: the server reports it.
        assert!(protected_connection("crm", "host options=x").is_ok());
    }

    #[test]
    fn mg_req_0196_the_secret_of_a_source_has_its_alias_and_is_never_shown() {
        assert_eq!(
            drop_secret("Crm").as_str(),
            r#"DROP TEMPORARY SECRET IF EXISTS "mergus_source_Crm""#
        );
        let source = PostgresSource {
            alias: "crm".to_owned(),
            connection: "password=hunter2".to_owned(),
            max_connections: 2,
            query_timeout: Duration::from_secs(5),
        };
        assert_eq!(
            format!("{source:?}"),
            "PostgresSource { alias: \"crm\", connection: \"<redacted>\", max_connections: 2, \
             query_timeout: 5s }"
        );
    }
}
