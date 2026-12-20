//! A table location carries no credential (MG-REQ-0254).

#[cfg(test)]
use crate::common;

use common::{manifest, manifest_id};
use mergus_catalog::{ChainError, LocationError, check_location, seal};

/// Locations every check accepts.
const ACCEPTED: [&str; 13] = [
    // MG-REQ-0254.1: URLs, object-store URLs, local paths and engine prefixes.
    "s3://bucket/gold/orders/",
    "gs://bucket/gold",
    "/data/lake/gold",
    "lake/gold",
    "ducklake:metadata.ducklake",
    "ducklake:sqlite:metadata.sqlite",
    "postgres://db.example.com:5432/shop?sslmode=require",
    "https://storage.example.com/lake/orders?versionId=3",
    // MG-REQ-0254.3: the `<container>@<account>` of Azure schemes.
    "abfss://container@account.dfs.core.windows.net/gold",
    "ducklake:wasbs://lake@acct.blob.core.windows.net/x",
    // An `@` after the authority is not user information.
    "s3://bucket/gold/a@b",
    // MG-REQ-0254.5: only whole keys match, and a path segment is not a parameter.
    "s3://bucket/key=1/orders?author=me&keyspace=k#monkey=1",
    "host=db port=5432 dbname=shop",
];

/// Locations a check refuses, with its error.
fn refused() -> Vec<(&'static str, LocationError)> {
    vec![
        // MG-REQ-0254.2: `secret:` in any letter case.
        ("secret:warehouse", LocationError::SecretReference),
        ("ducklake:SECRET:lake", LocationError::SecretReference),
        (
            "postgres://db/shop?password=secret:pg",
            LocationError::SecretReference,
        ),
        // MG-REQ-0254.3: user information in any authority.
        ("postgres://user:hunter2@db/shop", LocationError::UserInfo),
        ("s3://AKIA123@bucket/gold", LocationError::UserInfo),
        ("ducklake:postgres://u@db?x=1", LocationError::UserInfo),
        ("abfss://user:hunter2@account/gold", LocationError::UserInfo),
        ("https://x/y?u=s3://hunter2@b", LocationError::UserInfo),
        // MG-REQ-0254.4 and MG-REQ-0254.5: query, fragment and keyword parameters.
        (
            "postgres://db/shop?password=hunter2",
            credential("password"),
        ),
        (
            "https://acct.blob.example.com/lake?sv=2024&sig=hunter2",
            credential("sig"),
        ),
        (
            "s3://bucket/key?X-Amz-Security-Token=hunter2",
            credential("X-Amz-Security-Token"),
        ),
        (
            "https://x/lake#access_token=hunter2",
            credential("access_token"),
        ),
        ("https://x/lake?%6B%65%79=hunter2", credential("%6B%65%79")),
        ("https://x/lake?Client-Secret", credential("Client-Secret")),
        ("host=db password=hunter2", credential("password")),
        ("ducklake:postgres:dbname=x;pwd =hunter2", credential("pwd")),
        ("ducklake:apikey=hunter2", credential("apikey")),
        ("ducklake:x\tsslpassword=hunter2", credential("sslpassword")),
    ]
}

/// The keys of MG-REQ-0254.5 not in [`refused`], as a user may write them.
const KEYS: [&str; 16] = [
    "passwd",
    "secret",
    "token",
    "session_token",
    "access_key",
    "secret_key",
    "AccountKey",
    "SharedAccessSignature",
    "sas",
    "signature",
    "X-Amz-Signature",
    "X-Amz-Credential",
    "X-Goog-Signature",
    "X-Goog-Credential",
    "api-key",
    "KEY",
];

#[test]
fn mg_req_0254_location_has_no_credentials() {
    for location in ACCEPTED {
        assert_eq!(check_location(location), Ok(()), "{location}");
    }
    for (location, expected) in refused() {
        let error = check_location(location).unwrap_err();
        assert_eq!(error, expected, "{location}");
        assert!(
            !error.to_string().contains("hunter2"),
            "the value is never shown"
        );
    }
    for key in KEYS {
        let location = format!("https://x/lake?a=1&{key}=hunter2");
        assert_eq!(check_location(&location), Err(credential(key)), "{key}");
    }
    support::refused_before_the_manifest();
    support::sealed_manifest_holds_no_credential();
}

fn credential(key: &str) -> LocationError {
    LocationError::CredentialParameter(key.to_owned())
}

/// The helpers that unwrap.
#[cfg(test)]
mod support {
    use super::*;

    /// MG-REQ-0254.6: `seal` refuses a credential in a table or catalog location before the
    /// manifest is written, with code `MG-0202`, the JSON pointer of the member and the
    /// check, never the value.
    pub fn refused_before_the_manifest() {
        let mut in_table = manifest(&manifest_id('1'), None);
        in_table.tables[0].location = "postgres://u:hunter2@db/x".to_owned();
        let mut in_catalog = manifest(&manifest_id('1'), None);
        in_catalog.catalogs[0].location = "s3://lake/gold/?X-Amz-Security-Token=hunter2".to_owned();
        for (broken, at, check) in [
            (in_table, "/tables/0/location", "user information"),
            (in_catalog, "/catalogs/0/location", "`X-Amz-Security-Token`"),
        ] {
            let error = seal(broken, None).unwrap_err();
            assert!(
                matches!(&error, ChainError::Location { pointer, .. } if pointer == at),
                "{error:?}"
            );
            assert_eq!(error.code(), Some("MG-0202"));
            let shown = error.to_string();
            assert!(shown.contains(at) && shown.contains(check), "{shown}");
            assert!(!shown.contains("hunter2"), "the value is never shown");
        }
    }

    /// MG-REQ-0254.7: a sealed manifest holds no credential: every location in it passes
    /// every check, and its bytes hold no secret reference.
    pub fn sealed_manifest_holds_no_credential() {
        let sealed = seal(manifest(&manifest_id('1'), None), None).unwrap();
        let value: serde_json::Value = serde_json::from_slice(sealed.bytes()).unwrap();
        let locations = ["tables", "catalogs"].into_iter().flat_map(|member| {
            value[member]
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| entry["location"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        });
        for location in locations {
            assert_eq!(check_location(&location), Ok(()), "{location}");
        }
        let text = String::from_utf8(sealed.bytes().to_vec()).unwrap();
        assert!(!text.to_ascii_lowercase().contains("secret:"));
    }
}
