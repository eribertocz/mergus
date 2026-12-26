//! MG-REQ-0157: what a page writes as the body of a request is read back equal.

#![cfg(test)]

use mergus_http::{read_run, read_session};
use proptest::prelude::*;
use serde_json::json;

proptest! {
    #[test]
    fn mg_req_0157_exchanges_round_trip(token in any::<String>()) {
        let body = json!({ "token": token }).to_string();
        prop_assert_eq!(read_session(body.as_bytes()), Some(token));
    }

    /// The only body of a run is the empty object, however it is spaced.
    #[test]
    fn mg_req_0157_runs_round_trip(
        spaces in proptest::array::uniform3("[ \\t\\r\\n]{0,4}"),
        member in any::<Option<(String, i32)>>(),
    ) {
        let [before, within, after] = spaces;
        let object = member.as_ref().map_or_else(
            || format!("{{{within}}}"),
            |(name, value)| json!({ (name.as_str()): value }).to_string(),
        );
        let body = format!("{before}{object}{after}");
        prop_assert_eq!(read_run(body.as_bytes()), member.is_none());
    }
}
