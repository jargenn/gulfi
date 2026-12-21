use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use gulfi::ingest::{
    ColumnType, DocumentSummary, IngestReport, ensure_catalog_table, open_connection,
};
use gulfi::embeddings::EmbeddingClient;
use gulfi::server::routes::{IngestPreview, RuntimeConfig};
use gulfi::server::startup::{ServerState, build_router};
use http_body_util::BodyExt;
use moka::future::Cache;
use tower::ServiceExt;

fn test_state() -> (ServerState, std::path::PathBuf) {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    let db_path = std::env::temp_dir().join(format!("gulfi_server_test_{nanos}.db"));
    let conn = open_connection(&db_path).expect("conn");
    ensure_catalog_table(&conn).expect("catalog table");
    let state = ServerState {
        embeddings_provider: EmbeddingClient::new(
            "http://127.0.0.1:1".into(),
            "test-model".into(),
            None,
            None,
            None,
        ),
        db: Arc::new(Mutex::new(conn)),
        embeddings_cache: Cache::builder().time_to_live(Duration::from_secs(60)).build(),
        config: Arc::new(RuntimeConfig::default()),
    };
    (state, db_path)
}

fn build_multipart_body(
    boundary: &str,
    parts: &[(&str, Option<&str>, Option<&str>, &[u8])],
) -> Vec<u8> {
    let mut body = Vec::new();
    for (name, filename, content_type, data) in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        match filename {
            Some(fname) => {
                body.extend_from_slice(
                    format!(
                        "Content-Disposition: form-data; name=\"{name}\"; filename=\"{fname}\"\r\n"
                    )
                    .as_bytes(),
                );
            }
            None => {
                body.extend_from_slice(
                    format!("Content-Disposition: form-data; name=\"{name}\"\r\n").as_bytes(),
                );
            }
        }
        if let Some(ct) = content_type {
            body.extend_from_slice(format!("Content-Type: {ct}\r\n").as_bytes());
        }
        body.extend_from_slice(b"\r\n");
        body.extend_from_slice(data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

#[tokio::test]
// gulfi[verify api.ingest.multipart-roundtrip]
async fn test_ingest_csv_list_and_delete_roundtrip() {
    let (state, db_path) = test_state();
    let app = build_router(state).expect("router");

    let boundary = "----GulfiTestBoundary";
    let csv = b"email,city,bio,skills\nalice@example.com,Cordoba,Rust dev,SQLite\nbob@example.com,Mendoza,ML eng,Python\n";
    let body = build_multipart_body(
        boundary,
        &[
            ("embed_cols", None, None, b"bio,skills"),
            ("unique_cols", None, None, b"email"),
            ("name", None, None, b"candidates"),
            ("strategy", None, None, b"fts"),
            ("file", Some("people.csv"), Some("text/csv"), csv),
        ],
    );

    // 1. POST /api/ingest
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/ingest")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap();

    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);

    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let report: IngestReport = serde_json::from_slice(&bytes).expect("ingest report json");
    assert_eq!(report.document.name, "candidates");
    assert_eq!(report.files_processed, 1);
    assert_eq!(report.rows_inserted, 2);
    assert_eq!(report.fts_synced, Some(2));

    // 2. GET /api/documents immediately sees the newly ingested document (no server restart / no lock)
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/documents")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let docs: Vec<DocumentSummary> = serde_json::from_slice(&bytes).expect("docs json");
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].document.name, "candidates");
    assert_eq!(docs[0].row_count, 2);
    assert_eq!(docs[0].fts_count, 2);
    assert_eq!(docs[0].vec_count, 0);
    assert!(docs[0].size_bytes > 0);
    assert!(!docs[0].embedding_model.is_empty());
    assert!(!docs[0].updated_at.is_empty());

    // 3. DELETE /api/documents/candidates removes it
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/documents/candidates")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);

    // 4. GET /api/documents is now empty
    let resp = app
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/documents")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let docs: Vec<DocumentSummary> = serde_json::from_slice(&bytes).expect("docs json");
    assert!(docs.is_empty());

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
// gulfi[verify api.ingest.reject-missing-inputs]
async fn test_ingest_rejects_missing_embed_cols_or_files() {
    let (state, db_path) = test_state();
    let app = build_router(state).expect("router");

    let boundary = "----GulfiBadBoundary";
    let body = build_multipart_body(
        boundary,
        &[("file", Some("items.json"), Some("application/json"), br#"[{"title":"hello"}]"#)],
    );

    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/ingest")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
// gulfi[verify model.profile.csv-delimiter-and-jsonl]
async fn test_ingest_preview_profiles_semicolon_csv_and_jsonl() {
    let (state, db_path) = test_state();
    let app = build_router(state).expect("router");

    // 1. Semicolon-delimited CSV with messy headers
    let boundary = "----GulfiPreviewCsv";
    let csv = b"ID;First Name;Description\n\
                1;Alice;Senior Rust systems engineer building local hybrid search engines.\n\
                2;Bob;Machine learning engineer working on dense retrieval and embeddings.\n\
                3;Carol;Distributed database architect focused on SQLite storage formats.\n";
    let body = build_multipart_body(
        boundary,
        &[("file", Some("Team Roster.csv"), Some("text/csv"), csv)],
    );

    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/ingest/preview")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap();

    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let preview: IngestPreview = serde_json::from_slice(&bytes).expect("preview json");
    assert_eq!(preview.suggested_name, "team_roster");
    assert_eq!(preview.files, 1);
    assert_eq!(preview.profile.sampled_rows, 3);

    let col_names: Vec<&str> = preview.profile.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(col_names, vec!["id", "first_name", "description"]);

    let id_col = &preview.profile.columns[0];
    assert_eq!(id_col.raw_name, "ID");
    assert_eq!(id_col.col_type, ColumnType::Integer);
    assert!(id_col.suggested_unique);
    assert!(!id_col.suggested_embed);

    let desc_col = &preview.profile.columns[2];
    assert_eq!(desc_col.col_type, ColumnType::Text);
    assert!(desc_col.suggested_embed);
    assert_eq!(desc_col.samples.len(), 3);

    // 2. JSONL with nested object flattening
    let boundary = "----GulfiPreviewJsonl";
    let jsonl = b"{\"id\":1,\"meta\":{\"author\":\"Ada\"},\"body\":\"Hybrid search combines BM25 and cosine similarity over embeddings.\"}\n\
                  {\"id\":2,\"meta\":{\"author\":\"Grace\"},\"body\":\"SQLite FTS5 provides fast lexical ranking for full-text queries.\"}\n";
    let body = build_multipart_body(
        boundary,
        &[("file", Some("notes.jsonl"), Some("application/x-ndjson"), jsonl)],
    );

    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/ingest/preview")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap();

    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let preview: IngestPreview = serde_json::from_slice(&bytes).expect("jsonl preview json");
    assert_eq!(preview.suggested_name, "notes");
    assert_eq!(preview.profile.sampled_rows, 2);
    assert!(preview.profile.columns.iter().any(|c| c.name == "meta_author"));
    assert!(preview.profile.columns.iter().any(|c| c.name == "body" && c.suggested_embed));

    // 3. Rejects empty upload
    let boundary = "----GulfiPreviewEmpty";
    let body = build_multipart_body(boundary, &[("name", None, None, b"empty")]);
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/ingest/preview")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
async fn test_heterogeneous_batch_preview_and_include_cols_ingest() {
    let (state, db_path) = test_state();
    let app = build_router(state).expect("router");

    let csv = b"id,bio,internal_tag\n1,Rust developer,drop_me\n";
    let jsonl = b"{\"id\":2,\"summary\":\"Search architect\",\"extra\":\"keep_me\"}\n";

    // 1. Preview reports per-file profiles and schemas_differ = true
    let boundary = "----GulfiMixedPreview";
    let body = build_multipart_body(
        boundary,
        &[
            ("name", None, None, b"mixed_folder"),
            ("file", Some("people.csv"), Some("text/csv"), csv),
            ("file", Some("profiles.jsonl"), Some("application/x-ndjson"), jsonl),
        ],
    );
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/ingest/preview")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap();

    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let preview: IngestPreview = serde_json::from_slice(&bytes).expect("mixed preview json");
    assert_eq!(preview.suggested_name, "mixed_folder");
    assert_eq!(preview.files, 2);
    assert!(preview.schemas_differ);
    assert_eq!(preview.file_profiles.len(), 2);
    assert_eq!(preview.file_profiles[0].filename, "people.csv");
    assert_eq!(preview.file_profiles[1].filename, "profiles.jsonl");

    // 2. Ingest with include_cols excludes internal_tag while keeping selected union
    let boundary = "----GulfiMixedIngest";
    let body = build_multipart_body(
        boundary,
        &[
            ("name", None, None, b"mixed_folder"),
            ("embed_cols", None, None, b"bio,summary"),
            ("include_cols", None, None, b"id,bio,summary,extra"),
            ("strategy", None, None, b"fts"),
            ("file", Some("people.csv"), Some("text/csv"), csv),
            ("file", Some("profiles.jsonl"), Some("application/x-ndjson"), jsonl),
        ],
    );
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/ingest")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let report: IngestReport = serde_json::from_slice(&bytes).expect("mixed report json");
    assert_eq!(report.files_processed, 2);
    assert_eq!(report.rows_inserted, 2);
    let field_names: Vec<&str> = report.document.fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(field_names, vec!["id", "bio", "extra", "summary"]);

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
// gulfi[verify api.config.redact-secrets]
async fn test_get_runtime_config_redacts_secrets() {
    let (mut state, db_path) = test_state();
    let mut settings = gulfi::server::configuration::Settings::default();
    settings.embedding_provider.auth_token = Some(secrecy::SecretString::from("sk-super-secret"));
    settings.app_settings.port = 4123;
    state.config = Arc::new(RuntimeConfig::from_settings(&settings, 4123));

    let app = build_router(state).expect("router");
    let resp = app
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/config")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let raw = String::from_utf8_lossy(&bytes);
    assert!(!raw.contains("sk-super-secret"), "secret token leaked in /api/config");

    let cfg: RuntimeConfig = serde_json::from_slice(&bytes).expect("runtime config json");
    assert_eq!(cfg.application.port, 4123);
    assert!(cfg.embedding_provider.auth_configured);
    assert_eq!(cfg.runtime.vector_engine, "pure-rust cosine");

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
// gulfi[verify ingest.embed.vector-generation]
async fn test_ingest_endpoint_with_vector_strategy_generates_embeddings() {
    let mock_router = axum::Router::new().route(
        "/v1/embeddings",
        axum::routing::post(|axum::Json(req): axum::Json<serde_json::Value>| async move {
            let inputs = req["input"].as_array().cloned().unwrap_or_default();
            let data: Vec<serde_json::Value> = inputs
                .iter()
                .enumerate()
                .map(|(i, _)| {
                    serde_json::json!({
                        "object": "embedding",
                        "index": i,
                        "embedding": [0.1_f32 + i as f32, 0.2_f32, 0.3_f32]
                    })
                })
                .collect();
            axum::Json(serde_json::json!({
                "object": "list",
                "data": data,
                "model": "mock-embed",
                "usage": { "prompt_tokens": 2, "total_tokens": 2 }
            }))
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
    let addr = listener.local_addr().expect("mock addr");
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    let (mut state, db_path) = test_state();
    state.embeddings_provider = EmbeddingClient::new(
        format!("http://{addr}/v1/embeddings"),
        "mock-embed".into(),
        None,
        Some(3),
        None,
    );
    let app = build_router(state).expect("router");

    let csv = b"email,bio\na@x.com,Rust systems engineer\nb@x.com,Machine learning researcher\n";
    let boundary = "----GulfiVecIngest";
    let body = build_multipart_body(
        boundary,
        &[
            ("name", None, None, b"vec_devs"),
            ("embed_cols", None, None, b"bio"),
            ("strategy", None, None, b"all"),
            ("file", Some("devs.csv"), Some("text/csv"), csv),
        ],
    );

    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/ingest")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);

    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let report: IngestReport = serde_json::from_slice(&bytes).expect("ingest report json");
    assert_eq!(report.rows_inserted, 2);
    assert_eq!(report.fts_synced, Some(2));
    let vec_stats = report.vec_stats.expect("expected vec_stats for strategy=all");
    assert_eq!(vec_stats.total_inserted, 2);

    server_handle.abort();
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
// gulfi[verify api.ingest.stream-progress]
async fn test_ingest_stream_emits_real_progress_events() {
    let mock_router = axum::Router::new().route(
        "/v1/embeddings",
        axum::routing::post(|axum::Json(req): axum::Json<serde_json::Value>| async move {
            let inputs = req["input"].as_array().cloned().unwrap_or_default();
            let data: Vec<serde_json::Value> = inputs
                .iter()
                .enumerate()
                .map(|(i, _)| {
                    serde_json::json!({
                        "object": "embedding",
                        "index": i,
                        "embedding": [0.1_f32 + i as f32, 0.2_f32, 0.3_f32]
                    })
                })
                .collect();
            axum::Json(serde_json::json!({
                "object": "list",
                "data": data,
                "model": "mock-embed",
                "usage": { "prompt_tokens": 2, "total_tokens": 2 }
            }))
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
    let addr = listener.local_addr().expect("mock addr");
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    let (mut state, db_path) = test_state();
    state.embeddings_provider = EmbeddingClient::new(
        format!("http://{addr}/v1/embeddings"),
        "mock-embed".into(),
        None,
        Some(3),
        None,
    );
    let app = build_router(state).expect("router");

    let csv = b"email,bio\na@x.com,Rust systems engineer\nb@x.com,Machine learning researcher\n";
    let boundary = "----GulfiStreamIngest";
    let body = build_multipart_body(
        boundary,
        &[
            ("name", None, None, b"stream_devs"),
            ("embed_cols", None, None, b"bio"),
            ("strategy", None, None, b"all"),
            ("chunk_size", None, None, b"1"),
            ("file", Some("devs.csv"), Some("text/csv"), csv),
        ],
    );

    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/ingest/stream")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let raw = String::from_utf8(resp.into_body().collect().await.unwrap().to_bytes().to_vec())
        .expect("utf8 ndjson");
    let events: Vec<serde_json::Value> = raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("valid ndjson line"))
        .collect();

    let types: Vec<&str> = events.iter().filter_map(|e| e["type"].as_str()).collect();
    assert!(types.contains(&"file_processed"), "expected file_processed in {types:?}");
    assert!(types.contains(&"fts_started"), "expected fts_started in {types:?}");
    assert!(types.contains(&"fts_completed"), "expected fts_completed in {types:?}");
    assert!(types.contains(&"vec_started"), "expected vec_started in {types:?}");
    assert_eq!(
        types.iter().filter(|&&t| t == "vec_chunk_completed").count(),
        2,
        "expected 2 chunk completions for 2 rows with chunk_size=1: {types:?}"
    );
    assert_eq!(types.last(), Some(&"done"));

    server_handle.abort();
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
// gulfi[verify api.ingest.partial-embed-resilience]
async fn test_ingest_stream_partial_embedding_failure_still_creates_dataset() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let call_count = Arc::new(AtomicUsize::new(0));
    let call_count_route = Arc::clone(&call_count);

    let mock_router = axum::Router::new().route(
        "/v1/embeddings",
        axum::routing::post(move |axum::Json(req): axum::Json<serde_json::Value>| {
            let counter = Arc::clone(&call_count_route);
            async move {
                let n = counter.fetch_add(1, Ordering::SeqCst);
                if n > 0 {
                    return (
                        StatusCode::BAD_REQUEST,
                        axum::Json(serde_json::json!({ "error": "simulated chunk failure" })),
                    );
                }
                let inputs = req["input"].as_array().cloned().unwrap_or_default();
                let data: Vec<serde_json::Value> = inputs
                    .iter()
                    .enumerate()
                    .map(|(i, _)| {
                        serde_json::json!({
                            "object": "embedding",
                            "index": i,
                            "embedding": [0.1_f32, 0.2_f32, 0.3_f32]
                        })
                    })
                    .collect();
                (
                    StatusCode::OK,
                    axum::Json(serde_json::json!({
                        "object": "list",
                        "data": data,
                        "model": "mock-embed",
                        "usage": { "prompt_tokens": 1, "total_tokens": 1 }
                    })),
                )
            }
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
    let addr = listener.local_addr().expect("mock addr");
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    let (mut state, db_path) = test_state();
    state.embeddings_provider = EmbeddingClient::new(
        format!("http://{addr}/v1/embeddings"),
        "mock-embed".into(),
        None,
        Some(3),
        None,
    );
    let app = build_router(state).expect("router");

    let csv = b"email,bio\na@x.com,Rust engineer\nb@x.com,ML researcher\n";
    let boundary = "----GulfiPartialVec";
    let body = build_multipart_body(
        boundary,
        &[
            ("name", None, None, b"partial_devs"),
            ("embed_cols", None, None, b"bio"),
            ("strategy", None, None, b"all"),
            ("chunk_size", None, None, b"1"),
            ("concurrency", None, None, b"1"),
            ("file", Some("devs.csv"), Some("text/csv"), csv),
        ],
    );

    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/ingest/stream")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let raw = String::from_utf8(resp.into_body().collect().await.unwrap().to_bytes().to_vec())
        .expect("utf8 ndjson");
    let done = raw
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find(|e| e["type"] == "done")
        .expect("expected done event even when one chunk fails");

    let report: IngestReport =
        serde_json::from_value(done["report"].clone()).expect("valid IngestReport");
    assert_eq!(report.rows_inserted, 2);
    assert_eq!(report.fts_synced, Some(2));
    let vec_stats = report.vec_stats.expect("vec_stats present");
    assert_eq!(vec_stats.total_inserted, 1);
    assert_eq!(vec_stats.failed_chunks, 1);
    assert_eq!(vec_stats.errors.len(), 1);

    server_handle.abort();
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}
