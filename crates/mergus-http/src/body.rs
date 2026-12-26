//! The bodies a request may have. They come from outside, so each is read whole, and one with
//! anything that is not asked for is refused.

use serde::Deserialize;

/// The body of `POST /api/v1/session` (MG-REQ-1431.1).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Session {
    token: String,
}

/// The body of `POST /api/v1/actions/run`: this action has no option yet, and never an actor
/// (MG-REQ-1409).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {}

/// The token in the body of an exchange; `None` when it is not one.
#[must_use]
pub fn read_session(body: &[u8]) -> Option<String> {
    let Session { token } = serde_json::from_slice(body).ok()?;
    Some(token)
}

/// Whether `body` asks for a run: it is the empty object.
#[must_use]
pub fn read_run(body: &[u8]) -> bool {
    // An array would do for a structure without members.
    let object = body.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'{');
    object && serde_json::from_slice::<Run>(body).is_ok()
}

#[cfg(test)]
mod tests {
    use super::{read_run, read_session};

    #[test]
    fn mg_req_1431_1_the_body_of_an_exchange_is_its_token() {
        assert_eq!(read_session(br#"{"token":"a"}"#).as_deref(), Some("a"));
        for body in [
            "",
            "{}",
            "[]",
            r#"{"token":1}"#,
            r#"{"token":"a","x":1}"#,
            "\u{e9}",
        ] {
            assert_eq!(read_session(body.as_bytes()), None, "{body}");
        }
    }

    #[test]
    fn mg_req_1409_a_body_gives_no_actor() {
        assert!(read_run(b" {} "));
        for body in [
            "",
            "[]",
            "null",
            r#"{"actor":"ana"}"#,
            r#"{"actor":{"id":"ana"}}"#,
        ] {
            assert!(!read_run(body.as_bytes()), "{body}");
        }
    }
}
