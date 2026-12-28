#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use expect_test::{Expect, expect};
use gulfi::embeddings::EmbeddingClient;
use gulfi::ingest::{
    DIMENSION, Filetype, IngestOptions, IngestSource, IngestStrategy, MEMORY_DB_PATH, NamedBytes,
    ensure_catalog_table, ingest, open_connection,
};
use gulfi::query::{Filter, FilterOp, Query};
use gulfi::server::{
    search::{StreamSearch, build_fts_match_expr, execute_search},
    startup::{ServerState, build_router},
};
use gulfi::types::SearchStrategy;
use gulfi::vector::encode_f32_le;
use http_body_util::BodyExt;
use moka::future::Cache;
use tower::ServiceExt;

fn check(actual: &(impl std::fmt::Display + ?Sized), expect: &Expect) {
    let actual = actual.to_string();
    expect.assert_eq(&actual);
}

#[test]
// gulfi[verify search.fts.escape-and-phrases]
fn test_fts_match_expr_escaping_and_phrases() {
    check(&build_fts_match_expr("rust sqlite"), &expect![[r#""rust"* AND "sqlite"*"#]]);
    check(
        &build_fts_match_expr(r#""exact phrase" rust"#),
        &expect![[r#""exact phrase" AND "rust"*"#]],
    );
    check(&build_fts_match_expr(r#"a"b"#), &expect![[r#""a"* AND "b""#]]);
}

#[test]
// gulfi[verify search.fts.numeric-operators]
fn test_fts_query_numeric_ranges_and_operators() {
    let mut conn = open_connection(MEMORY_DB_PATH).expect("memory db");
    let csv = b"email,city,age,status,bio\n\
a@x.com,Cordoba,8,active,Rust developer with SQLite\n\
b@x.com,Cordoba,25,active,Rust systems and SQLite engine\n\
c@x.com,Cordoba,100,archived,Rust and SQLite veteran\n\
d@x.com,Mendoza,100,active,Rust and SQLite architect\n"
        .to_vec();

    let report = ingest(
        &mut conn,
        IngestSource::Bytes(NamedBytes {
            name: "people.csv".into(),
            filetype: Filetype::Csv,
            data: csv,
        }),
        &IngestOptions {
            name: Some("people".into()),
            embed_cols: vec!["bio".into()],
            unique_cols: vec!["email".into()],
            strategy: IngestStrategy::Fts,
            ..Default::default()
        },
        None,
        None,
    )
    .expect("ingest");

    // Numeric comparison: age > 9 must match 25 and 100 (lexicographically '100' < '9'!)
    // Also test != archived and non-adjacent multi-word FTS ("rust sqlite")
    let query = Query::from_raw(
        "rust sqlite",
        vec![
            Filter { field: "age".into(), op: FilterOp::Gt, value: "9".into() },
            Filter { field: "status".into(), op: FilterOp::Neq, value: "archived".into() },
            Filter { field: "city".into(), op: FilterOp::Eq, value: "cordoba".into() },
        ],
    )
    .expect("query");

    let search = StreamSearch {
        document: report.document,
        raw_query: "rust".to_owned(),
        query,
        strategy: SearchStrategy::Fts,
        k_neighbors: 10,
        weight_fts: 0.5,
        weight_vec: 0.5,
        limit: 50,
    };

    let result = execute_search(&conn, &search, None).expect("execute_search");
    let email_idx = result.columns.iter().position(|c| c == "email").expect("email column");
    let emails: Vec<&str> = result.rows.iter().map(|row| row[email_idx].as_str()).collect();

    assert_eq!(emails, vec!["b@x.com"]);
}

#[test]
// gulfi[verify search.hybrid.rrf-prefilter]
fn test_rrf_prefilter_and_scores() {
    let mut conn = open_connection(MEMORY_DB_PATH).expect("memory db");
    let csv = b"email,city,bio\n\
close_other@x.com,Mendoza,unrelated text\n\
match_target@x.com,Cordoba,Rust SQLite search\n\
another@x.com,Salta,completely different topic\n"
        .to_vec();

    let report = ingest(
        &mut conn,
        IngestSource::Bytes(NamedBytes {
            name: "people.csv".into(),
            filetype: Filetype::Csv,
            data: csv,
        }),
        &IngestOptions {
            name: Some("people".into()),
            embed_cols: vec!["bio".into()],
            unique_cols: vec!["email".into()],
            strategy: IngestStrategy::Fts,
            ..Default::default()
        },
        None,
        None,
    )
    .expect("ingest");

    // Row 1 (Mendoza) has an identical vector to query [1, 0, ...],
    // Row 2 (Cordoba) has a different vector [0, 1, ...].
    // With k=1 and filter city = Cordoba, pre-filtering MUST still return Row 2!
    let mut v1 = vec![0.0_f32; DIMENSION];
    v1[0] = 1.0;
    let mut v2 = vec![0.0_f32; DIMENSION];
    v2[1] = 1.0;

    conn.execute(
        "INSERT INTO vec_people(row_id, vec_input_embedding) VALUES (1, ?1), (2, ?2)",
        rusqlite::params![encode_f32_le(&v1), encode_f32_le(&v2)],
    )
    .expect("insert vectors");

    let query = Query::from_raw(
        "rust",
        vec![Filter { field: "city".into(), op: FilterOp::Eq, value: "Cordoba".into() }],
    )
    .expect("query");

    let search = StreamSearch {
        document: report.document,
        raw_query: "rust".to_owned(),
        query,
        strategy: SearchStrategy::ReciprocalRankFusion,
        k_neighbors: 1,
        weight_fts: 0.5,
        weight_vec: 0.5,
        limit: 10,
    };

    let result = execute_search(&conn, &search, Some(Arc::new(v1))).expect("execute_rrf_search");
    assert_eq!(
        result.columns,
        vec![
            "score",
            "email",
            "city",
            "bio",
            "input",
            "vec_rank",
            "fts_rank",
            "vec_distance",
            "fts_score"
        ]
    );
    assert_eq!(result.rows.len(), 1);

    let row = &result.rows[0];
    let score: f64 = row[0].parse().expect("score float");
    assert_eq!(row[1], "match_target@x.com");
    let vec_distance: f64 = row[7].parse().expect("vec_distance float");
    let fts_score: f64 = row[8].parse().expect("fts_score float");
    assert!(score > 0.0, "score must be positive");
    assert!((vec_distance - 1.0).abs() < 1e-3, "orthogonal vectors must have cosine distance 1.0");
    assert!(fts_score > 0.0, "fts_score must be positive");
}

#[tokio::test]
// gulfi[verify api.search.sse-stream]
async fn test_http_search_sse_with_structured_filters_and_matching_metadata() {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    let db_path = std::env::temp_dir().join(format!("gulfi_search_sse_{nanos}.db"));
    let mut conn = open_connection(&db_path).expect("conn");
    ensure_catalog_table(&conn).expect("catalog");
    ingest(
        &mut conn,
        IngestSource::Bytes(NamedBytes {
            name: "devs.csv".into(),
            filetype: Filetype::Csv,
            data: b"email,age,bio\na@x.com,30,Rust and SQLite developer\nb@x.com,18,Rust student\n"
                .to_vec(),
        }),
        &IngestOptions {
            name: Some("devs".into()),
            embed_cols: vec!["bio".into()],
            unique_cols: vec!["email".into()],
            strategy: IngestStrategy::Fts,
            ..Default::default()
        },
        None,
        None,
    )
    .expect("ingest");

    let state = ServerState {
        embeddings_provider: Arc::new(RwLock::new(EmbeddingClient::new(
            "http://127.0.0.1:1".into(),
            "test-model".into(),
            None,
            None,
            None,
        ))),
        db: Arc::new(Mutex::new(conn)),
        read_pool: None,
        embeddings_cache: Cache::builder().time_to_live(Duration::from_secs(60)).build(),
        settings: Arc::new(RwLock::new(gulfi::server::configuration::Settings::default())),
        config: Arc::new(RwLock::new(gulfi::server::routes::RuntimeConfig::default())),
        config_path: std::env::temp_dir().join(format!("gulfi_search_cfg_{nanos}.yml")),
        auth: gulfi::server::routes::AuthRuntime::default(),
        branding: gulfi::server::routes::BrandingRuntime::default(),
        tls_enabled: false,
        ingest_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
    };
    let app = build_router(state).expect("router");

    // Structured filters JSON + query with comma & quotes
    let filters_json = serde_urlencoded::to_string([
        ("document", "devs"),
        ("query", "rust, sqlite"),
        ("strategy", "Fts"),
        ("peso_fts", "1.0"),
        ("peso_semantic", "0.0"),
        ("k", "10"),
        ("filters", r#"[{"field":"AGE","op":"gte","value":"25"}]"#),
    ])
    .expect("encode query");

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!("/api/search?{filters_json}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body = String::from_utf8(resp.into_body().collect().await.unwrap().to_bytes().to_vec())
        .expect("utf8 json");

    let payload: serde_json::Value = serde_json::from_str(&body).expect("valid search json");

    let meta_cols = payload["columns"].as_array().expect("columns array");
    let rows = payload["rows"].as_array().expect("rows array");

    assert_eq!(rows.len(), 1);
    let first_row = rows[0].as_array().expect("row cells");

    let hist_resp = app
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/devs/history-full")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(hist_resp.status(), StatusCode::OK);
    let hist_body =
        String::from_utf8(hist_resp.into_body().collect().await.unwrap().to_bytes().to_vec())
            .expect("utf8 history");
    assert!(hist_body.contains("rust"), "expected recorded search in history: {hist_body}");
    assert!(hist_body.contains("\"doc\":\"devs\""), "expected doc field in history: {hist_body}");
    assert_eq!(
        meta_cols.len(),
        first_row.len(),
        "Metadata columns must match exact SQL result columns"
    );
    assert!(first_row.iter().any(|c| c == "a@x.com"));
    assert!(!body.contains("Tipo de dato desconocido"));

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
// gulfi[verify api.search.invalid-filters-path]
async fn test_invalid_filters_json_reports_field_path() {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    let db_path = std::env::temp_dir().join(format!("gulfi_search_bad_filter_{nanos}.db"));
    let mut conn = open_connection(&db_path).expect("conn");
    ensure_catalog_table(&conn).expect("catalog");
    ingest(
        &mut conn,
        IngestSource::Bytes(NamedBytes {
            name: "devs.csv".into(),
            filetype: Filetype::Csv,
            data: b"email,bio\na@x.com,Rust\n".to_vec(),
        }),
        &IngestOptions {
            name: Some("devs".into()),
            embed_cols: vec!["bio".into()],
            strategy: IngestStrategy::Fts,
            ..Default::default()
        },
        None,
        None,
    )
    .expect("ingest");

    let state = ServerState {
        embeddings_provider: Arc::new(RwLock::new(EmbeddingClient::new(
            "http://127.0.0.1:1".into(),
            "test-model".into(),
            None,
            None,
            None,
        ))),
        db: Arc::new(Mutex::new(conn)),
        read_pool: None,
        embeddings_cache: Cache::builder().time_to_live(Duration::from_secs(60)).build(),
        settings: Arc::new(RwLock::new(gulfi::server::configuration::Settings::default())),
        config: Arc::new(RwLock::new(gulfi::server::routes::RuntimeConfig::default())),
        config_path: std::env::temp_dir().join(format!("gulfi_search_cfg_{nanos}.yml")),
        auth: gulfi::server::routes::AuthRuntime::default(),
        branding: gulfi::server::routes::BrandingRuntime::default(),
        tls_enabled: false,
        ingest_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
    };
    let app = build_router(state).expect("router");

    let qs = serde_urlencoded::to_string([
        ("document", "devs"),
        ("query", "rust"),
        ("strategy", "Fts"),
        ("peso_fts", "1.0"),
        ("peso_semantic", "0.0"),
        ("k", "10"),
        ("filters", r#"[{"field":"email","op":"bogus","value":"a"}]"#),
    ])
    .expect("encode query");

    let resp = app
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!("/api/search?{qs}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let status = resp.status();
    let body = String::from_utf8(resp.into_body().collect().await.unwrap().to_bytes().to_vec())
        .expect("utf8 error json");
    let mut err_json: serde_json::Value = serde_json::from_str(&body).expect("valid error json");
    err_json.as_object_mut().expect("json object").remove("date");
    check(
        &format!("{status}\n{}", serde_json::to_string_pretty(&err_json).expect("pretty json")),
        &expect![[r#"
            400 Bad Request
            {
              "code": "invalid_input",
              "err": "Invalid 'filters' JSON at '[0].op': unknown variant `bogus`, expected one of `contains`, `eq`, `neq`, `gt`, `gte`, `lt`, `lte` at line 1 column 30"
            }"#]],
    );

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}
