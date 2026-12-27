import { describe, expect, it } from "vite-plus/test";
import { filterSupportedFiles, isSupportedFilename } from "./files";
import {
  canSubmit,
  type IngestPreview,
  type IngestReport,
  init,
  update,
  visibleColumns,
} from "./state";

const sampleFile = () => new File(["id,title\n1,Hello"], "articles.csv");

const samplePreview: IngestPreview = {
  suggested_name: "articles",
  files: 1,
  schemas_differ: false,
  file_profiles: [
    {
      filename: "articles.csv",
      filetype: "csv",
      sampled_rows: 2,
      columns: [
        {
          raw_name: "ID",
          name: "id",
          col_type: "integer",
          non_null_count: 2,
          distinct_count: 2,
          avg_chars: 1,
          avg_words: 1,
          samples: ["1", "2"],
          suggested_embed: false,
          suggested_unique: true,
        },
        {
          raw_name: "Body",
          name: "body",
          col_type: "text",
          non_null_count: 2,
          distinct_count: 2,
          avg_chars: 48,
          avg_words: 8,
          samples: ["Hybrid search combines BM25 and cosine similarity."],
          suggested_embed: true,
          suggested_unique: false,
        },
      ],
    },
  ],
  profile: {
    sampled_rows: 2,
    columns: [
      {
        raw_name: "ID",
        name: "id",
        col_type: "integer",
        non_null_count: 2,
        distinct_count: 2,
        avg_chars: 1,
        avg_words: 1,
        samples: ["1", "2"],
        suggested_embed: false,
        suggested_unique: true,
      },
      {
        raw_name: "Body",
        name: "body",
        col_type: "text",
        non_null_count: 2,
        distinct_count: 2,
        avg_chars: 48,
        avg_words: 8,
        samples: ["Hybrid search combines BM25 and cosine similarity."],
        suggested_embed: true,
        suggested_unique: false,
      },
    ],
  },
};

const sampleReport: IngestReport = {
  document: { name: "articles", fields: [] },
  files_processed: 1,
  rows_inserted: 2,
  fts_synced: 2,
  vec_stats: null,
  elapsed_ms: 14,
};

describe("ingest TEA update", () => {
  // ui[verify ingest.preview.suggested-columns]
  it("emits PREVIEW_FILES on selection and pre-checks suggested columns", () => {
    let [model, cmds] = init();
    expect(model.step).toBe("drop");
    expect(cmds).toEqual([]);

    const file = sampleFile();
    [model, cmds] = update(model, {
      type: "FILES_SELECTED",
      files: [file],
      folderName: "corpus",
    });
    expect(model.step).toBe("previewing");
    expect(cmds).toEqual([{ type: "PREVIEW_FILES", files: [file], folderName: "corpus" }]);

    [model, cmds] = update(model, {
      type: "PREVIEW_SUCCEEDED",
      preview: samplePreview,
    });
    expect(model.step).toBe("configure");
    expect(cmds).toEqual([]);
    if (model.step !== "configure") return;

    expect(model.datasetName).toBe("articles");
    expect(model.includeCols).toEqual(["id", "body"]);
    expect(model.embedCols).toEqual(["body"]);
    expect(model.uniqueCols).toEqual(["id"]);
    expect(canSubmit(model)).toBe(true);
  });

  // ui[verify ingest.columns.toggle-consistency]
  it("keeps includeCols consistent when toggling include/embed/unique", () => {
    let [model] = init();
    [model] = update(model, { type: "FILES_SELECTED", files: [sampleFile()] });
    [model] = update(model, {
      type: "PREVIEW_SUCCEEDED",
      preview: samplePreview,
    });

    // Unchecking include also removes embed
    [model] = update(model, { type: "TOGGLE_INCLUDE_COL", col: "body" });
    if (model.step !== "configure") return;
    expect(model.includeCols).toEqual(["id"]);
    expect(model.embedCols).toEqual([]);
    expect(canSubmit(model)).toBe(false);

    // Re-checking embed automatically re-includes the column
    [model] = update(model, { type: "TOGGLE_EMBED_COL", col: "body" });
    if (model.step !== "configure") return;
    expect(model.includeCols).toEqual(["id", "body"]);
    expect(model.embedCols).toEqual(["body"]);
    expect(canSubmit(model)).toBe(true);
  });

  // ui[verify ingest.preview.heterogeneous-tabs]
  it("opens first file tab when schemas differ across files", () => {
    const mixedPreview: IngestPreview = {
      ...samplePreview,
      files: 2,
      schemas_differ: true,
      file_profiles: [
        samplePreview.file_profiles[0],
        {
          filename: "extra.jsonl",
          filetype: "jsonl",
          sampled_rows: 1,
          columns: [samplePreview.profile.columns[1]],
        },
      ],
    };

    let [model] = init();
    [model] = update(model, { type: "FILES_SELECTED", files: [sampleFile()] });
    [model] = update(model, {
      type: "PREVIEW_SUCCEEDED",
      preview: mixedPreview,
    });
    if (model.step !== "configure") return;

    expect(model.activeFileTab).toBe("articles.csv");
    expect(visibleColumns(model)).toHaveLength(2);

    [model] = update(model, { type: "SET_FILE_TAB", tab: "extra.jsonl" });
    if (model.step !== "configure") return;
    expect(visibleColumns(model)).toHaveLength(1);
  });

  // ui[verify ingest.stream.progress-and-select]
  it("emits SUBMIT_INGEST, tracks live file/FTS/embedding events, and emits SELECT_DOCUMENT on done", () => {
    let [model, cmds] = init();
    const file = sampleFile();
    [model] = update(model, { type: "FILES_SELECTED", files: [file] });
    [model] = update(model, {
      type: "PREVIEW_SUCCEEDED",
      preview: samplePreview,
    });
    [model] = update(model, { type: "SET_STRATEGY", strategy: "all" });
    [model, cmds] = update(model, { type: "SUBMIT_REQUESTED" });

    expect(model.step).toBe("submitting");
    expect(cmds).toHaveLength(1);
    expect(cmds[0].type).toBe("SUBMIT_INGEST");
    if (model.step !== "submitting") return;
    expect(model.progress.stage).toBe("uploading");

    [model] = update(model, {
      type: "INGEST_EVENT",
      event: {
        type: "file_processed",
        name: "articles.csv",
        rows: 100,
        elapsed_ms: 5,
      },
    });
    [model] = update(model, {
      type: "INGEST_EVENT",
      event: { type: "fts_completed", doc_name: "articles", rows: 100, elapsed_ms: 8 },
    });
    [model] = update(model, {
      type: "INGEST_EVENT",
      event: {
        type: "vec_started",
        doc_name: "articles",
        total_rows: 100,
        chunks: 4,
        chunk_size: 25,
      },
    });
    [model] = update(model, {
      type: "INGEST_EVENT",
      event: { type: "vec_chunk_completed", chunk_id: 0, elapsed_ms: 120 },
    });
    [model] = update(model, {
      type: "INGEST_EVENT",
      event: { type: "vec_chunk_completed", chunk_id: 1, elapsed_ms: 115 },
    });

    expect(model.step).toBe("submitting");
    if (model.step !== "submitting") return;
    expect(model.progress.stage).toBe("embeddings");
    expect(model.progress.filesDone).toBe(1);
    expect(model.progress.rowsLoaded).toBe(100);
    expect(model.progress.vecCompletedChunks).toBe(2);
    expect(model.progress.vecTotalChunks).toBe(4);
    expect(model.progress.percent).toBeGreaterThan(50);

    [model, cmds] = update(model, {
      type: "SUBMIT_SUCCEEDED",
      report: sampleReport,
    });
    expect(model.step).toBe("done");
    expect(cmds).toEqual([{ type: "SELECT_DOCUMENT", name: "articles" }]);
  });

  // ui[verify ingest.files.filter-supported]
  it("filters supported files and counts skipped files", () => {
    expect(isSupportedFilename("data.CSV")).toBe(true);
    expect(isSupportedFilename("notes.ndjson")).toBe(true);
    expect(isSupportedFilename("README.md")).toBe(false);

    const res = filterSupportedFiles([
      new File(["a"], "one.csv"),
      new File(["b"], "two.jsonl"),
      new File(["c"], "ignore.txt"),
    ]);
    expect(res.files.map((f) => f.name)).toEqual(["one.csv", "two.jsonl"]);
    expect(res.skipped).toBe(1);
  });
});
