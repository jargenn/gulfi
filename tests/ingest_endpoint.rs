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
use gulfi::server::routes::IngestPreview;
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
