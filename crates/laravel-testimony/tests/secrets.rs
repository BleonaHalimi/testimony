//! No secret may reach the disk. Every secret here contains `SECRET`, so a leak anywhere in a
//! saved file is found by searching for it.

mod common;

use common::{files, recording_to, recordings};
use laravel::testing::prelude::*;
use serde_json::json;

const JWT: &str = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJTRUNSRVQifQ.SECRET-JWT-SIGNATURE";

#[laravel::test]
async fn no_secret_reaches_the_disk() {
    let directory = tempfile::tempdir().unwrap();
    let response = recording_to(directory.path())
        .post("/api/login?api_token=SECRET-QUERY&page=2")
        .header("authorization", "Bearer SECRET-REQUEST-BEARER")
        .header("cookie", "laravel_session=SECRET-REQUEST-COOKIE")
        .header("x-api-key", "SECRET-REQUEST-API-KEY")
        .header("x-trace", JWT)
        .json(json!({
            "email": "reader@example.com",
            "password": "SECRET-REQUEST-PASSWORD",
            "password_confirmation": "SECRET-REQUEST-CONFIRMATION",
            "device": { "client_secret": "SECRET-REQUEST-NESTED" },
            "keys": [{ "otp": "SECRET-REQUEST-OTP" }],
            "note": JWT,
        }))
        .await;

    // The app still works as normal: the handler got the body, and the client got the secrets.
    response.assert_ok();
    assert_eq!(response.json()["user"]["email"], "reader@example.com");
    assert_eq!(response.json()["access_token"], "SECRET-RESPONSE-ACCESS");

    let saved = files(directory.path());
    assert_eq!(saved.len(), 1);
    assert!(
        !saved[0].contains("SECRET") && !saved[0].contains("eyJ"),
        "a secret reached the disk:\n{}",
        saved[0]
    );

    // Hiding keeps everything else, so the docs still have an example.
    let recording = &recordings(directory.path())[0];
    assert_eq!(
        recording.request.query.as_deref(),
        Some("api_token=[hidden]&page=2")
    );
    let body = recording.request.body.as_ref().unwrap();
    assert_eq!(body["email"], "reader@example.com");
    assert_eq!(body["password"], "[hidden]");
    assert_eq!(recording.response.body["user"]["id"], 1);
    assert_eq!(recording.response.body["access_token"], "[hidden]");
    assert!(
        recording
            .request
            .headers
            .iter()
            .any(|(name, value)| name == "authorization" && value == "Bearer [hidden]"),
        "the scheme is kept, so the docs can say how to log in"
    );
    assert!(
        recording
            .response
            .headers
            .iter()
            .any(|(name, value)| name == "set-cookie" && value == "[hidden]")
    );
}

#[laravel::test]
async fn hides_secret_route_parameters() {
    let directory = tempfile::tempdir().unwrap();
    recording_to(directory.path())
        .post("/api/reset-password/SECRET-ROUTE-TOKEN")
        .await
        .assert_ok();

    let saved = files(directory.path());
    assert_eq!(saved.len(), 1);
    assert!(!saved[0].contains("SECRET"), "{}", saved[0]);
    let recording = &recordings(directory.path())[0];
    assert_eq!(recording.request.path, "/api/reset-password/{token}");
}
