#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use expect_test::{Expect, expect};
use gulfi::embeddings::EmbeddingClient;
use gulfi::ingest::{DocumentSummary, ensure_catalog_table, open_connection};
use gulfi::server::routes::{
    AuthRuntime, AuthStatusResponse, IngestPreview, RuntimeConfig, UpdateConfigResponse,
};
use gulfi::server::startup::{ServerState, build_router};
use http_body_util::BodyExt;
use moka::future::Cache;
use tower::ServiceExt;

fn check(actual: &(impl std::fmt::Display + ?Sized), expect: &Expect) {
    let actual = actual.to_string();
    expect.assert_eq(&actual);
}

fn strip_timings(val: &mut serde_json::Value) {
    if let Some(obj) = val.as_object_mut() {
        obj.remove("elapsed_ms");
        obj.remove("time_elapsed");
        obj.remove("average");
        for v in obj.values_mut() {
            strip_timings(v);
        }
    } else if let Some(arr) = val.as_array_mut() {
        for v in arr {
            strip_timings(v);
        }
    }
}

fn test_state() -> (ServerState, std::path::PathBuf) {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    let db_path = std::env::temp_dir().join(format!("gulfi_server_test_{nanos}.db"));
    let config_path = std::env::temp_dir().join(format!("gulfi_server_cfg_{nanos}.yml"));
    let conn = open_connection(&db_path).expect("conn");
    ensure_catalog_table(&conn).expect("catalog table");
    let settings = gulfi::server::configuration::Settings::default();
    let runtime_cfg =
        RuntimeConfig::from_settings(&settings, settings.app_settings.port, &config_path);
    let read_pool = gulfi::server::startup::ReadPool::open(&db_path, 2).expect("read pool");
    let state = ServerState {
        embeddings_provider: Arc::new(RwLock::new(EmbeddingClient::new(
            "http://127.0.0.1:1".into(),
            "test-model".into(),
            None,
            None,
            None,
        ))),
        db: Arc::new(Mutex::new(conn)),
        read_pool,
        embeddings_cache: Cache::builder().time_to_live(Duration::from_secs(60)).build(),
        settings: Arc::new(RwLock::new(settings)),
        config: Arc::new(RwLock::new(runtime_cfg)),
        config_path,
        auth: AuthRuntime::default(),
        branding: gulfi::server::routes::BrandingRuntime::default(),
        tls_enabled: false,
        ingest_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
    };
    (state, db_path)
}

type MultipartPart<'a> = (&'a str, Option<&'a str>, Option<&'a str>, &'a [u8]);

fn build_multipart_body(boundary: &str, parts: &[MultipartPart<'_>]) -> Vec<u8> {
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
            ("search_fields", None, None, b"bio,skills"),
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
    let mut report: serde_json::Value = serde_json::from_slice(&bytes).expect("ingest report json");
    strip_timings(&mut report);
    check(
        &serde_json::to_string_pretty(&report).expect("pretty json"),
        &expect![[r#"
            {
              "document": {
                "fields": [
                  {
                    "name": "email",
                    "unique": true,
                    "vec_input": false
                  },
                  {
                    "name": "city",
                    "unique": false,
                    "vec_input": false
                  },
                  {
                    "name": "bio",
                    "unique": false,
                    "vec_input": true
                  },
                  {
                    "name": "skills",
                    "unique": false,
                    "vec_input": true
                  }
                ],
                "name": "candidates"
              },
              "files_processed": 1,
              "fts_synced": 2,
              "rows_inserted": 2,
              "vec_stats": null
            }"#]],
    );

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
    assert_ne!(docs[0].embedding_model, "");
    assert_ne!(docs[0].updated_at, "");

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
    assert_eq!(docs, [] as [gulfi::ingest::DocumentSummary; 0]);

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
    let body =
        build_multipart_body(boundary, &[("file", Some("Team Roster.csv"), Some("text/csv"), csv)]);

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
    check(
        &serde_json::to_string_pretty(&preview).expect("pretty json"),
        &expect![[r#"
            {
              "suggested_name": "team_roster",
              "files": 1,
              "profile": {
                "sampled_rows": 3,
                "columns": [
                  {
                    "raw_name": "ID",
                    "name": "id",
                    "col_type": "integer",
                    "non_null_count": 3,
                    "distinct_count": 3,
                    "avg_chars": 1.0,
                    "avg_words": 1.0,
                    "samples": [
                      "1",
                      "2",
                      "3"
                    ],
                    "suggested_embed": false,
                    "suggested_unique": true
                  },
                  {
                    "raw_name": "First Name",
                    "name": "first_name",
                    "col_type": "text",
                    "non_null_count": 3,
                    "distinct_count": 3,
                    "avg_chars": 4.3333335,
                    "avg_words": 1.0,
                    "samples": [
                      "Alice",
                      "Bob",
                      "Carol"
                    ],
                    "suggested_embed": false,
                    "suggested_unique": true
                  },
                  {
                    "raw_name": "Description",
                    "name": "description",
                    "col_type": "text",
                    "non_null_count": 3,
                    "distinct_count": 3,
                    "avg_chars": 66.333336,
                    "avg_words": 8.666667,
                    "samples": [
                      "Senior Rust systems engineer building local hybrid search engines.",
                      "Machine learning engineer working on dense retrieval and embeddings.",
                      "Distributed database architect focused on SQLite storage formats."
                    ],
                    "suggested_embed": true,
                    "suggested_unique": false
                  }
                ]
              },
              "file_profiles": [
                {
                  "filename": "Team Roster.csv",
                  "filetype": "csv",
                  "sampled_rows": 3,
                  "columns": [
                    {
                      "raw_name": "ID",
                      "name": "id",
                      "col_type": "integer",
                      "non_null_count": 3,
                      "distinct_count": 3,
                      "avg_chars": 1.0,
                      "avg_words": 1.0,
                      "samples": [
                        "1",
                        "2",
                        "3"
                      ],
                      "suggested_embed": false,
                      "suggested_unique": true
                    },
                    {
                      "raw_name": "First Name",
                      "name": "first_name",
                      "col_type": "text",
                      "non_null_count": 3,
                      "distinct_count": 3,
                      "avg_chars": 4.3333335,
                      "avg_words": 1.0,
                      "samples": [
                        "Alice",
                        "Bob",
                        "Carol"
                      ],
                      "suggested_embed": false,
                      "suggested_unique": true
                    },
                    {
                      "raw_name": "Description",
                      "name": "description",
                      "col_type": "text",
                      "non_null_count": 3,
                      "distinct_count": 3,
                      "avg_chars": 66.333336,
                      "avg_words": 8.666667,
                      "samples": [
                        "Senior Rust systems engineer building local hybrid search engines.",
                        "Machine learning engineer working on dense retrieval and embeddings.",
                        "Distributed database architect focused on SQLite storage formats."
                      ],
                      "suggested_embed": true,
                      "suggested_unique": false
                    }
                  ]
                }
              ],
              "schemas_differ": false
            }"#]],
    );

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
    check(
        &serde_json::to_string_pretty(&preview).expect("pretty json"),
        &expect![[r#"
            {
              "suggested_name": "notes",
              "files": 1,
              "profile": {
                "sampled_rows": 2,
                "columns": [
                  {
                    "raw_name": "body",
                    "name": "body",
                    "col_type": "text",
                    "non_null_count": 2,
                    "distinct_count": 2,
                    "avg_chars": 65.0,
                    "avg_words": 9.0,
                    "samples": [
                      "Hybrid search combines BM25 and cosine similarity over embeddings.",
                      "SQLite FTS5 provides fast lexical ranking for full-text queries."
                    ],
                    "suggested_embed": true,
                    "suggested_unique": false
                  },
                  {
                    "raw_name": "id",
                    "name": "id",
                    "col_type": "integer",
                    "non_null_count": 2,
                    "distinct_count": 2,
                    "avg_chars": 1.0,
                    "avg_words": 1.0,
                    "samples": [
                      "1",
                      "2"
                    ],
                    "suggested_embed": false,
                    "suggested_unique": true
                  },
                  {
                    "raw_name": "meta.author",
                    "name": "meta_author",
                    "col_type": "text",
                    "non_null_count": 2,
                    "distinct_count": 2,
                    "avg_chars": 4.0,
                    "avg_words": 1.0,
                    "samples": [
                      "Ada",
                      "Grace"
                    ],
                    "suggested_embed": false,
                    "suggested_unique": true
                  }
                ]
              },
              "file_profiles": [
                {
                  "filename": "notes.jsonl",
                  "filetype": "jsonl",
                  "sampled_rows": 2,
                  "columns": [
                    {
                      "raw_name": "body",
                      "name": "body",
                      "col_type": "text",
                      "non_null_count": 2,
                      "distinct_count": 2,
                      "avg_chars": 65.0,
                      "avg_words": 9.0,
                      "samples": [
                        "Hybrid search combines BM25 and cosine similarity over embeddings.",
                        "SQLite FTS5 provides fast lexical ranking for full-text queries."
                      ],
                      "suggested_embed": true,
                      "suggested_unique": false
                    },
                    {
                      "raw_name": "id",
                      "name": "id",
                      "col_type": "integer",
                      "non_null_count": 2,
                      "distinct_count": 2,
                      "avg_chars": 1.0,
                      "avg_words": 1.0,
                      "samples": [
                        "1",
                        "2"
                      ],
                      "suggested_embed": false,
                      "suggested_unique": true
                    },
                    {
                      "raw_name": "meta.author",
                      "name": "meta_author",
                      "col_type": "text",
                      "non_null_count": 2,
                      "distinct_count": 2,
                      "avg_chars": 4.0,
                      "avg_words": 1.0,
                      "samples": [
                        "Ada",
                        "Grace"
                      ],
                      "suggested_embed": false,
                      "suggested_unique": true
                    }
                  ]
                }
              ],
              "schemas_differ": false
            }"#]],
    );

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
    check(
        &serde_json::to_string_pretty(&preview).expect("pretty json"),
        &expect![[r#"
            {
              "suggested_name": "mixed_folder",
              "files": 2,
              "profile": {
                "sampled_rows": 2,
                "columns": [
                  {
                    "raw_name": "id",
                    "name": "id",
                    "col_type": "integer",
                    "non_null_count": 2,
                    "distinct_count": 2,
                    "avg_chars": 1.0,
                    "avg_words": 1.0,
                    "samples": [
                      "1",
                      "2"
                    ],
                    "suggested_embed": false,
                    "suggested_unique": true
                  },
                  {
                    "raw_name": "bio",
                    "name": "bio",
                    "col_type": "text",
                    "non_null_count": 1,
                    "distinct_count": 1,
                    "avg_chars": 14.0,
                    "avg_words": 2.0,
                    "samples": [
                      "Rust developer"
                    ],
                    "suggested_embed": false,
                    "suggested_unique": true
                  },
                  {
                    "raw_name": "internal_tag",
                    "name": "internal_tag",
                    "col_type": "text",
                    "non_null_count": 1,
                    "distinct_count": 1,
                    "avg_chars": 7.0,
                    "avg_words": 1.0,
                    "samples": [
                      "drop_me"
                    ],
                    "suggested_embed": false,
                    "suggested_unique": true
                  },
                  {
                    "raw_name": "extra",
                    "name": "extra",
                    "col_type": "text",
                    "non_null_count": 1,
                    "distinct_count": 1,
                    "avg_chars": 7.0,
                    "avg_words": 1.0,
                    "samples": [
                      "keep_me"
                    ],
                    "suggested_embed": false,
                    "suggested_unique": true
                  },
                  {
                    "raw_name": "summary",
                    "name": "summary",
                    "col_type": "text",
                    "non_null_count": 1,
                    "distinct_count": 1,
                    "avg_chars": 16.0,
                    "avg_words": 2.0,
                    "samples": [
                      "Search architect"
                    ],
                    "suggested_embed": false,
                    "suggested_unique": true
                  }
                ]
              },
              "file_profiles": [
                {
                  "filename": "people.csv",
                  "filetype": "csv",
                  "sampled_rows": 1,
                  "columns": [
                    {
                      "raw_name": "id",
                      "name": "id",
                      "col_type": "integer",
                      "non_null_count": 1,
                      "distinct_count": 1,
                      "avg_chars": 1.0,
                      "avg_words": 1.0,
                      "samples": [
                        "1"
                      ],
                      "suggested_embed": false,
                      "suggested_unique": true
                    },
                    {
                      "raw_name": "bio",
                      "name": "bio",
                      "col_type": "text",
                      "non_null_count": 1,
                      "distinct_count": 1,
                      "avg_chars": 14.0,
                      "avg_words": 2.0,
                      "samples": [
                        "Rust developer"
                      ],
                      "suggested_embed": false,
                      "suggested_unique": true
                    },
                    {
                      "raw_name": "internal_tag",
                      "name": "internal_tag",
                      "col_type": "text",
                      "non_null_count": 1,
                      "distinct_count": 1,
                      "avg_chars": 7.0,
                      "avg_words": 1.0,
                      "samples": [
                        "drop_me"
                      ],
                      "suggested_embed": false,
                      "suggested_unique": true
                    }
                  ]
                },
                {
                  "filename": "profiles.jsonl",
                  "filetype": "jsonl",
                  "sampled_rows": 1,
                  "columns": [
                    {
                      "raw_name": "extra",
                      "name": "extra",
                      "col_type": "text",
                      "non_null_count": 1,
                      "distinct_count": 1,
                      "avg_chars": 7.0,
                      "avg_words": 1.0,
                      "samples": [
                        "keep_me"
                      ],
                      "suggested_embed": false,
                      "suggested_unique": true
                    },
                    {
                      "raw_name": "id",
                      "name": "id",
                      "col_type": "integer",
                      "non_null_count": 1,
                      "distinct_count": 1,
                      "avg_chars": 1.0,
                      "avg_words": 1.0,
                      "samples": [
                        "2"
                      ],
                      "suggested_embed": false,
                      "suggested_unique": true
                    },
                    {
                      "raw_name": "summary",
                      "name": "summary",
                      "col_type": "text",
                      "non_null_count": 1,
                      "distinct_count": 1,
                      "avg_chars": 16.0,
                      "avg_words": 2.0,
                      "samples": [
                        "Search architect"
                      ],
                      "suggested_embed": false,
                      "suggested_unique": true
                    }
                  ]
                }
              ],
              "schemas_differ": true
            }"#]],
    );

    // 2. Ingest with include_cols excludes internal_tag while keeping selected union
    let boundary = "----GulfiMixedIngest";
    let body = build_multipart_body(
        boundary,
        &[
            ("name", None, None, b"mixed_folder"),
            ("search_fields", None, None, b"bio,summary"),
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
    let mut report: serde_json::Value = serde_json::from_slice(&bytes).expect("mixed report json");
    strip_timings(&mut report);
    check(
        &serde_json::to_string_pretty(&report).expect("pretty json"),
        &expect![[r#"
            {
              "document": {
                "fields": [
                  {
                    "name": "id",
                    "unique": false,
                    "vec_input": false
                  },
                  {
                    "name": "bio",
                    "unique": false,
                    "vec_input": true
                  },
                  {
                    "name": "extra",
                    "unique": false,
                    "vec_input": false
                  },
                  {
                    "name": "summary",
                    "unique": false,
                    "vec_input": true
                  }
                ],
                "name": "mixed_folder"
              },
              "files_processed": 2,
              "fts_synced": 2,
              "rows_inserted": 2,
              "vec_stats": null
            }"#]],
    );

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
// gulfi[verify api.config.redact-secrets]
async fn test_get_runtime_config_redacts_secrets() {
    let (state, db_path) = test_state();
    let mut settings = gulfi::server::configuration::Settings::default();
    settings.embedding_provider.auth_token = Some(secrecy::SecretString::from("sk-super-secret"));
    settings.app_settings.port = 4123;
    *state.config.write().unwrap() =
        RuntimeConfig::from_settings(&settings, 4123, &state.config_path);
    *state.settings.write().unwrap() = settings;

    let app = build_router(state).expect("router");
    let resp = app
        .oneshot(
            Request::builder().method(Method::GET).uri("/api/config").body(Body::empty()).unwrap(),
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

    let (state, db_path) = test_state();
    *state.embeddings_provider.write().unwrap() = EmbeddingClient::new(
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
            ("search_fields", None, None, b"bio"),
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
    let mut report: serde_json::Value = serde_json::from_slice(&bytes).expect("ingest report json");
    strip_timings(&mut report);
    check(
        &serde_json::to_string_pretty(&report).expect("pretty json"),
        &expect![[r#"
            {
              "document": {
                "fields": [
                  {
                    "name": "email",
                    "unique": false,
                    "vec_input": false
                  },
                  {
                    "name": "bio",
                    "unique": false,
                    "vec_input": true
                  }
                ],
                "name": "vec_devs"
              },
              "files_processed": 1,
              "fts_synced": 2,
              "rows_inserted": 2,
              "vec_stats": {
                "errors": [],
                "failed_chunks": 0,
                "total_inserted": 2
              }
            }"#]],
    );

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

    let (state, db_path) = test_state();
    *state.embeddings_provider.write().unwrap() = EmbeddingClient::new(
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
            ("search_fields", None, None, b"bio"),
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
    let types: Vec<String> = raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).expect("valid ndjson line");
            v["type"].as_str().unwrap_or("<missing>").to_owned()
        })
        .collect();
    check(
        &types.join("\n"),
        &expect![[r"
            file_processed
            fts_started
            fts_completed
            vec_started
            vec_chunk_completed
            vec_chunk_completed
            done"]],
    );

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

    let (state, db_path) = test_state();
    *state.embeddings_provider.write().unwrap() = EmbeddingClient::new(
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
            ("search_fields", None, None, b"bio"),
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

    let mut report = done["report"].clone();
    strip_timings(&mut report);
    check(
        &serde_json::to_string_pretty(&report)
            .expect("pretty json")
            .replace(&addr.to_string(), "127.0.0.1:<PORT>"),
        &expect![[r#"
            {
              "document": {
                "fields": [
                  {
                    "name": "email",
                    "unique": false,
                    "vec_input": false
                  },
                  {
                    "name": "bio",
                    "unique": false,
                    "vec_input": true
                  }
                ],
                "name": "partial_devs"
              },
              "files_processed": 1,
              "fts_synced": 2,
              "rows_inserted": 2,
              "vec_stats": {
                "errors": [
                  "chunk 1: Request failed: HTTP status client error (400 Bad Request) for url (http://127.0.0.1:<PORT>/v1/embeddings) 400 Bad Request -> {\"error\":\"simulated chunk failure\"}"
                ],
                "failed_chunks": 1,
                "total_inserted": 1
              }
            }"#]],
    );

    server_handle.abort();
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
async fn test_update_and_reset_config_persists_yaml_and_updates_live_state() {
    let (state, db_path) = test_state();
    let config_path = state.config_path.clone();
    let app = build_router(state).expect("router");

    // 1. PUT /api/config updates YAML file, live embedding client, and redacts auth_token
    let update_body = serde_json::json!({
        "application": {
            "name": "gulfi-vps",
            "host": "0.0.0.0",
            "port": 4040,
            "log_level": "debug",
            "log_file": "./custom.log",
            "open_browser": false
        },
        "database": {
            "path": "./custom.db"
        },
        "embedding_provider": {
            "endpoint_url": "https://example.com/v1/embeddings",
            "model": "custom-embed-model",
            "auth_token": "sk-new-secret-value",
            "clear_auth_token": false,
            "dimensions": 768,
            "encoding_format": "float",
            "chunk_size": 128,
            "concurrency": 2,
            "base_delay_secs": 5
        }
    });

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/config")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(update_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let raw = String::from_utf8_lossy(&bytes);
    assert!(!raw.contains("sk-new-secret-value"), "secret token leaked in PUT /api/config");

    let updated: UpdateConfigResponse = serde_json::from_slice(&bytes).expect("update response");
    assert!(updated.restart_required);
    assert_eq!(updated.config.application.name, "gulfi-vps");
    assert_eq!(updated.config.application.host, "0.0.0.0");
    assert_eq!(updated.config.application.port, 4040);
    assert_eq!(updated.config.embedding_provider.model, "custom-embed-model");
    assert!(updated.config.embedding_provider.auth_configured);
    assert_eq!(updated.config.embedding_provider.dimensions, 768);

    // Reloading the written YAML file from disk matches updated values
    let on_disk = gulfi::server::configuration::get_configuration_from(Some(&config_path))
        .expect("reload written config");
    assert_eq!(on_disk.app_settings.port, 4040);
    assert_eq!(on_disk.embedding_provider.model, "custom-embed-model");
    assert!(on_disk.embedding_provider.auth_token.is_some());

    // 2. Saving again with empty auth_token preserves the existing token and does not need restart
    let preserve_body = serde_json::json!({
        "application": {
            "name": "gulfi-vps",
            "host": "0.0.0.0",
            "port": 4040,
            "log_level": "debug",
            "log_file": "./custom.log",
            "open_browser": false
        },
        "database": {
            "path": "./custom.db"
        },
        "embedding_provider": {
            "endpoint_url": "https://example.com/v1/embeddings",
            "model": "custom-embed-model-v2",
            "auth_token": null,
            "clear_auth_token": false,
            "dimensions": 768,
            "encoding_format": "float",
            "chunk_size": 256,
            "concurrency": 2,
            "base_delay_secs": 5
        }
    });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/config")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(preserve_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let preserved: UpdateConfigResponse =
        serde_json::from_slice(&bytes).expect("preserve response");
    assert!(!preserved.restart_required);
    assert!(preserved.config.embedding_provider.auth_configured);
    assert_eq!(preserved.config.embedding_provider.model, "custom-embed-model-v2");

    // 3. Invalid host IP returns 400 Bad Request
    let bad_body = serde_json::json!({
        "application": {
            "name": "gulfi",
            "host": "not-an-ip",
            "port": 3000,
            "log_level": "info",
            "log_file": "./gulfi.log",
            "open_browser": false
        },
        "database": { "path": "./gulfi.db" },
        "embedding_provider": {
            "endpoint_url": "https://api.openai.com/v1/embeddings",
            "model": "text-embedding-3-small",
            "auth_token": null,
            "clear_auth_token": false,
            "dimensions": 1536,
            "encoding_format": "float",
            "chunk_size": 512,
            "concurrency": 4,
            "base_delay_secs": 2
        }
    });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/config")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(bad_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // 4. POST /api/config/reset restores Settings::default() on disk and in memory
    let resp = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/config/reset")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let reset: UpdateConfigResponse = serde_json::from_slice(&bytes).expect("reset response");
    assert!(reset.restart_required);
    assert_eq!(reset.config.application.port, 3000);
    assert_eq!(reset.config.application.host, "127.0.0.1");
    assert!(!reset.config.embedding_provider.auth_configured);

    let on_disk_reset = gulfi::server::configuration::get_configuration_from(Some(&config_path))
        .expect("reload reset config");
    assert_eq!(on_disk_reset.app_settings.port, 3000);
    assert!(on_disk_reset.embedding_provider.auth_token.is_none());

    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
// gulfi[verify deploy.auth.full-gate-and-sessions]
async fn test_auth_middleware_sqlite_sessions_bearer_and_logout() {
    let (mut state, db_path) = test_state();
    let config_path = state.config_path.clone();
    {
        let conn = state.db.lock().unwrap();
        gulfi::ingest::setup_base_tables(&conn).expect("base tables");
    }

    let auth_settings = gulfi::server::configuration::AuthSettings {
        password: Some(secrecy::SecretString::from("super-secret-admin-pass")),
        api_token: Some(secrecy::SecretString::from("bearer-script-token-123")),
        session_ttl_hours: 24,
        allow_unauthenticated_remote: false,
    };
    state.auth = AuthRuntime::from_settings(&auth_settings).expect("auth runtime");
    let app = build_router(state).expect("router");

    // 1. Public health check & auth status work without credentials
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/health_check")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/auth/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let status: AuthStatusResponse = serde_json::from_slice(&bytes).expect("auth status json");
    assert!(status.enabled);
    assert!(!status.authenticated);

    // 2. Protected routes reject unauthenticated requests with 401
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
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // 3. Wrong password returns 401
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"password":"wrong-password"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // 4. Correct password returns 200 and sets HttpOnly session cookie persisted in SQLite
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"password":"super-secret-admin-pass"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let set_cookie = resp
        .headers()
        .get(header::SET_COOKIE)
        .expect("Set-Cookie header")
        .to_str()
        .expect("utf8 cookie")
        .to_owned();
    assert!(set_cookie.contains("HttpOnly"));
    let cookie_pair = set_cookie.split(';').next().expect("cookie pair").to_owned();

    // 5. Session cookie grants access to protected endpoints
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/documents")
                .header(header::COOKIE, &cookie_pair)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // 6. Static Bearer api_token also grants access
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/documents")
                .header(header::AUTHORIZATION, "Bearer bearer-script-token-123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // 7. Logout revokes the SQLite session so the old cookie is rejected
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/logout")
                .header(header::COOKIE, &cookie_pair)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);

    let resp = app
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/documents")
                .header(header::COOKIE, &cookie_pair)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
// gulfi[verify deploy.auth.non-loopback-guard]
async fn test_non_loopback_bind_requires_auth_unless_overridden() {
    let mut settings = gulfi::server::configuration::Settings::default();
    settings.app_settings.host = "0.0.0.0".parse().unwrap();
    settings.app_settings.port = 0;

    let cfg_path = std::env::temp_dir().join("gulfi_remote_guard_test.yml");
    let err = gulfi::server::startup::Application::build(&settings, cfg_path)
        .await
        .expect_err("non-loopback bind without auth must fail");
    assert!(err.to_string().contains("Refusing to bind non-loopback address"));
}

#[tokio::test]
// gulfi[verify deploy.net.fail-fast-bind]
async fn test_port_bind_fails_fast_instead_of_random_fallback() {
    let occupied = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind occupied port");
    let busy_port = occupied.local_addr().expect("local addr").port();

    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    let db_path = std::env::temp_dir().join(format!("gulfi_busy_port_{nanos}.db"));
    let cfg_path = std::env::temp_dir().join(format!("gulfi_busy_port_{nanos}.yml"));

    let mut settings = gulfi::server::configuration::Settings::default();
    settings.app_settings.port = busy_port;
    settings.db_settings.path = db_path.clone();

    let err = gulfi::server::startup::Application::build(&settings, cfg_path)
        .await
        .expect_err("binding an already-occupied port must fail fast");
    assert!(err.to_string().contains("Failed to bind"));

    drop(occupied);
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
// gulfi[verify deploy.tls.validation-and-redirect]
// gulfi[verify deploy.auth.full-gate-and-sessions]
async fn test_tls_validation_and_redirect_uri_and_secure_cookie() {
    // 1. Partial TLS config fails fast
    let mut settings = gulfi::server::configuration::Settings::default();
    settings.tls_settings.cert_path = Some(std::path::PathBuf::from("/tmp/only-cert.pem"));
    let cfg_path = std::env::temp_dir().join("gulfi_tls_invalid.yml");
    let err = gulfi::server::startup::Application::build(&settings, cfg_path)
        .await
        .expect_err("cert_path without key_path must fail");
    assert!(err.to_string().contains("Invalid TLS configuration"));

    // 2. HTTPS redirect URI formatting
    let uri: axum::http::Uri = "/api/search?q=rust".parse().unwrap();
    assert_eq!(
        gulfi::server::startup::build_https_redirect_uri("example.com:80", &uri, 443),
        "https://example.com/api/search?q=rust"
    );
    assert_eq!(
        gulfi::server::startup::build_https_redirect_uri("example.com:8080", &uri, 8443),
        "https://example.com:8443/api/search?q=rust"
    );

    // 3. Session cookie includes Secure when tls_enabled is true
    let (mut state, db_path) = test_state();
    let config_path = state.config_path.clone();
    {
        let conn = state.db.lock().unwrap();
        gulfi::ingest::setup_base_tables(&conn).expect("base tables");
    }
    let auth_settings = gulfi::server::configuration::AuthSettings {
        password: Some(secrecy::SecretString::from("tls-pass")),
        ..Default::default()
    };
    state.auth = AuthRuntime::from_settings(&auth_settings).expect("auth runtime");
    state.tls_enabled = true;
    let app = build_router(state).expect("router");

    let resp = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"password":"tls-pass"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let set_cookie = resp
        .headers()
        .get(header::SET_COOKIE)
        .expect("Set-Cookie header")
        .to_str()
        .expect("utf8 cookie");
    assert!(set_cookie.contains("; Secure"), "expected Secure flag on TLS cookie: {set_cookie}");

    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[tokio::test]
// gulfi[verify deploy.hardening.security-headers]
// gulfi[verify deploy.hardening.rate-limiting]
// gulfi[verify deploy.hardening.ingest-concurrency]
// gulfi[verify deploy.hardening.sanitize-500]
async fn test_edge_hardening_security_headers_rate_limit_concurrency_and_500_sanitization() {
    use axum::response::IntoResponse;

    // 1. Security headers without TLS (no HSTS)
    let (state_http, db_path_http) = test_state();
    let cfg_path_http = state_http.config_path.clone();
    let app_http = build_router(state_http).expect("router");
    let resp = app_http
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/health_check")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    assert_eq!(resp.headers().get(header::X_CONTENT_TYPE_OPTIONS).unwrap(), "nosniff");
    assert_eq!(resp.headers().get(header::X_FRAME_OPTIONS).unwrap(), "DENY");
    assert_eq!(resp.headers().get(header::REFERRER_POLICY).unwrap(), "no-referrer");
    assert!(resp.headers().contains_key(header::CONTENT_SECURITY_POLICY));
    assert!(!resp.headers().contains_key(header::STRICT_TRANSPORT_SECURITY));

    // 2. Security headers with TLS (HSTS present) + login rate limiting (burst = 5)
    let (mut state_tls, db_path_tls) = test_state();
    let cfg_path_tls = state_tls.config_path.clone();
    {
        let conn = state_tls.db.lock().unwrap();
        gulfi::ingest::setup_base_tables(&conn).expect("base tables");
    }
    let auth_settings = gulfi::server::configuration::AuthSettings {
        password: Some(secrecy::SecretString::from("hardening-pass")),
        ..Default::default()
    };
    state_tls.auth = AuthRuntime::from_settings(&auth_settings).expect("auth runtime");
    state_tls.tls_enabled = true;
    // Saturate ingest semaphore to test 503 rejection
    let held_permits =
        Arc::clone(&state_tls.ingest_semaphore).try_acquire_many_owned(2).expect("permits");
    let app_tls = build_router(state_tls).expect("router");

    let hsts_resp = app_tls
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/health_check")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        hsts_resp.headers().get(header::STRICT_TRANSPORT_SECURITY).unwrap(),
        "max-age=31536000; includeSubDomains"
    );

    // 5 bad login attempts consume the burst; 6th must return 429 + Retry-After
    for _ in 0..5 {
        let r = app_tls
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/auth/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"password":"wrong"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    }
    let limited = app_tls
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"password":"wrong"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(limited.headers().contains_key(header::RETRY_AFTER));
    let limited_body = limited.into_body().collect().await.unwrap().to_bytes();
    let limited_json: serde_json::Value = serde_json::from_slice(&limited_body).unwrap();
    assert_eq!(limited_json["code"], "rate_limited");

    // 3. Saturated ingest semaphore returns 503 immediately
    let (state_busy, db_path_busy) = test_state();
    let cfg_path_busy = state_busy.config_path.clone();
    let busy_permits =
        Arc::clone(&state_busy.ingest_semaphore).try_acquire_many_owned(2).expect("permits");
    let app_busy = build_router(state_busy).expect("router");
    let boundary = "----BusyBoundary";
    let body = build_multipart_body(
        boundary,
        &[
            ("search_fields", None, None, b"bio"),
            ("file", Some("a.csv"), Some("text/csv"), b"email,bio\na@b.com,hi\n"),
        ],
    );
    let busy_resp = app_busy
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/ingest")
                .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(busy_resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    let busy_body = busy_resp.into_body().collect().await.unwrap().to_bytes();
    let busy_json: serde_json::Value = serde_json::from_slice(&busy_body).unwrap();
    assert_eq!(busy_json["code"], "service_unavailable");

    // 4. HttpError::Internal sanitizes internal details from client response
    let internal_resp = gulfi::server::into_http::HttpError::Internal {
        err: "sqlite error at /secret/internal/path.db".to_owned(),
    }
    .into_response();
    assert_eq!(internal_resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let internal_body = internal_resp.into_body().collect().await.unwrap().to_bytes();
    let internal_json: serde_json::Value = serde_json::from_slice(&internal_body).unwrap();
    assert_eq!(internal_json["code"], "internal_error");
    assert_eq!(internal_json["err"], "Internal server error");
    assert!(!internal_body.windows(6).any(|w| w == b"secret"));

    drop(held_permits);
    drop(busy_permits);
    for p in [cfg_path_http, db_path_http, cfg_path_tls, db_path_tls, cfg_path_busy, db_path_busy] {
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(format!("{}-wal", p.display()));
        let _ = std::fs::remove_file(format!("{}-shm", p.display()));
    }
}

#[tokio::test]
// gulfi[verify deploy.storage.read-pool-and-health]
// gulfi[verify deploy.storage.online-backup]
async fn test_read_pool_db_health_check_and_online_backup() {
    let (state, db_path) = test_state();
    let cfg_path = state.config_path.clone();
    let write_db = Arc::clone(&state.db);
    let app = build_router(state).expect("router");

    // 1. Even while the primary write mutex is held on another thread, health_check and documents
    //    succeed via the WAL read pool.
    let (locked_tx, locked_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let lock_holder = std::thread::spawn(move || {
        let _guard = write_db.lock().unwrap();
        locked_tx.send(()).unwrap();
        release_rx.recv().unwrap();
    });
    locked_rx.recv().unwrap();

    let health_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/health_check")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health_resp.status(), StatusCode::NO_CONTENT);

    let docs_resp = app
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
    assert_eq!(docs_resp.status(), StatusCode::OK);

    release_tx.send(()).unwrap();
    lock_holder.join().unwrap();

    // 2. Online backup via VACUUM INTO succeeds while the DB is open, respects overwrite flag,
    //    and produces a valid standalone SQLite database.
    let backup_path = db_path.with_extension("backup.db");
    gulfi::ingest::backup_database(&db_path, &backup_path, false).expect("initial backup");
    assert!(backup_path.exists());

    assert!(
        gulfi::ingest::backup_database(&db_path, &backup_path, false).is_err(),
        "backup should refuse to overwrite without --overwrite"
    );
    gulfi::ingest::backup_database(&db_path, &backup_path, true).expect("overwrite backup");

    let backup_conn = open_connection(&backup_path).expect("open backup");
    let one: i64 = backup_conn.query_row("SELECT 1", [], |r| r.get(0)).expect("select 1");
    assert_eq!(one, 1);

    for p in [cfg_path, db_path, backup_path] {
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(format!("{}-wal", p.display()));
        let _ = std::fs::remove_file(format!("{}-shm", p.display()));
    }
}

#[test]
// gulfi[verify deploy.config.env-overrides]
// gulfi[verify deploy.logging.journald-and-json]
fn test_env_overrides_and_journald_logging_modes() {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    let cfg_path = std::env::temp_dir().join(format!("gulfi_env_verify_{nanos}.yml"));
    gulfi::server::configuration::ensure_default_config_file(&cfg_path).expect("write default");

    let env = std::collections::HashMap::from([
        ("GULFI_APP_SETTINGS__PORT".to_owned(), "443".to_owned()),
        ("GULFI_APP_SETTINGS__LOG_FILE".to_owned(), String::new()),
        ("GULFI_APP_SETTINGS__LOG_FORMAT".to_owned(), "json".to_owned()),
    ]);
    let loaded =
        gulfi::server::configuration::get_configuration_from_with_env(Some(&cfg_path), Some(env))
            .expect("load with env");
    assert_eq!(loaded.app_settings.port, 443);
    assert_eq!(loaded.app_settings.log_file, None);
    assert_eq!(loaded.app_settings.log_format, gulfi::server::configuration::LogFormat::Json);

    let _compact = gulfi::server::telemetry::get_subscriber(
        "info",
        None,
        gulfi::server::configuration::LogFormat::Compact,
        false,
    );
    let _json = gulfi::server::telemetry::get_subscriber(
        "info",
        None,
        gulfi::server::configuration::LogFormat::Json,
        false,
    );

    let _ = std::fs::remove_file(&cfg_path);
}

#[tokio::test]
async fn test_structured_json_errors_for_extractors_and_json_ingest() {
    let (state, db_path) = test_state();
    let cfg_path = state.config_path.clone();
    let app = build_router(state).expect("router");

    // 1. Malformed JSON body on PUT /api/config returns structured 400 invalid_json with path
    let bad_cfg_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/config")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"application":{"name":"Gulfi","host":"127.0.0.1","port":"not_a_port","log_level":"info","open_browser":false},"database":{"path":"gulfi.db"},"embedding_provider":{"endpoint_url":"http://127.0.0.1:8080/v1/embeddings","model":"test","chunk_size":10,"concurrency":1,"base_delay_secs":1}}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_cfg_resp.status(), StatusCode::BAD_REQUEST);
    let bad_cfg_bytes = axum::body::to_bytes(bad_cfg_resp.into_body(), usize::MAX).await.unwrap();
    let bad_cfg_json: serde_json::Value = serde_json::from_slice(&bad_cfg_bytes).unwrap();
    assert_eq!(bad_cfg_json["code"], "invalid_json");
    assert_eq!(bad_cfg_json["params"]["path"], "application.port");

    // 2. Invalid query parameters on GET /api/search return 400 (not 500) with structured JSON
    let bad_search_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/search?document=docs&strategy=Fts&peso_fts=abc")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_search_resp.status(), StatusCode::BAD_REQUEST);
    let bad_search_bytes =
        axum::body::to_bytes(bad_search_resp.into_body(), usize::MAX).await.unwrap();
    let bad_search_json: serde_json::Value = serde_json::from_slice(&bad_search_bytes).unwrap();
    assert_eq!(bad_search_json["code"], "invalid_input");

    // 3. Missing required query params on DELETE favorites/history return 400 (not 500)
    let del_fav_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/docs/favorites")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_fav_resp.status(), StatusCode::BAD_REQUEST);

    let del_hist_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/docs/history")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_hist_resp.status(), StatusCode::BAD_REQUEST);

    // 4. Previewing a JSON file whose root is an object returns typed json_object_instead_of_array
    let boundary = "----gulfi-json-err-boundary";
    let body = build_multipart_body(
        boundary,
        &[(
            "file",
            Some("single.json"),
            Some("application/json"),
            br#"{"id": 1, "body": "hello"}"#,
        )],
    );
    let preview_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/ingest/preview")
                .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(preview_resp.status(), StatusCode::BAD_REQUEST);
    let preview_bytes = axum::body::to_bytes(preview_resp.into_body(), usize::MAX).await.unwrap();
    let preview_json: serde_json::Value = serde_json::from_slice(&preview_bytes).unwrap();
    assert_eq!(preview_json["code"], "json_object_instead_of_array");
    assert_eq!(preview_json["params"]["file"], "single.json");

    for p in [cfg_path, db_path] {
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(format!("{}-wal", p.display()));
        let _ = std::fs::remove_file(format!("{}-shm", p.display()));
    }
}

#[tokio::test]
async fn branding_endpoints_serve_defaults_and_custom_images_without_auth() {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    let dir = std::env::temp_dir().join(format!("gulfi_branding_http_{nanos}"));
    std::fs::create_dir_all(&dir).expect("create temp dir");

    // 1. Default SVGs are served publicly even when auth is enabled
    let (mut state_default, db_default) = test_state();
    let auth_settings = gulfi::server::configuration::AuthSettings {
        password: Some(secrecy::SecretString::from("super-secret".to_owned())),
        ..Default::default()
    };
    state_default.auth = AuthRuntime::from_settings(&auth_settings).expect("auth runtime");
    let app_default = build_router(state_default).expect("router");

    let logo_resp = app_default
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/auth/branding/logo")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(logo_resp.status(), StatusCode::OK);
    assert_eq!(
        logo_resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
        Some("image/svg+xml")
    );
    let logo_body = axum::body::to_bytes(logo_resp.into_body(), usize::MAX).await.unwrap();
    assert!(String::from_utf8_lossy(&logo_body).contains("<svg"));

    let hero_resp = app_default
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/auth/branding/login-image")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(hero_resp.status(), StatusCode::OK);
    assert_eq!(
        hero_resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
        Some("image/svg+xml")
    );
    let hero_body = axum::body::to_bytes(hero_resp.into_body(), usize::MAX).await.unwrap();
    assert!(String::from_utf8_lossy(&hero_body).contains("<svg"));

    // 2. Custom configured images are served with their detected Content-Type
    let custom_logo = dir.join("logo.png");
    let custom_hero = dir.join("hero.jpg");
    let logo_bytes = b"\x89PNG\r\n\x1a\ncustom-logo".to_vec();
    let hero_bytes = b"\xff\xd8\xff\xe0custom-hero".to_vec();
    std::fs::write(&custom_logo, &logo_bytes).expect("write logo");
    std::fs::write(&custom_hero, &hero_bytes).expect("write hero");

    let (mut state_custom, db_custom) = test_state();
    state_custom.auth = AuthRuntime::from_settings(&auth_settings).expect("auth runtime");
    state_custom.branding = gulfi::server::routes::BrandingRuntime::from_settings(
        &gulfi::server::configuration::BrandingSettings {
            logo_path: Some(custom_logo),
            login_image_path: Some(custom_hero),
        },
    );
    let app_custom = build_router(state_custom).expect("router");

    let custom_logo_resp = app_custom
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/auth/branding/logo")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(custom_logo_resp.status(), StatusCode::OK);
    assert_eq!(
        custom_logo_resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
        Some("image/png")
    );
    let custom_logo_body =
        axum::body::to_bytes(custom_logo_resp.into_body(), usize::MAX).await.unwrap();
    assert_eq!(custom_logo_body.as_ref(), logo_bytes.as_slice());

    let custom_hero_resp = app_custom
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/auth/branding/login-image")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(custom_hero_resp.status(), StatusCode::OK);
    assert_eq!(
        custom_hero_resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
        Some("image/jpeg")
    );
    let custom_hero_body =
        axum::body::to_bytes(custom_hero_resp.into_body(), usize::MAX).await.unwrap();
    assert_eq!(custom_hero_body.as_ref(), hero_bytes.as_slice());

    let _ = std::fs::remove_dir_all(&dir);
    for p in [db_default, db_custom] {
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(format!("{}-wal", p.display()));
        let _ = std::fs::remove_file(format!("{}-shm", p.display()));
    }
}
