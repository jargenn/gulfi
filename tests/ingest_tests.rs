#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use gulfi::embeddings::EmbeddingClient;
use gulfi::ingest::{
    DIMENSION, Filetype, IngestOptions, IngestSource, IngestStrategy, MEMORY_DB_PATH, NamedBytes,
    content_hash, delete_document, document_exists, get_document, ingest, list_documents,
    open_connection, update_fts_data, update_vec_data,
};
use gulfi::vector::encode_f32_le;

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock").as_nanos();
    let dir = std::env::temp_dir().join(format!("gulfi_{prefix}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn table_exists(conn: &rusqlite::Connection, name: &str) -> bool {
    conn.query_row("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1", [name], |_| Ok(()))
        .is_ok()
}

#[test]
// gulfi[verify ingest.source.bytes-csv-json]
fn test_ingest_from_bytes_csv_and_json() {
    let mut conn = open_connection(MEMORY_DB_PATH).expect("open memory db");

    // 1. CSV in-memory payload (simulating HTTP upload)
    let csv_bytes = b"email,city,bio,skills\nalice@example.com,Cordoba,Rust developer,SQLite and systems\nbob@example.com,Buenos Aires,Data engineer,Python and ML\n".to_vec();
    let csv_opts = IngestOptions {
        name: Some("candidates".into()),
        embed_cols: vec!["bio".into(), "skills".into()],
        unique_cols: vec!["email".into()],
        force: false,
        strategy: IngestStrategy::Fts,
        ..Default::default()
    };

    let report = ingest(
        &mut conn,
        IngestSource::Bytes(NamedBytes {
            name: "upload.csv".into(),
            filetype: Filetype::Csv,
            data: csv_bytes,
        }),
        &csv_opts,
        None,
        None,
    )
    .expect("csv ingest should succeed");

    assert_eq!(report.document.name, "candidates");
    assert_eq!(report.files_processed, 1);
    assert_eq!(report.rows_inserted, 2);
    assert_eq!(report.fts_synced, Some(2));
    assert!(table_exists(&conn, "_gulfi_catalog"));
    assert!(table_exists(&conn, "candidates"));
    assert!(table_exists(&conn, "fts_candidates"));
    assert!(table_exists(&conn, "vec_candidates"));
    assert!(!table_exists(&conn, "candidates_raw"));

    // Verify FTS5 search works
    let fts_hits: i64 = conn
        .query_row(
            "SELECT count(*) FROM fts_candidates WHERE _gulfi_vec_input MATCH 'Rust'",
            [],
            |r| r.get(0),
        )
        .expect("fts query");
    assert_eq!(fts_hits, 1);

    // Embedded columns are now also preserved as real columns in the table
    let bio: String = conn
        .query_row("SELECT bio FROM candidates WHERE email = 'alice@example.com'", [], |r| r.get(0))
        .expect("select preserved embedded column");
    assert_eq!(bio, "Rust developer");

    // 2. JSON in-memory payload
    let json_bytes = br#"[
        {"code": "A1", "title": "Intro to SQLite", "notes": null},
        {"code": "A2", "title": "Vector Search", "notes": "cosine distance"}
    ]"#
    .to_vec();

    let json_opts = IngestOptions {
        name: None, // inferred from "articles.json" -> "articles"
        embed_cols: vec!["title".into(), "notes".into()],
        unique_cols: vec!["code".into()],
        force: false,
        strategy: IngestStrategy::Fts,
        ..Default::default()
    };

    let json_report = ingest(
        &mut conn,
        IngestSource::Bytes(NamedBytes {
            name: "articles.json".into(),
            filetype: Filetype::Json,
            data: json_bytes,
        }),
        &json_opts,
        None,
        None,
    )
    .expect("json ingest should succeed");

    assert_eq!(json_report.document.name, "articles");
    assert_eq!(json_report.rows_inserted, 2);

    // Verify NULL in "notes" did not poison _gulfi_vec_input (multi-column is labeled)
    let vec_input: String = conn
        .query_row("SELECT _gulfi_vec_input FROM articles WHERE code = 'A1'", [], |r| r.get(0))
        .expect("select _gulfi_vec_input");
    assert_eq!(vec_input, "title: Intro to SQLite");
}

#[test]
// gulfi[verify ingest.source.mixed-column-orders]
fn test_ingest_from_file_and_directory_mixed_column_orders() {
    let dir = unique_temp_dir("mixed");
    let csv_path = dir.join("01_part.csv");
    let json_path = dir.join("02_part.json");
    let ignored_path = dir.join("README.txt");

    // Columns in CSV are intentionally ordered differently from JSON
    fs::write(&csv_path, "summary,email,city\nBuilds compilers,a@test.com,Rosario\n").unwrap();
    fs::write(
        &json_path,
        r#"[{"email":"b@test.com","city":"Mendoza","summary":"Designs databases","extra":"note"}]"#,
    )
    .unwrap();
    fs::write(&ignored_path, "ignored file").unwrap();

    let mut conn = open_connection(MEMORY_DB_PATH).expect("open memory db");

    // Single file ingest
    let single_opts = IngestOptions {
        name: None,
        embed_cols: vec!["summary".into()],
        unique_cols: vec!["email".into()],
        strategy: IngestStrategy::None,
        ..Default::default()
    };
    let single_report = ingest(
        &mut conn,
        IngestSource::Path(csv_path.clone()),
        &IngestOptions { name: Some("single_doc".into()), ..single_opts.clone() },
        None,
        None,
    )
    .expect("single file ingest");
    assert_eq!(single_report.rows_inserted, 1);

    // Directory ingest mixing CSV + JSON with union schema
    let dir_opts = IngestOptions {
        name: Some("people".into()),
        embed_cols: vec!["summary".into(), "extra".into()],
        unique_cols: vec!["email".into()],
        strategy: IngestStrategy::Fts,
        ..Default::default()
    };
    let dir_report = ingest(&mut conn, IngestSource::Path(dir.clone()), &dir_opts, None, None)
        .expect("directory ingest");

    assert_eq!(dir_report.files_processed, 2);
    assert_eq!(dir_report.rows_inserted, 2);

    // Verify header-based CSV mapping mapped email/city/summary correctly
    let (city, vec_input): (String, String) = conn
        .query_row(
            "SELECT city, _gulfi_vec_input FROM people WHERE email = 'a@test.com'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("query row a");
    assert_eq!(city, "Rosario");
    assert_eq!(vec_input, "summary: Builds compilers");

    let (city_b, vec_input_b): (String, String) = conn
        .query_row(
            "SELECT city, _gulfi_vec_input FROM people WHERE email = 'b@test.com'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("query row b");
    assert_eq!(city_b, "Mendoza");
    assert_eq!(vec_input_b, "summary: Designs databases\nextra: note");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
// gulfi[verify model.schema.reject-unknown-embed-cols]
// gulfi[verify model.schema.reject-reserved-names]
fn test_infer_rejects_unknown_embed_cols_and_reserved_names() {
    let mut conn = open_connection(MEMORY_DB_PATH).expect("open memory db");

    // Unknown embed column
    let err = ingest(
        &mut conn,
        IngestSource::Bytes(NamedBytes {
            name: "sample.csv".into(),
            filetype: Filetype::Csv,
            data: b"name,bio\nAlice,Hello\n".to_vec(),
        }),
        &IngestOptions {
            embed_cols: vec!["nonexistent".into()],
            strategy: IngestStrategy::None,
            ..Default::default()
        },
        None,
        None,
    )
    .expect_err("should fail on unknown embed_col");
    assert!(err.to_string().contains("nonexistent"));

    // User datasets with an 'id' column and messy headers are now supported!
    let ok_report = ingest(
        &mut conn,
        IngestSource::Bytes(NamedBytes {
            name: "real_world.csv".into(),
            filetype: Filetype::Csv,
            data: b"id;First Name;Summary Text\n1;Alice;Rust search engine with SQLite and cosine vectors\n"
                .to_vec(),
        }),
        &IngestOptions {
            embed_cols: vec!["auto".into()],
            unique_cols: vec!["id".into()],
            strategy: IngestStrategy::Fts,
            ..Default::default()
        },
        None,
        None,
    )
    .expect("id column, semicolon delimiter, messy headers, and auto embed should succeed");
    assert_eq!(ok_report.rows_inserted, 1);
    let first_name: String = conn
        .query_row("SELECT first_name FROM real_world WHERE id = 1", [], |r| r.get(0))
        .expect("query sanitized header and user id column");
    assert_eq!(first_name, "Alice");
}

#[test]
// gulfi[verify model.catalog.crud-drop-tables]
fn test_catalog_crud_and_delete_drops_tables() {
    let mut conn = open_connection(MEMORY_DB_PATH).expect("open memory db");

    let opts = IngestOptions {
        name: Some("docs_a".into()),
        embed_cols: vec!["body".into()],
        strategy: IngestStrategy::Fts,
        ..Default::default()
    };
    ingest(
        &mut conn,
        IngestSource::Bytes(NamedBytes {
            name: "a.csv".into(),
            filetype: Filetype::Csv,
            data: b"title,body\nHello,World\n".to_vec(),
        }),
        &opts,
        None,
        None,
    )
    .expect("ingest docs_a");

    assert!(document_exists(&conn, "DOCS_A").expect("exists"));
    assert!(get_document(&conn, "docs_a").expect("get").is_some());
    assert_eq!(list_documents(&conn).expect("list").len(), 1);

    let deleted = delete_document(&conn, "docs_a").expect("delete");
    assert!(deleted);
    assert!(!document_exists(&conn, "docs_a").expect("exists after delete"));
    assert_eq!(
        list_documents(&conn).expect("list after delete"),
        [] as [gulfi::ingest::Document; 0]
    );
    assert!(!table_exists(&conn, "docs_a"));
    assert!(!table_exists(&conn, "fts_docs_a"));
    assert!(!table_exists(&conn, "vec_docs_a"));
}

#[test]
// gulfi[verify ingest.index.fts-and-vec-idempotent]
fn test_fts_rebuild_and_vec_idempotency() {
    let mut conn = open_connection(MEMORY_DB_PATH).expect("open memory db");

    let opts = IngestOptions {
        name: Some("notes".into()),
        embed_cols: vec!["body".into()],
        unique_cols: vec!["slug".into()],
        strategy: IngestStrategy::Fts,
        ..Default::default()
    };
    let report = ingest(
        &mut conn,
        IngestSource::Bytes(NamedBytes {
            name: "notes.csv".into(),
            filetype: Filetype::Csv,
            data: b"slug,body\nn1,Rust sqlite vec\nn2,   \n".to_vec(),
        }),
        &opts,
        None,
        None,
    )
    .expect("ingest notes");

    // Re-running FTS rebuild must not duplicate entries
    update_fts_data(&conn, &report.document, None).expect("second fts rebuild");
    let fts_count: i64 = conn
        .query_row("SELECT count(*) FROM fts_notes WHERE _gulfi_vec_input MATCH 'Rust'", [], |r| {
            r.get(0)
        })
        .expect("fts count");
    assert_eq!(fts_count, 1);

    // Pre-populate vec_notes for row 1 with matching content_hash (row 2 has empty _gulfi_vec_input)
    let dummy_vec = vec![0.1_f32; DIMENSION];
    let hash = content_hash("Rust sqlite vec");
    conn.execute(
        "INSERT INTO vec_notes(row_id, vec_hash, vec_input_embedding) VALUES (?1, ?2, ?3)",
        rusqlite::params![1i64, hash, encode_f32_le(&dummy_vec)],
    )
    .expect("insert dummy embedding");

    // Running update_vec_data with a dummy OpenAI client must make 0 HTTP calls and return 0 inserted
    let dummy_client =
        EmbeddingClient::new("http://127.0.0.1:1".into(), "test-model".into(), None, None, None);
    let stats = update_vec_data(&mut conn, &report.document, 100, 16, 2, &dummy_client, None)
        .expect("idempotent vec sync should skip already-embedded and empty rows");

    assert_eq!(stats.total_inserted, 0);
    assert_eq!(stats.average, 0.0);
}
