#[test]
fn openapi_spec_contains_expected_paths_and_security_schemes() {
    let raw =
        gulfi::server::openapi::openapi_json().expect("OpenAPI document should serialize to JSON");
    let doc: serde_json::Value =
        serde_json::from_str(&raw).expect("OpenAPI output should be valid JSON");

    assert_eq!(doc["openapi"].as_str(), Some("3.1.0"));
    assert_eq!(doc["info"]["title"].as_str(), Some("Gulfi API"));

    let paths = doc["paths"].as_object().expect("paths object");
    for expected in [
        "/api/health_check",
        "/api/auth/status",
        "/api/auth/login",
        "/api/auth/logout",
        "/api/auth/branding/logo",
        "/api/auth/branding/login-image",
        "/api/search",
        "/api/documents",
        "/api/documents/{doc}",
        "/api/ingest",
        "/api/ingest/stream",
        "/api/ingest/preview",
        "/api/{doc}/history",
        "/api/{doc}/history-full",
        "/api/{doc}/favorites",
        "/api/config",
        "/api/config/reset",
    ] {
        assert!(paths.contains_key(expected), "missing expected OpenAPI path: {expected}");
    }

    let schemes = doc["components"]["securitySchemes"].as_object().expect("securitySchemes object");
    assert!(schemes.contains_key("cookie_auth"));
    assert!(schemes.contains_key("bearer_auth"));

    let component_schemas = doc["components"]["schemas"].as_object().expect("schemas object");
    for expected in ["IngestStrategy", "IngestStreamEvent", "ApiErrorResponse"] {
        assert!(
            component_schemas.contains_key(expected),
            "missing expected OpenAPI schema: {expected}"
        );
    }
}
