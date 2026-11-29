//! A table location carries no credential (MG-REQ-0254).

#[cfg(test)]
mod common;

use common::{manifest, manifest_id};
use mergus_catalog::{ChainError, LocationError, check_location, seal};

#[test]
fn mg_req_0254_location_has_no_credentials() {
    for location in [
        "s3://bucket/gold/orders/",
        "/data/lake/gold",
        "ducklake:metadata.ducklake",
        "postgres://db.example.com:5432/shop?sslmode=require",
        "https://storage.example.com/lake/orders?versionId=3",
    ] {
        assert_eq!(check_location(location), Ok(()), "{location}");
    }
    for (location, expected) in [
        ("postgres://user:hunter2@db/shop", LocationError::UserInfo),
        ("s3://AKIA123@bucket/gold", LocationError::UserInfo),
        ("secret:warehouse", LocationError::SecretReference),
        (
            "postgres://db/shop?password=secret:pg",
            LocationError::SecretReference,
        ),
        (
            "postgres://db/shop?password=hunter2",
            LocationError::CredentialParameter("password".to_owned()),
        ),
        (
            "https://acct.blob.example.com/lake?sv=2024&sig=abc",
            LocationError::CredentialParameter("sig".to_owned()),
        ),
        (
            "s3://bucket/key?X-Amz-Security-Token=abc",
            LocationError::CredentialParameter("X-Amz-Security-Token".to_owned()),
        ),
    ] {
        let error = check_location(location).unwrap_err();
        assert_eq!(error, expected, "{location}");
        assert!(
            !error.to_string().contains("hunter2"),
            "the value is never shown"
        );
    }
}

#[test]
fn mg_req_0254_seal_refuses_a_credential_in_a_location() {
    let mut in_table = manifest(&manifest_id('1'), None);
    in_table.tables[0].location = "postgres://u:p@db/x".to_owned();
    let mut in_catalog = manifest(&manifest_id('1'), None);
    in_catalog.catalogs[0].location = "s3://lake/gold/?X-Amz-Security-Token=p".to_owned();
    for (broken, at) in [
        (in_table, "/tables/0/location"),
        (in_catalog, "/catalogs/0/location"),
    ] {
        let error = seal(broken, None).unwrap_err();
        assert!(
            matches!(&error, ChainError::Location { pointer, .. } if pointer == at),
            "{error:?}"
        );
        assert!(
            !error.to_string().contains("u:p"),
            "the value is never shown"
        );
    }
}
