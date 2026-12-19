use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use gulfi::ingest::{
    DIMENSION, Filetype, IngestOptions, IngestSource, IngestStrategy, MEMORY_DB_PATH, NamedBytes,
    ensure_catalog_table, ingest, pool::AsyncConnectionPool, spawn_vec_connection,
};
use gulfi::embeddings::OpenAIClient;
use gulfi::query::{Filter, FilterOp, Query};
use gulfi::server::{
    search::{StreamSearch, build_fts_match_expr, build_query},
    startup::{ServerState, build_router},
};
use gulfi::types::SearchStrategy;
use http_body_util::BodyExt;
use moka::future::Cache;
use rusqlite::ToSql;
use tower::ServiceExt;
use zerocopy::IntoBytes;

#[test]
fn test_fts_match_expr_escaping_and_phrases() {
    assert_eq!(build_fts_match_expr("rust sqlite"), "\"rust\"* AND \"sqlite\"*");
    assert_eq!(
        build_fts_match_expr(r#""exact phrase" rust"#),
        "\"exact phrase\" AND \"rust\"*"
    );
    assert_eq!(build_fts_match_expr(r#"a"b"#), "\"a\"* AND \"b\"");
}

#[test]
fn test_fts_query_numeric_ranges_and_operators() {
    let mut conn = spawn_vec_connection(MEMORY_DB_PATH).expect("memory db");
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
        query,
        strategy: SearchStrategy::Fts,
        k_neighbors: 10,
        weight_fts: 0.5,
        weight_vec: 0.5,
        limit: 50,
    };

    let (sql, params) = build_query(&search, None).expect("build_query");
    let named_refs: Vec<(&str, &dyn ToSql)> =
        params.iter().map(|(k, v)| (k.as_str(), v as &dyn ToSql)).collect();

    let mut stmt = conn.prepare(&sql).expect("prepare");
    let emails: Vec<String> = stmt
        .query_map(named_refs.as_slice(), |row| row.get::<_, String>(1))
        .expect("query")
        .collect::<Result<_, _>>()
        .expect("rows");

    assert_eq!(emails, vec!["b@x.com"]);
}

#[test]
fn test_rrf_prefilter_and_scores() {
    let mut conn = spawn_vec_connection(MEMORY_DB_PATH).expect("memory db");
    let csv = b"email,city,bio\n\
close_other@x.com,Mendoza,unrelated text\n\
match_target@x.com,Cordoba,Rust SQLite search\n"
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
        rusqlite::params![v1.as_bytes(), v2.as_bytes()],
    )
    .expect("insert vectors");

    let query = Query::from_raw(
        "rust",
        vec![Filter { field: "city".into(), op: FilterOp::Eq, value: "Cordoba".into() }],
    )
    .expect("query");

    let search = StreamSearch {
        document: report.document,
        query,
        strategy: SearchStrategy::ReciprocalRankFusion,
        k_neighbors: 1,
        weight_fts: 0.5,
        weight_vec: 0.5,
        limit: 10,
    };

    let (sql, params) = build_query(&search, Some(Arc::new(v1))).expect("build_rrf_query");
    let named_refs: Vec<(&str, &dyn ToSql)> =
        params.iter().map(|(k, v)| (k.as_str(), v as &dyn ToSql)).collect();

    let mut stmt = conn.prepare(&sql).expect("prepare");
    let results: Vec<(String, f64, f64, f64)> = stmt
        .query_map(named_refs.as_slice(), |row| {
            Ok((
                row.get::<_, String>("email")?,
                row.get::<_, f64>("combined_rank")?,
                row.get::<_, f64>("vec_distance")?,
                row.get::<_, f64>("fts_score")?,
            ))
        })
        .expect("query")
        .collect::<Result<_, _>>()
        .expect("rows");

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].0, "match_target@x.com");
    assert!(results[0].1 > 0.0, "combined_rank must be positive");
    assert!(results[0].2 >= 0.0, "vec_distance must be non-negative");
    assert!(results[0].3 > 0.0, "fts_score must be positive");
}

#[tokio::test]
async fn test_http_search_sse_with_structured_filters_and_matching_metadata() {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    let db_path = std::env::temp_dir().join(format!("gulfi_search_sse_{nanos}.db"));
    let pool = AsyncConnectionPool::new(2, || spawn_vec_connection(&db_path)).expect("pool");
    {
        let mut conn = pool.try_acquire().expect("conn");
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
    }

    let state = ServerState {
        embeddings_provider: OpenAIClient::new("unused".into(), "http://127.0.0.1:1".into()),
        pool,
        embeddings_cache: Cache::builder().time_to_live(Duration::from_secs(60)).build(),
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
        .expect("utf8 sse");

    let events: Vec<serde_json::Value> = body
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|json| serde_json::from_str(json).expect("valid sse json"))
        .collect();

    let meta_cols = events
        .iter()
        .find(|e| e["type"] == "metadata")
        .expect("metadata event")["columns"]
        .as_array()
        .expect("columns array");

    let rows = events
        .iter()
        .find(|e| e["type"] == "rows")
        .expect("rows event")["data"]
        .as_array()
        .expect("rows array");

    assert_eq!(rows.len(), 1);
    let first_row = rows[0].as_array().expect("row cells");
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
async fn test_invalid_filters_json_reports_field_path() {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    let db_path = std::env::temp_dir().join(format!("gulfi_search_bad_filter_{nanos}.db"));
    let pool = AsyncConnectionPool::new(2, || spawn_vec_connection(&db_path)).expect("pool");
    {
        let mut conn = pool.try_acquire().expect("conn");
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
    }

    let state = ServerState {
        embeddings_provider: OpenAIClient::new("unused".into(), "http://127.0.0.1:1".into()),
        pool,
        embeddings_cache: Cache::builder().time_to_live(Duration::from_secs(60)).build(),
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

    assert_eq!(resp.status(), StatusCode::OK);
    let body = String::from_utf8(resp.into_body().collect().await.unwrap().to_bytes().to_vec())
        .expect("utf8 sse");
    assert!(
        body.contains("Invalid 'filters' JSON at '[0].op'"),
        "expected path '[0].op' in SSE error, got: {body}"
    );

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}
