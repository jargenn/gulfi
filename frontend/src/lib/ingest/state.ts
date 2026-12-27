import { noCmd, type UpdateResult, withCmd } from "../tea/runtime";

export type ColumnType = "integer" | "real" | "boolean" | "date" | "text";

export interface ColumnProfile {
  raw_name: string;
  name: string;
  col_type: ColumnType;
  non_null_count: number;
  distinct_count: number;
  avg_chars: number;
  avg_words: number;
  samples: string[];
  suggested_embed: boolean;
  suggested_unique: boolean;
}

export interface SchemaProfile {
  sampled_rows: number;
  columns: ColumnProfile[];
}

export interface FileSchemaPreview {
  filename: string;
  filetype: "csv" | "json" | "jsonl";
  sampled_rows: number;
  columns: ColumnProfile[];
}

export interface IngestPreview {
  suggested_name: string;
  files: number;
  profile: SchemaProfile;
  file_profiles: FileSchemaPreview[];
  schemas_differ: boolean;
}

export type IngestStrategy = "none" | "fts" | "vector" | "all";

export interface SyncStatistics {
  total_inserted: number;
  average: number;
  time_elapsed: number;
  failed_chunks?: number;
  errors?: string[];
}

export interface IngestReport {
  document: {
    name: string;
  };
  files_processed: number;
  rows_inserted: number;
  fts_synced: number | null;
  vec_stats: SyncStatistics | null;
  elapsed_ms: number;
}

export type IngestStreamEvent =
  | { type: "file_processed"; name: string; rows: number; elapsed_ms: number }
  | { type: "fts_started"; doc_name: string }
  | { type: "fts_completed"; doc_name: string; rows: number; elapsed_ms: number }
  | {
      type: "vec_started";
      doc_name: string;
      total_rows: number;
      chunks: number;
      chunk_size: number;
    }
  | { type: "vec_chunk_completed"; chunk_id: number; elapsed_ms: number }
  | {
      type: "vec_rate_limit";
      chunk_id: number;
      attempt: number;
      max_attempts: number;
    }
  | { type: "vec_chunk_error"; chunk_id: number; message: string }
  | { type: "done"; report: IngestReport }
  | { type: "error"; code?: string; err?: string };

export type IngestProgressStage = "uploading" | "files" | "fts" | "embeddings";

export interface IngestProgress {
  stage: IngestProgressStage;
  filesDone: number;
  rowsLoaded: number;
  ftsDone: boolean;
  vecTotalRows: number;
  vecTotalChunks: number;
  vecCompletedChunks: number;
  rateLimitNotice: string | null;
  percent: number;
}

export type IngestModel =
  | {
      step: "drop";
      isDragging: boolean;
      error: string | null;
    }
  | {
      step: "previewing";
      files: File[];
      fileNames: string[];
      skippedFiles: number;
      folderName: string | null;
    }
  | {
      step: "configure";
      files: File[];
      fileNames: string[];
      skippedFiles: number;
      preview: IngestPreview;
      activeFileTab: string;
      datasetName: string;
      includeCols: string[];
      embedCols: string[];
      uniqueCols: string[];
      strategy: IngestStrategy;
      force: boolean;
      error: string | null;
    }
  | {
      step: "submitting";
      files: File[];
      fileNames: string[];
      skippedFiles: number;
      preview: IngestPreview;
      activeFileTab: string;
      datasetName: string;
      includeCols: string[];
      embedCols: string[];
      uniqueCols: string[];
      strategy: IngestStrategy;
      force: boolean;
      progress: IngestProgress;
    }
  | {
      step: "done";
      report: IngestReport;
      datasetName: string;
    };

export type IngestMsg =
  | { type: "DRAG_ENTER" }
  | { type: "DRAG_LEAVE" }
  | {
      type: "FILES_SELECTED";
      files: File[];
      skipped?: number;
      folderName?: string | null;
    }
  | { type: "PREVIEW_SUCCEEDED"; preview: IngestPreview }
  | { type: "PREVIEW_FAILED"; error: string }
  | { type: "SET_FILE_TAB"; tab: string }
  | { type: "SET_NAME"; name: string }
  | { type: "SET_STRATEGY"; strategy: IngestStrategy }
  | { type: "TOGGLE_FORCE" }
  | { type: "TOGGLE_INCLUDE_COL"; col: string }
  | { type: "TOGGLE_EMBED_COL"; col: string }
  | { type: "TOGGLE_UNIQUE_COL"; col: string }
  | { type: "SUBMIT_REQUESTED" }
  | { type: "INGEST_EVENT"; event: IngestStreamEvent }
  | { type: "SUBMIT_SUCCEEDED"; report: IngestReport }
  | { type: "SUBMIT_FAILED"; error: string }
  | { type: "RESET" };

export type IngestCmd =
  | { type: "PREVIEW_FILES"; files: File[]; folderName: string | null }
  | {
      type: "SUBMIT_INGEST";
      payload: {
        files: File[];
        datasetName: string;
        includeCols: string[];
        embedCols: string[];
        uniqueCols: string[];
        strategy: IngestStrategy;
        force: boolean;
      };
    }
  | { type: "SELECT_DOCUMENT"; name: string };

export const SUPPORTED_EXTENSIONS = [".csv", ".tsv", ".json", ".jsonl", ".ndjson"] as const;

export function init(): UpdateResult<IngestModel, IngestCmd> {
  return noCmd({
    step: "drop",
    isDragging: false,
    error: null,
  });
}

function toggleInList(list: string[], item: string): string[] {
  return list.includes(item) ? list.filter((entry) => entry !== item) : [...list, item];
}

function ensureInList(list: string[], item: string): string[] {
  return list.includes(item) ? list : [...list, item];
}

// ui[impl ingest.columns.toggle-consistency]
export function canSubmit(model: IngestModel): boolean {
  return (
    model.step === "configure" &&
    model.embedCols.length > 0 &&
    model.includeCols.length > 0 &&
    model.datasetName.trim().length > 0
  );
}

export function visibleColumns(
  model: Extract<IngestModel, { step: "configure" }>,
): ColumnProfile[] {
  if (model.activeFileTab === "all" || !model.preview.schemas_differ) {
    return model.preview.profile.columns;
  }
  const found = model.preview.file_profiles.find((fp) => fp.filename === model.activeFileTab);
  return found ? found.columns : model.preview.profile.columns;
}

function initialProgress(): IngestProgress {
  return {
    stage: "uploading",
    filesDone: 0,
    rowsLoaded: 0,
    ftsDone: false,
    vecTotalRows: 0,
    vecTotalChunks: 0,
    vecCompletedChunks: 0,
    rateLimitNotice: null,
    percent: 5,
  };
}

export function progressStageLabel(progress: IngestProgress, totalFiles: number): string {
  switch (progress.stage) {
    case "uploading":
      return "Enviando archivos al servidor...";
    case "files":
      return `Leyendo archivos (${progress.filesDone}/${totalFiles})...`;
    case "fts":
      return "Construyendo índice de texto completo (FTS)...";
    case "embeddings":
      if (progress.vecTotalChunks > 0) {
        return `Generando embeddings: lote ${progress.vecCompletedChunks} de ${progress.vecTotalChunks} (${progress.vecTotalRows} filas)...`;
      }
      return "Generando embeddings...";
  }
}

function computeProgressPercent(
  p: IngestProgress,
  totalFiles: number,
  strategy: IngestStrategy,
): number {
  const hasVec = strategy === "vector" || strategy === "all";
  const hasFts = strategy === "fts" || strategy === "all";
  const filesWeight = hasVec ? 20 : hasFts ? 50 : 95;
  const ftsWeight = hasVec ? 15 : hasFts ? 45 : 0;
  const vecWeight = hasVec ? 63 : 0;

  const fileRatio = totalFiles > 0 ? Math.min(1, p.filesDone / totalFiles) : 1;
  let pct = Math.max(5, Math.round(fileRatio * filesWeight));

  if (p.stage === "fts") {
    pct = Math.max(pct, filesWeight + Math.round(ftsWeight * 0.4));
  }
  if (p.ftsDone) {
    pct = Math.max(pct, filesWeight + ftsWeight);
  }
  if (p.stage === "embeddings") {
    const base = filesWeight + (hasFts ? ftsWeight : 0);
    const vecRatio =
      p.vecTotalChunks > 0 ? Math.min(1, p.vecCompletedChunks / p.vecTotalChunks) : 0;
    pct = Math.max(pct, base + Math.round(vecRatio * vecWeight));
  }

  return Math.min(99, pct);
}

export function update(model: IngestModel, msg: IngestMsg): UpdateResult<IngestModel, IngestCmd> {
  switch (msg.type) {
    case "RESET":
      return init();

    case "DRAG_ENTER":
      if (model.step !== "drop") return noCmd(model);
      return noCmd({ ...model, isDragging: true });

    case "DRAG_LEAVE":
      if (model.step !== "drop") return noCmd(model);
      return noCmd({ ...model, isDragging: false });

    case "FILES_SELECTED": {
      const skipped = msg.skipped ?? 0;
      const folderName = msg.folderName ?? null;
      if (msg.files.length === 0) {
        return noCmd({
          step: "drop",
          isDragging: false,
          error:
            skipped > 0
              ? "No se encontraron archivos soportados (.csv, .tsv, .json, .jsonl, .ndjson) en la selección."
              : "Elegí al menos un archivo soportado (.csv, .tsv, .json, .jsonl, .ndjson).",
        });
      }
      return withCmd(
        {
          step: "previewing",
          files: msg.files,
          fileNames: msg.files.map((f) => f.name),
          skippedFiles: skipped,
          folderName,
        },
        { type: "PREVIEW_FILES", files: msg.files, folderName },
      );
    }

    // ui[impl ingest.preview.suggested-columns]
    // ui[impl ingest.preview.heterogeneous-tabs]
    case "PREVIEW_SUCCEEDED": {
      if (model.step !== "previewing") return noCmd(model);
      const cols = msg.preview.profile.columns;
      const includeCols = cols.map((c) => c.name);
      const suggestedEmbed = cols.filter((c) => c.suggested_embed).map((c) => c.name);
      const embedCols =
        suggestedEmbed.length > 0 ? suggestedEmbed : cols.slice(0, 1).map((c) => c.name);
      const uniqueCols = cols.filter((c) => c.suggested_unique).map((c) => c.name);
      const activeFileTab =
        msg.preview.schemas_differ && msg.preview.file_profiles.length > 0
          ? msg.preview.file_profiles[0].filename
          : "all";

      return noCmd({
        step: "configure",
        files: model.files,
        fileNames: model.fileNames,
        skippedFiles: model.skippedFiles,
        preview: msg.preview,
        activeFileTab,
        datasetName: msg.preview.suggested_name,
        includeCols,
        embedCols,
        uniqueCols,
        strategy: "fts",
        force: false,
        error: null,
      });
    }

    case "PREVIEW_FAILED":
      return noCmd({
        step: "drop",
        isDragging: false,
        error: msg.error,
      });

    case "SET_FILE_TAB":
      if (model.step !== "configure") return noCmd(model);
      return noCmd({ ...model, activeFileTab: msg.tab });

    case "SET_NAME":
      if (model.step !== "configure") return noCmd(model);
      return noCmd({ ...model, datasetName: msg.name, error: null });

    case "SET_STRATEGY":
      if (model.step !== "configure") return noCmd(model);
      return noCmd({ ...model, strategy: msg.strategy, error: null });

    case "TOGGLE_FORCE":
      if (model.step !== "configure") return noCmd(model);
      return noCmd({ ...model, force: !model.force, error: null });

    case "TOGGLE_INCLUDE_COL": {
      if (model.step !== "configure") return noCmd(model);
      const removing = model.includeCols.includes(msg.col);
      const includeCols = toggleInList(model.includeCols, msg.col);
      return noCmd({
        ...model,
        includeCols,
        embedCols: removing ? model.embedCols.filter((c) => c !== msg.col) : model.embedCols,
        uniqueCols: removing ? model.uniqueCols.filter((c) => c !== msg.col) : model.uniqueCols,
        error: null,
      });
    }

    case "TOGGLE_EMBED_COL": {
      if (model.step !== "configure") return noCmd(model);
      const adding = !model.embedCols.includes(msg.col);
      return noCmd({
        ...model,
        includeCols: adding ? ensureInList(model.includeCols, msg.col) : model.includeCols,
        embedCols: toggleInList(model.embedCols, msg.col),
        error: null,
      });
    }

    case "TOGGLE_UNIQUE_COL": {
      if (model.step !== "configure") return noCmd(model);
      const adding = !model.uniqueCols.includes(msg.col);
      return noCmd({
        ...model,
        includeCols: adding ? ensureInList(model.includeCols, msg.col) : model.includeCols,
        uniqueCols: toggleInList(model.uniqueCols, msg.col),
        error: null,
      });
    }

    // ui[impl ingest.stream.progress-and-select]
    case "SUBMIT_REQUESTED": {
      if (model.step !== "configure" || !canSubmit(model)) return noCmd(model);
      const datasetName = model.datasetName.trim();
      return withCmd(
        {
          step: "submitting",
          files: model.files,
          fileNames: model.fileNames,
          skippedFiles: model.skippedFiles,
          preview: model.preview,
          activeFileTab: model.activeFileTab,
          datasetName,
          includeCols: model.includeCols,
          embedCols: model.embedCols,
          uniqueCols: model.uniqueCols,
          strategy: model.strategy,
          force: model.force,
          progress: initialProgress(),
        },
        {
          type: "SUBMIT_INGEST",
          payload: {
            files: model.files,
            datasetName,
            includeCols: model.includeCols,
            embedCols: model.embedCols,
            uniqueCols: model.uniqueCols,
            strategy: model.strategy,
            force: model.force,
          },
        },
      );
    }

    case "INGEST_EVENT": {
      if (model.step !== "submitting") return noCmd(model);
      const p: IngestProgress = { ...model.progress };
      switch (msg.event.type) {
        case "file_processed":
          p.stage = "files";
          p.filesDone += 1;
          p.rowsLoaded += msg.event.rows;
          break;
        case "fts_started":
          p.stage = "fts";
          break;
        case "fts_completed":
          p.stage = "fts";
          p.ftsDone = true;
          break;
        case "vec_started":
          p.stage = "embeddings";
          p.vecTotalRows = msg.event.total_rows;
          p.vecTotalChunks = msg.event.chunks;
          p.vecCompletedChunks = 0;
          p.rateLimitNotice = null;
          break;
        case "vec_chunk_completed":
          p.stage = "embeddings";
          p.vecCompletedChunks += 1;
          p.rateLimitNotice = null;
          break;
        case "vec_rate_limit":
          p.stage = "embeddings";
          p.rateLimitNotice = `Límite de velocidad del proveedor en lote #${msg.event.chunk_id + 1} (reintento ${msg.event.attempt}/${msg.event.max_attempts})...`;
          break;
        case "vec_chunk_error":
          p.stage = "embeddings";
          p.rateLimitNotice = `Error en lote #${msg.event.chunk_id + 1}: ${msg.event.message}`;
          break;
        case "done":
        case "error":
          break;
      }
      p.percent = computeProgressPercent(p, model.files.length, model.strategy);
      return noCmd({ ...model, progress: p });
    }

    case "SUBMIT_SUCCEEDED":
      if (model.step !== "submitting") return noCmd(model);
      return withCmd(
        {
          step: "done",
          report: msg.report,
          datasetName: msg.report.document.name,
        },
        { type: "SELECT_DOCUMENT", name: msg.report.document.name },
      );

    case "SUBMIT_FAILED":
      if (model.step !== "submitting") return noCmd(model);
      return noCmd({
        step: "configure",
        files: model.files,
        fileNames: model.fileNames,
        skippedFiles: model.skippedFiles,
        preview: model.preview,
        activeFileTab: model.activeFileTab,
        datasetName: model.datasetName,
        includeCols: model.includeCols,
        embedCols: model.embedCols,
        uniqueCols: model.uniqueCols,
        strategy: model.strategy,
        force: model.force,
        error: msg.error,
      });
  }
}

export function buildPreviewFormData(files: File[], folderName: string | null = null): FormData {
  const form = new FormData();
  if (folderName?.trim()) {
    form.append("name", folderName.trim());
  }
  for (const file of files) {
    form.append("file", file, file.name);
  }
  return form;
}

export function buildIngestFormData(payload: {
  files: File[];
  datasetName: string;
  includeCols: string[];
  embedCols: string[];
  uniqueCols: string[];
  strategy: IngestStrategy;
  force: boolean;
}): FormData {
  const form = new FormData();
  for (const file of payload.files) {
    form.append("file", file, file.name);
  }
  form.append("name", payload.datasetName.trim());
  if (payload.includeCols.length > 0) {
    form.append("include_cols", payload.includeCols.join(","));
  }
  form.append("search_fields", payload.embedCols.join(","));
  if (payload.uniqueCols.length > 0) {
    form.append("unique_cols", payload.uniqueCols.join(","));
  }
  form.append("strategy", payload.strategy);
  if (payload.force) {
    form.append("force", "true");
  }
  return form;
}
