//! A table location carries no credential (MG-REQ-0254).

use mergus_catalog::{LocationError, check_location};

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
