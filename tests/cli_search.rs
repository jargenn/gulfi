#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use gulfi::cli::{
    SearchOutputFormat,
    search::{SearchCliOptions, format_results, run_search_cli},
};
use gulfi::ingest::{
    Filetype, IngestOptions, IngestSource, IngestStrategy, NamedBytes, ingest, open_connection,
};
use gulfi::server::configuration::EmbeddingProviderSettings;
use gulfi::types::SearchStrategy;

static DB_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_db_path(label: &str) -> PathBuf {
    let n = DB_COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("gulfi_cli_search_{label}_{}_{n}.db", std::process::id()))
}

fn cleanup_db(path: &PathBuf) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(format!("{}-wal", path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", path.display()));
}

fn default_search_opts(query: &str) -> SearchCliOptions {
    SearchCliOptions {
        query: query.to_owned(),
        doc: None,
        strategy: SearchStrategy::Fts,
        filters: Vec::new(),
        limit: Some(20),
        format: SearchOutputFormat::Json,
        cols: Vec::new(),
        k_neighbors: 100,
        weight_fts: 0.5,
        weight_semantic: 0.5,
    }
}

fn ingest_csv(db_path: &PathBuf, doc_name: &str, csv: &[u8]) {
    let mut conn = open_connection(db_path).unwrap();
    let opts = IngestOptions {
        name: Some(doc_name.to_owned()),
        embed_cols: vec!["title".into(), "body".into()],
        strategy: IngestStrategy::Fts,
        ..Default::default()
    };
    ingest(
        &mut conn,
        IngestSource::Bytes(NamedBytes {
            name: format!("{doc_name}.csv"),
            filetype: Filetype::Csv,
            data: csv.to_vec(),
        }),
        &opts,
        None,
        None,
    )
    .unwrap();
}

#[test]
fn cli_search_auto_doc_filters_and_limits() {
    let db_path = temp_db_path("single_doc");
    let csv = b"id,city,age,title,body\n\
                1,Cordoba,34,Rust Engineer,Builds SQLite search engines in Rust\n\
                2,Mendoza,28,Rust Dev,Writes Rust CLI tools and parsers\n\
                3,Cordoba,41,Python Dev,Builds ML pipelines in Python\n\
                4,Cordoba,25,Rust Intern,Learning Rust systems programming\n";
    ingest_csv(&db_path, "candidates", csv);

    let emb_settings = EmbeddingProviderSettings::default();

    // 1. Auto-selects the only document and respects --no-limit
    let mut opts = default_search_opts("rust");
    opts.limit = None;
    let res = run_search_cli(&db_path, &opts, &emb_settings).unwrap();
    assert_eq!(res.rows.len(), 3);

    // 2. Respects explicit --limit
    let mut limited = default_search_opts("rust");
    limited.limit = Some(1);
    let res_limited = run_search_cli(&db_path, &limited, &emb_settings).unwrap();
    assert_eq!(res_limited.rows.len(), 1);

    // 3. Supports -f/--filter expressions (including numeric comparison)
    let mut filtered = default_search_opts("rust");
    filtered.filters = vec!["city=Cordoba".into(), "age>=30".into()];
    let res_filtered = run_search_cli(&db_path, &filtered, &emb_settings).unwrap();
    assert_eq!(res_filtered.rows.len(), 1);
    let json = format_results(&res_filtered, SearchOutputFormat::Json, &[]).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed[0]["id"], "1");

    // 4. Rejects unknown --cols cleanly
    let err =
        format_results(&res_filtered, SearchOutputFormat::Json, &["nope".into()]).unwrap_err();
    assert!(err.to_string().contains("nope"));

    cleanup_db(&db_path);
}

#[test]
fn cli_search_multi_doc_requires_doc_flag() {
    let db_path = temp_db_path("multi_doc");
    ingest_csv(&db_path, "alpha", b"title,body\nHello,Rust world\n");
    ingest_csv(&db_path, "beta", b"title,body\nGuide,SQLite FTS5\n");

    let emb_settings = EmbeddingProviderSettings::default();

    // Omitting --doc when multiple documents exist lists available datasets
    let err = run_search_cli(&db_path, &default_search_opts("rust"), &emb_settings).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("alpha") && msg.contains("beta"), "unexpected error: {msg}");

    // Specifying --doc selects the target dataset
    let mut opts = default_search_opts("sqlite");
    opts.doc = Some("beta".into());
    let res = run_search_cli(&db_path, &opts, &emb_settings).unwrap();
    assert_eq!(res.rows.len(), 1);

    cleanup_db(&db_path);
}
