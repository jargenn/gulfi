#![allow(clippy::unwrap_used)]

use clap::{CommandFactory, Parser};
use expect_test::{Expect, expect};
use eyre::eyre;
use gulfi::cli::{
    Cli, CliError, CliSearchStrategy, Command, SearchOutputFormat, StartupInfo,
    documents::{format_delete_not_found, format_delete_success},
    ingest::{format_event, format_summary},
    osc7501::{BlockedKind, ProgramStatus},
    search::format_results,
};
use gulfi::ingest::{Document, Field, IngestEvent, IngestReport, SyncStatistics};
use gulfi::server::search::SearchResult;

fn check(actual: &(impl std::fmt::Display + ?Sized), expect: &Expect) {
    let actual = actual.to_string();
    expect.assert_eq(&actual);
}

#[test]
// gulfi[verify cli.output.ingest-summary]
fn ingest_summary_rows_only() {
    let report = IngestReport {
        document: Document { name: "candidates".into(), fields: vec![] },
        files_processed: 1,
        rows_inserted: 42,
        fts_synced: None,
        vec_stats: None,
        elapsed_ms: 120,
    };

    check(
        &format_summary(&report),
        &expect![[r"

  ✓ Ingested document 'candidates' (1 file(s), 42 row(s) inserted in 120 ms)
"]],
    );
}

#[test]
// gulfi[verify cli.output.ingest-summary]
fn ingest_summary_with_fts_and_vec() {
    let report = IngestReport {
        document: Document { name: "articles".into(), fields: vec![] },
        files_processed: 3,
        rows_inserted: 150,
        fts_synced: Some(150),
        vec_stats: Some(SyncStatistics {
            total_inserted: 148,
            average: 312.5,
            time_elapsed: 640,
            failed_chunks: 0,
            errors: Vec::new(),
        }),
        elapsed_ms: 820,
    };

    check(
        &format_summary(&report),
        &expect![[r"

  ✓ Ingested document 'articles' (3 file(s), 150 row(s) inserted in 820 ms)
    • fts_articles synced (150 entries)
    • vec_articles synced (148 embeddings in 640 ms, avg 312.5 ms/chunk)
"]],
    );
}

#[test]
// gulfi[verify cli.output.ingest-summary]
fn ingest_summary_with_indexed_columns() {
    let report = IngestReport {
        document: Document {
            name: "notes".into(),
            fields: vec![
                Field { name: "id".into(), raw_name: None, vec_input: false, unique: true },
                Field { name: "title".into(), raw_name: None, vec_input: true, unique: false },
                Field { name: "body".into(), raw_name: None, vec_input: true, unique: false },
            ],
        },
        files_processed: 1,
        rows_inserted: 10,
        fts_synced: Some(10),
        vec_stats: None,
        elapsed_ms: 45,
    };

    check(
        &format_summary(&report),
        &expect![[r"

  ✓ Ingested document 'notes' (1 file(s), 10 row(s) inserted in 45 ms)
    • indexed columns: title, body
    • fts_notes synced (10 entries)
"]],
    );
}

#[test]
fn ingest_event_messages() {
    let events = [
        IngestEvent::FileProcessed { name: "data/users.csv".into(), rows: 250, elapsed_ms: 18 },
        IngestEvent::FtsStarted { doc_name: "users".into() },
        IngestEvent::FtsCompleted { doc_name: "users".into(), rows: 250, elapsed_ms: 12 },
        IngestEvent::VecStarted {
            doc_name: "users".into(),
            total_rows: 250,
            chunks: 2,
            chunk_size: 128,
        },
    ];

    let rendered = events.iter().filter_map(format_event).collect::<Vec<_>>().join("\n");

    check(
        &rendered,
        &expect![[r"
  • data/users.csv (250 rows in 18 ms)
  Rebuilding fts_users...
  ✓ fts_users rebuilt (250 rows in 12 ms)
  Generating embeddings for users: 250 rows in 2 chunk(s) of up to 128..."]],
    );
}

#[test]
// gulfi[verify cli.output.delete-status]
fn delete_success_and_not_found_messages() {
    check(
        &format_delete_success("articles"),
        &expect!["  ✓ Deleted document 'articles' and its tables."],
    );
    check(
        &format_delete_not_found("missing_doc"),
        &expect!["No document named 'missing_doc' exists in the database catalog."],
    );
}

#[test]
// gulfi[verify cli.error.actionable-tips]
fn cli_error_tips() {
    let json_err: serde_json::Error =
        serde_json::from_str::<serde_json::Value>("{bad}").unwrap_err();
    check(
        &CliError::JsonError(json_err).format_tip(),
        &expect![[r"
💡 JSON error:
   • JSON syntax error at line 1, column 2
"]],
    );

    let sqlite_err = CliError::SqliteError(rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
        None,
    ));
    check(
        &sqlite_err.format_tip(),
        &expect![[r"
💡 SQLite database error:
   • Database is locked by another process
"]],
    );

    let other_err = CliError::Other(eyre!("Column 'foo' not found"));
    check(
        &other_err.format_tip(),
        &expect![[r"
💡 Error details: Column 'foo' not found
"]],
    );
}

#[test]
fn ingest_subcommand_help() {
    let mut cmd = Cli::command();
    let sub = cmd.find_subcommand_mut("ingest").expect("ingest subcommand should exist");
    let help = sub.render_help().to_string();

    check(
        &help,
        &expect![[r"
Dynamically ingests a CSV/JSON file or directory into SQLite

Usage: ingest [OPTIONS] <PATH>

Arguments:
  <PATH>  Path to a CSV/JSON file or a directory containing CSV/JSON files

Options:
      --search-fields <SEARCH_FIELDS>  Column names to index for FTS and vector search (comma-separated or repeated; defaults to 'auto') [default: auto] [alias: --embed-cols]
      --name <NAME>                    Optional document/table name (defaults to file stem or directory name)
      --unique-cols <UNIQUE_COLS>      Optional column names with UNIQUE constraints (comma-separated or repeated)
      --force                          Drop and recreate existing tables for this document before ingesting
      --strategy <STRATEGY>            Indexing strategy after loading rows: none, fts, vector, or all [default: fts] [possible values: none, fts, vector, all]
      --base-delay <BASE_DELAY>        Base delay (in seconds) for exponential backoff on embedding rate limits (overrides config)
      --chunk-size <CHUNK_SIZE>        Number of rows per embedding request (overrides config)
      --concurrency <CONCURRENCY>      Maximum number of concurrent embedding requests (overrides config)
  -h, --help                           Print help
"]],
    );
}

#[test]
fn ingest_cli_search_fields_default_and_alias() {
    let parsed_default = Cli::try_parse_from(["gulfi", "ingest", "data.csv"]).unwrap();
    match parsed_default.command {
        Command::Ingest { embed_cols, .. } => assert_eq!(embed_cols, vec!["auto"]),
        other => panic!("expected Ingest, got {other:?}"),
    }

    let parsed_primary =
        Cli::try_parse_from(["gulfi", "ingest", "data.csv", "--search-fields", "title,body"])
            .unwrap();
    match parsed_primary.command {
        Command::Ingest { embed_cols, .. } => assert_eq!(embed_cols, vec!["title", "body"]),
        other => panic!("expected Ingest, got {other:?}"),
    }

    let parsed_alias =
        Cli::try_parse_from(["gulfi", "ingest", "data.csv", "--embed-cols", "title,body"]).unwrap();
    match parsed_alias.command {
        Command::Ingest { embed_cols, .. } => assert_eq!(embed_cols, vec!["title", "body"]),
        other => panic!("expected Ingest, got {other:?}"),
    }
}

#[test]
fn search_cli_parsing_defaults_and_flags() {
    let parsed_default = Cli::try_parse_from(["gulfi", "search", "rust"]).unwrap();
    match parsed_default.command {
        Command::Search {
            query, doc, strategy, filters, limit, no_limit, format, cols, ..
        } => {
            assert_eq!(query, "rust");
            assert_eq!(doc, None);
            assert_eq!(strategy, CliSearchStrategy::Fts);
            assert_eq!(filters, Vec::<String>::new());
            assert_eq!(limit, 20);
            assert!(!no_limit);
            assert_eq!(format, SearchOutputFormat::Json);
            assert_eq!(cols, Vec::<String>::new());
        }
        other => panic!("expected Search, got {other:?}"),
    }

    let parsed_flags = Cli::try_parse_from([
        "gulfi",
        "search",
        "rust",
        "-d",
        "notes",
        "-s",
        "rrf",
        "-f",
        "city=Cordoba",
        "-f",
        "age>=30",
        "-n",
        "5",
        "--format",
        "jsonl",
        "--cols",
        "score,title",
    ])
    .unwrap();
    match parsed_flags.command {
        Command::Search { doc, strategy, filters, limit, no_limit, format, cols, .. } => {
            assert_eq!(doc.as_deref(), Some("notes"));
            assert_eq!(strategy, CliSearchStrategy::Rrf);
            assert_eq!(filters, vec!["city=Cordoba", "age>=30"]);
            assert_eq!(limit, 5);
            assert!(!no_limit);
            assert_eq!(format, SearchOutputFormat::Jsonl);
            assert_eq!(cols, vec!["score", "title"]);
        }
        other => panic!("expected Search, got {other:?}"),
    }

    let parsed_ndjson =
        Cli::try_parse_from(["gulfi", "search", "rust", "--format", "ndjson"]).unwrap();
    match parsed_ndjson.command {
        Command::Search { format, .. } => assert_eq!(format, SearchOutputFormat::Jsonl),
        other => panic!("expected Search, got {other:?}"),
    }

    let parsed_no_limit = Cli::try_parse_from(["gulfi", "search", "rust", "--no-limit"]).unwrap();
    match parsed_no_limit.command {
        Command::Search { no_limit, .. } => assert!(no_limit),
        other => panic!("expected Search, got {other:?}"),
    }

    assert!(Cli::try_parse_from(["gulfi", "search", "rust", "-n", "5", "--no-limit"]).is_err());
}

#[test]
fn search_output_formatters() {
    let result = SearchResult {
        columns: vec![
            "score".into(),
            "title".into(),
            "city".into(),
            "input".into(),
            "match_type".into(),
        ],
        rows: vec![
            vec![
                "1.500".into(),
                "Rust Engineer".into(),
                "Cordoba".into(),
                "title: Rust Engineer".into(),
                "fts".into(),
            ],
            vec![
                "0.800".into(),
                "SQLite\nDeveloper".into(),
                "Mendoza".into(),
                "title: SQLite Developer".into(),
                "fts".into(),
            ],
        ],
    };

    // JSON hides synthetic `input` and `match_type` by default
    let json_out = format_results(&result, SearchOutputFormat::Json, &[]).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&json_out).unwrap();
    assert_eq!(parsed.as_array().unwrap().len(), 2);
    assert_eq!(parsed[0]["title"], "Rust Engineer");
    assert!(parsed[0].get("input").is_none());
    assert!(parsed[0].get("match_type").is_none());

    // JSONL outputs one compact JSON object per line and respects --cols
    let ndjson_out =
        format_results(&result, SearchOutputFormat::Jsonl, &["title".into(), "city".into()])
            .unwrap();
    let lines: Vec<&str> = ndjson_out.lines().collect();
    assert_eq!(lines.len(), 2);
    let first_row: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(first_row["city"], "Cordoba");
    assert!(first_row.get("score").is_none());
}

#[test]
// gulfi[verify cli.osc7501.progress-sequences]
fn osc7501_sequences() {
    // Spec-conformance check against the canonical example from the OSC 7501 docs:
    // https://www.superlogical.com/rex/docs/build/program-status
    let blocked = ProgramStatus::blocked(
        BlockedKind::Permission,
        "Apply 3 to add, 1 to change, 0 to destroy?",
    )
    .with_app("terraform");
    check(
        &blocked.format_sequence().escape_debug(),
        &expect![[
            r"\u{1b}]7501;state=blocked:kind=permission:app=terraform:msg=QXBwbHkgMyB0byBhZGQsIDEgdG8gY2hhbmdlLCAwIHRvIGRlc3Ryb3k/\u{1b}\\"
        ]],
    );

    let working = ProgramStatus::working("Embedding docs (2/4 chunks)")
        .with_id("ingest/vec")
        .with_progress(50);
    check(
        &working.format_sequence().escape_debug(),
        &expect![[
            r"\u{1b}]7501;state=working:app=gulfi:id=ingest/vec:progress=50:msg=RW1iZWRkaW5nIGRvY3MgKDIvNCBjaHVua3Mp\u{1b}\\"
        ]],
    );

    let clamped = ProgramStatus::working("Almost done").with_progress(150);
    check(
        &clamped.format_sequence().escape_debug(),
        &expect![[
            r"\u{1b}]7501;state=working:app=gulfi:progress=100:msg=QWxtb3N0IGRvbmU=\u{1b}\\"
        ]],
    );

    check(
        &ProgramStatus::idle("Serving at http://127.0.0.1:3000").format_sequence().escape_debug(),
        &expect![[
            r"\u{1b}]7501;state=idle:app=gulfi:msg=U2VydmluZyBhdCBodHRwOi8vMTI3LjAuMC4xOjMwMDA=\u{1b}\\"
        ]],
    );

    check(
        &ProgramStatus::done("Ingested 'articles' (42 rows)").format_sequence().escape_debug(),
        &expect![[
            r"\u{1b}]7501;state=done:app=gulfi:msg=SW5nZXN0ZWQgJ2FydGljbGVzJyAoNDIgcm93cyk=\u{1b}\\"
        ]],
    );

    check(
        &ProgramStatus::error("Ingest failed").format_sequence().escape_debug(),
        &expect![[r"\u{1b}]7501;state=error:app=gulfi:msg=SW5nZXN0IGZhaWxlZA==\u{1b}\\"]],
    );

    check(
        &ProgramStatus::clear().format_sequence().escape_debug(),
        &expect![[r"\u{1b}]7501;state=clear:app=gulfi\u{1b}\\"]],
    );
}

#[test]
fn startup_info_format() {
    let info = StartupInfo {
        version: "0.7.1",
        profile: "debug",
        target: "x86_64-unknown-linux-gnu",
        git_commit: Some("abc1234"),
        rustc: Some("rustc 1.99.1"),
        cc: "gcc (GCC) 16.2.0",
        linker: "GNU ld (GNU Binutils) 2.46",
        sqlite_version: Some("3.49.1".into()),
        vector_engine: "pure-rust cosine",
        db_path: Some("./gulfi.db".into()),
    };

    check(
        &info.format(),
        &expect![[r"
gulfi v0.7.1 (debug, x86_64-unknown-linux-gnu, abc1234)
  rustc:  rustc 1.99.1
  cc:     gcc (GCC) 16.2.0
  linker: GNU ld (GNU Binutils) 2.46
  sqlite: v3.49.1 (vector: pure-rust cosine)
  db:     ./gulfi.db
"]],
    );
}

#[test]
fn config_flag_parsed_globally() {
    use clap::Parser as _;
    use std::path::PathBuf;

    let before = Cli::try_parse_from(["gulfi", "--config", "/tmp/a.yml", "serve"])
        .expect("should parse --config before subcommand");
    assert_eq!(before.config, Some(PathBuf::from("/tmp/a.yml")));

    let after = Cli::try_parse_from(["gulfi", "serve", "-c", "/tmp/b.yml"])
        .expect("should parse -c after subcommand");
    assert_eq!(after.config, Some(PathBuf::from("/tmp/b.yml")));
}
