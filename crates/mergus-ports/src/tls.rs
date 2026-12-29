//! The TLS of a PostgreSQL connection (MG-REQ-1052): `sslmode=verify-full`, unless the
//! connection is local.

use std::net::IpAddr;

use crate::PortError;
use crate::quote::quote_keyword_value;

/// The one `sslmode` that verifies the server's certificate and host name.
const VERIFY_FULL: &str = "verify-full";

/// Returns `connection`, a libpq connection URI or keyword/value string, with
/// `sslmode=verify-full` added in its own form when it sets no `sslmode` (MG-REQ-1052.2).
/// A given `sslrootcert` is kept, and none is added (MG-REQ-1052.1).
///
/// # Errors
///
/// Fails with [`PortError::UnverifiedTls`] when the connection sets an `sslmode` other than
/// `verify-full` and is not local: a host or `hostaddr` that is neither `localhost`, a
/// loopback address nor a Unix socket (MG-REQ-1052.1). The error shows the connection
/// without its password.
pub fn verified_connection(connection: &str) -> Result<String, PortError> {
    let parameters = Parameters::of(connection);
    let Some(sslmode) = parameters.last("sslmode") else {
        return Ok(parameters.with_verify_full(connection));
    };
    if sslmode == VERIFY_FULL || parameters.is_local() {
        return Ok(connection.to_owned());
    }
    Err(PortError::UnverifiedTls {
        connection: parameters.without_password(connection),
        sslmode: sslmode.to_owned(),
    })
}

/// [`verified_connection`] for a `connection` that is a secret as a whole.
///
/// # Errors
///
/// Fails as [`verified_connection`] fails, with an error that names only the server and the
/// database.
pub fn verified_secret(connection: &str) -> Result<String, PortError> {
    verified_connection(connection).map_err(|error| match error {
        PortError::UnverifiedTls { sslmode, .. } => PortError::UnverifiedTls {
            connection: without_credentials(connection),
            sslmode,
        },
        error => error,
    })
}

/// [`verified_secret`] for the metadata of a DuckLake catalog, as attached without its
/// `ducklake:` prefix: only a `postgres:<connection>` catalog is a PostgreSQL connection.
///
/// # Errors
///
/// Fails as [`verified_secret`] fails.
pub fn verified_catalog(metadata: &str) -> Result<String, PortError> {
    match metadata.strip_prefix("postgres:") {
        Some(connection) => Ok(format!("postgres:{}", verified_secret(connection)?)),
        None => Ok(metadata.to_owned()),
    }
}

/// Whether `connection`, to PostgreSQL, stays on this computer, where no TLS is needed
/// (MG-REQ-1052.2).
#[must_use]
pub fn is_local(connection: &str) -> bool {
    Parameters::of(connection).is_local()
}

/// Where `connection`, to PostgreSQL, leads: `host=<host> port=<port> dbname=<database>`, those of
/// them it names, and nothing else of it, so that no user, password nor file is told. Empty for a
/// URI that cannot be read for sure, whose password can seem another part of it.
#[must_use]
pub fn without_credentials(connection: &str) -> String {
    let parameters = Parameters::of(connection);
    let named = |keyword: &str, of_uri: Vec<String>| {
        let of_uri = Some(of_uri.join(",")).filter(|text| !text.trim_matches(',').is_empty());
        let value = parameters.last(keyword).map(str::to_owned).or(of_uri)?;
        Some(format!("{keyword}={}", quote_keyword_value(&value)))
    };
    let place = if parameters.uri {
        let Some(place) = UriPlace::of(connection) else {
            return String::new();
        };
        place
    } else {
        UriPlace::default()
    };
    let host = named("host", parameters.hosts.clone());
    let hostaddr = named("hostaddr", Vec::new()).filter(|_| host.is_none());
    let parts = [
        host.or(hostaddr),
        named("port", place.ports),
        named("dbname", vec![place.database]),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// The ports and the database of a URI.
#[derive(Default)]
struct UriPlace {
    ports: Vec<String>,
    database: String,
}

impl UriPlace {
    /// Those of the URI `connection`; `None` when a `/`, `?` or `#` before its `@`, or a port that
    /// is no number, says that a password was not encoded.
    fn of(connection: &str) -> Option<Self> {
        let rest = connection
            .split_once("://")
            .map_or(connection, |(_, rest)| rest);
        let after = rest.split_once(['/', '?', '#']).map(|(_, after)| after);
        if after.is_some_and(|after| after.contains('@')) {
            return None;
        }
        let rest = rest.split('?').next().unwrap_or_default();
        let (authority, database) = rest.split_once('/').unwrap_or((rest, ""));
        let hosts = authority.rsplit('@').next().unwrap_or_default();
        let port = |host: &str| {
            let after = host.rsplit(']').next().unwrap_or_default();
            let port = after.rsplit_once(':').map(|(_, port)| port);
            port.unwrap_or_default().to_owned()
        };
        let ports: Vec<_> = hosts.split(',').map(port).collect();
        let digits = |port: &String| port.chars().all(|digit| digit.is_ascii_digit());
        ports.iter().all(digits).then(|| Self {
            ports,
            database: percent_decode(database),
        })
    }
}

/// One parameter of a connection: its keyword, its decoded value, and the byte range of the
/// whole `keyword=value` text in the connection.
struct Parameter {
    keyword: String,
    value: String,
    span: (usize, usize),
}

/// The parameters of a connection, and its form.
struct Parameters {
    uri: bool,
    list: Vec<Parameter>,
    /// The hosts of a URI's authority, decoded; empty for a keyword/value string.
    hosts: Vec<String>,
    /// The byte range of the password of a URI's user information, with its `:`.
    password: Option<(usize, usize)>,
}

impl Parameters {
    /// Reads `connection`: a `postgresql://` or `postgres://` URI, or a keyword/value string.
    fn of(connection: &str) -> Self {
        let scheme = ["postgresql://", "postgres://"]
            .into_iter()
            .find(|scheme| connection.starts_with(scheme));
        match scheme {
            Some(scheme) => uri(connection, scheme.len()),
            None => Self {
                uri: false,
                list: keyword_values(connection),
                hosts: Vec::new(),
                password: None,
            },
        }
    }

    /// The value of the last parameter `keyword`, which is the one libpq uses.
    fn last(&self, keyword: &str) -> Option<&str> {
        self.list
            .iter()
            .rev()
            .find(|parameter| parameter.keyword == keyword)
            .map(|parameter| parameter.value.as_str())
    }

    /// Whether every host and `hostaddr` the connection names is local; one that names none
    /// uses libpq's default Unix socket (MG-REQ-1052.2).
    fn is_local(&self) -> bool {
        let named = self
            .list
            .iter()
            .filter(|parameter| matches!(parameter.keyword.as_str(), "host" | "hostaddr"))
            .flat_map(|parameter| parameter.value.split(','));
        self.hosts
            .iter()
            .map(String::as_str)
            .chain(named)
            .all(is_local_host)
    }

    /// `connection` with `sslmode=verify-full` added in its own form.
    fn with_verify_full(&self, connection: &str) -> String {
        let mut added = connection.to_owned();
        if self.uri {
            if !added.contains('?') {
                added.push('?');
            } else if !added.ends_with(['?', '&']) {
                added.push('&');
            }
        } else {
            added.truncate(added.trim_end().len());
            if !added.is_empty() {
                added.push(' ');
            }
        }
        added.push_str("sslmode=");
        added.push_str(VERIFY_FULL);
        added
    }

    /// `connection` without its password: the password of a URI's user information, and
    /// every `password` parameter.
    fn without_password(&self, connection: &str) -> String {
        let mut spans: Vec<(usize, usize)> = self
            .list
            .iter()
            .filter(|parameter| parameter.keyword == "password")
            .map(|parameter| parameter.span)
            .chain(self.password)
            .collect();
        spans.sort_unstable();
        let mut shown = String::new();
        let mut at = 0;
        for (start, end) in spans {
            shown.push_str(connection.get(at..start).unwrap_or_default());
            at = end;
        }
        shown.push_str(connection.get(at..).unwrap_or_default());
        tidy(&shown, self.uri)
    }
}

/// Removes the separators a removed parameter left: a doubled or trailing `&` and a
/// trailing `?` of a URI, the extra spaces of a keyword/value string.
fn tidy(shown: &str, uri: bool) -> String {
    if !uri {
        return shown.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    let Some((base, query)) = shown.split_once('?') else {
        return shown.to_owned();
    };
    let query: Vec<&str> = query.split('&').filter(|pair| !pair.is_empty()).collect();
    if query.is_empty() {
        base.to_owned()
    } else {
        format!("{base}?{}", query.join("&"))
    }
}

/// Reads the URI `connection`, whose scheme ends at `start`.
fn uri(connection: &str, start: usize) -> Parameters {
    let rest = connection.get(start..).unwrap_or_default();
    let authority_end = rest
        .find(['/', '?'])
        .map_or(connection.len(), |end| start + end);
    let authority = connection.get(start..authority_end).unwrap_or_default();
    let (password, hosts_text) = match authority.rfind('@') {
        Some(at) => {
            let user = authority.get(..at).unwrap_or_default();
            let password = user.find(':').map(|colon| (start + colon, start + at));
            (password, authority.get(at + 1..).unwrap_or_default())
        }
        None => (None, authority),
    };
    let hosts = hosts_text
        .split(',')
        .map(|host| percent_decode(&host_of(host)))
        .collect();
    let mut list = Vec::new();
    if let Some(question) = connection.find('?') {
        let mut at = question + 1;
        for pair in connection.get(at..).unwrap_or_default().split('&') {
            let (keyword, value) = pair.split_once('=').unwrap_or((pair, ""));
            list.push(Parameter {
                keyword: percent_decode(keyword),
                value: percent_decode(value),
                span: (at, at + pair.len()),
            });
            at += pair.len() + 1;
        }
    }
    Parameters {
        uri: true,
        list,
        hosts,
        password,
    }
}

/// The host of `host`, a host of a URI's authority, without its port: an IPv6 address
/// keeps its brackets off.
fn host_of(host: &str) -> String {
    if let Some(bracketed) = host.strip_prefix('[') {
        return bracketed.split(']').next().unwrap_or_default().to_owned();
    }
    host.split(':').next().unwrap_or_default().to_owned()
}

/// Whether `host`, a host or `hostaddr` value, is local: empty (libpq's default Unix
/// socket), a Unix socket directory, `localhost`, or a loopback address (MG-REQ-1052.2).
fn is_local_host(host: &str) -> bool {
    let host = host.trim();
    let host = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    host.is_empty()
        || host.starts_with('/')
        || host.starts_with('@')
        || host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

/// Returns the parameters of the keyword/value string `text`: each `keyword = value` pair,
/// with spaces allowed around `=`, and a value that is single-quoted, with `\'` and `\\`
/// escaped, or ends at the next space. It stops at the first text that is not a pair.
fn keyword_values(text: &str) -> Vec<Parameter> {
    let mut parameters = Vec::new();
    let mut chars = text.char_indices().peekable();
    loop {
        while chars.next_if(|(_, c)| c.is_whitespace()).is_some() {}
        let start = chars.peek().map_or(text.len(), |(index, _)| *index);
        let mut keyword = String::new();
        while let Some((_, c)) = chars.next_if(|(_, c)| *c != '=' && !c.is_whitespace()) {
            keyword.push(c);
        }
        while chars.next_if(|(_, c)| c.is_whitespace()).is_some() {}
        if keyword.is_empty() || chars.next_if(|(_, c)| *c == '=').is_none() {
            return parameters;
        }
        while chars.next_if(|(_, c)| c.is_whitespace()).is_some() {}
        let quoted = chars.next_if(|(_, c)| *c == '\'').is_some();
        let mut value = String::new();
        let mut end = text.len();
        while let Some((index, c)) = chars.next() {
            match c {
                '\\' => {
                    if let Some((_, escaped)) = chars.next() {
                        value.push(escaped);
                    }
                }
                '\'' if quoted => {
                    end = index + 1;
                    break;
                }
                c if c.is_whitespace() && !quoted => {
                    end = index;
                    break;
                }
                c => value.push(c),
            }
        }
        parameters.push(Parameter {
            keyword,
            value,
            span: (start, end),
        });
    }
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
