import type { SearchQueryParams, SearchSource, SearchStrategy } from "../api/types";
import { noCmd, type UpdateResult, withCmd } from "../tea/runtime";

export type { SearchQueryParams, SearchSource };

export const PAGE_SIZE = 10;
export const PAGE_SIZE_OPTIONS = [10, 25, 50, 100] as const;
export const CELL_PREVIEW_MAX_CHARS = 160;
const DEFAULT_HIDDEN_COLUMNS = new Set([
  "input",
  "vec_rank",
  "fts_rank",
  "vec_distance",
  "fts_score",
  "match_type",
]);

export interface SavedSearchSelection {
  query: string;
  strategy: SearchStrategy;
  peso_fts: number;
  peso_semantic: number;
  neighbors: number;
  columns: string[];
  rows: string[][];
}

export interface SearchModel {
  doc: string | null;
  hasVectors: boolean;
  query: string;
  strategy: SearchStrategy;
  lastExecutedQuery: string;
  lastExecutedStrategy: SearchStrategy;
  lastExecutedPesoFts: number;
  lastExecutedPesoSemantic: number;
  lastExecutedK: number;
  k: number;
  limit: number | null;
  pesoFts: number;
  pesoSemantic: number;
  isLoading: boolean;
  hasSearched: boolean;
  startedAt: number | null;
  elapsedMs: number | null;
  error: string | null;
  statusMessage: string;
  columns: string[];
  columnOrder: number[];
  hiddenColumnIndices: number[];
  rows: string[][];
  page: number;
  pageSize: number;
  expandedCells: string[];
  inspectedRowIndex: number | null;
  selectedColumns: number[];
  selectedRows: number[];
  lastSelectedRow: number | null;
  accumulatedSelections: SavedSearchSelection[];
  favoritePromptOpen: boolean;
  favoriteNameDraft: string;
  favoriteSaved: boolean;
  isSavingFavorite: boolean;
}

export type SearchMsg =
  | { type: "DOCUMENT_CHANGED"; doc: string | null; hasVectors?: boolean }
  | { type: "HYDRATE_URL_PARAMS"; urlSearch: string }
  | { type: "SET_QUERY"; query: string }
  | { type: "SELECT_HISTORY_QUERY"; query: string }
  | { type: "INSERT_FILTER_CHIP"; field: string }
  | { type: "SET_STRATEGY"; strategy: SearchStrategy }
  | { type: "SET_K"; k: number }
  | { type: "SET_LIMIT"; limit: number | null }
  | { type: "SET_BALANCE"; pesoFts: number }
  | { type: "SEARCH_SUBMITTED"; now?: number }
  | { type: "SEARCH_CANCELLED" }
  | {
      type: "SEARCH_SUCCEEDED";
      columns: string[];
      rows: string[][];
      now?: number;
    }
  | { type: "SEARCH_FAILED"; error: string }
  | { type: "SET_PAGE"; page: number }
  | { type: "SET_PAGE_SIZE"; pageSize: number }
  | { type: "TOGGLE_CELL"; key: string }
  | { type: "OPEN_ROW_DRAWER"; rowIndex: number }
  | { type: "CLOSE_ROW_DRAWER" }
  | { type: "TOGGLE_COLUMN"; columnIndex: number }
  | { type: "TOGGLE_COLUMN_VISIBILITY"; columnIndex: number }
  | { type: "REORDER_COLUMN"; fromColIndex: number; toColIndex: number }
  | { type: "RESET_COLUMN_ORDER" }
  | { type: "TOGGLE_ROW"; rowIndex: number; shiftKey?: boolean }
  | { type: "TOGGLE_PAGE_ROWS" }
  | { type: "RESET_DOWNLOAD" }
  | { type: "DOWNLOAD_CSV_REQUESTED" }
  | { type: "SAVE_FAVORITE_REQUESTED" }
  | { type: "SET_FAVORITE_NAME"; name: string }
  | { type: "CANCEL_FAVORITE_PROMPT" }
  | { type: "SAVE_FAVORITE_CONFIRMED" }
  | { type: "SAVE_FAVORITE_SUCCEEDED" }
  | { type: "SAVE_FAVORITE_FAILED"; error: string };

export type SearchCmd =
  | { type: "FETCH_SEARCH"; params: SearchQueryParams }
  | { type: "CANCEL_SEARCH" }
  | { type: "FOCUS_SEARCH_INPUT" }
  | { type: "DOWNLOAD_CSV"; csv: string; filename: string }
  | {
      type: "SAVE_FAVORITE";
      doc: string;
      nombre: string;
      data: string[];
      busquedas: SearchSource[];
    };

// ui[impl search.cells.strip-and-truncate]
export function stripHtml(cell: string): string {
  return cell
    .replace(/<[^>]*>/g, "")
    .replace(/\n/g, "")
    .trim();
}

export function cellKey(rowIndex: number, colIndex: number): string {
  return `${rowIndex}:${colIndex}`;
}

export function isCellLong(cell: string): boolean {
  return stripHtml(cell).length > CELL_PREVIEW_MAX_CHARS;
}

export function cellPreviewText(cell: string): string {
  const plain = stripHtml(cell);
  if (plain.length <= CELL_PREVIEW_MAX_CHARS) return plain;
  return `${plain.slice(0, CELL_PREVIEW_MAX_CHARS).trimEnd()}…`;
}

export function totalPages(model: SearchModel): number {
  const size = model.pageSize > 0 ? model.pageSize : PAGE_SIZE;
  return Math.max(1, Math.ceil(model.rows.length / size));
}

// ui[impl search.results.paginate-and-select]
export function pageRows(model: SearchModel): string[][] {
  const size = model.pageSize > 0 ? model.pageSize : PAGE_SIZE;
  const start = model.page * size;
  return model.rows.slice(start, start + size);
}

export function escapeCsvCell(value: string): string {
  if (/[",\r\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}

export interface ExportSelection {
  colIndices: number[];
  rowIndices: number[];
  totalRowCount: number;
  columnCount: number;
  searchCount: number;
  csv: string;
  flatValues: string[];
  busquedas: SearchSource[];
  weightLabel: string;
}

// ui[impl search.columns.reorder-and-export]
export function reorderColumnOrder(
  order: number[],
  fromColIndex: number,
  toColIndex: number,
): number[] {
  if (fromColIndex === toColIndex) return order;
  const fromPos = order.indexOf(fromColIndex);
  const toPos = order.indexOf(toColIndex);
  if (fromPos === -1 || toPos === -1) return order;
  const next = [...order];
  const [moved] = next.splice(fromPos, 1);
  next.splice(toPos, 0, moved);
  return next;
}

export function effectiveColumnOrder(model: SearchModel): number[] {
  if (model.columnOrder.length === model.columns.length) {
    return model.columnOrder;
  }
  return model.columns.map((_, idx) => idx);
}

export function visibleColumnIndices(model: SearchModel): number[] {
  return effectiveColumnOrder(model).filter((idx) => !model.hiddenColumnIndices.includes(idx));
}

function snapshotCurrentSelection(model: SearchModel): {
  colIndices: number[];
  rowIndices: number[];
  batch: SavedSearchSelection | null;
} {
  const hasCols = model.selectedColumns.length > 0;
  const hasRows = model.selectedRows.length > 0;
  if ((!hasCols && !hasRows) || model.rows.length === 0) {
    return { colIndices: [], rowIndices: [], batch: null };
  }

  const order = effectiveColumnOrder(model);
  const colIndices = hasCols
    ? [...model.selectedColumns].sort((a, b) => order.indexOf(a) - order.indexOf(b))
    : visibleColumnIndices(model);
  const rowIndices = hasRows
    ? [...model.selectedRows].sort((a, b) => a - b)
    : model.rows.map((_, idx) => idx);

  if (colIndices.length === 0 || rowIndices.length === 0) {
    return { colIndices: [], rowIndices: [], batch: null };
  }

  const columns = colIndices.map((c) => model.columns[c] ?? "");
  const rows: string[][] = [];
  for (const r of rowIndices) {
    const row = model.rows[r];
    if (!row) continue;
    rows.push(colIndices.map((c) => stripHtml(row[c] ?? "")));
  }

  if (rows.length === 0) {
    return { colIndices: [], rowIndices: [], batch: null };
  }

  const useExecuted = Boolean(model.lastExecutedQuery);
  return {
    colIndices,
    rowIndices,
    batch: {
      query: useExecuted ? model.lastExecutedQuery : model.query,
      strategy: useExecuted ? model.lastExecutedStrategy : model.strategy,
      peso_fts: useExecuted ? model.lastExecutedPesoFts : model.pesoFts,
      peso_semantic: useExecuted ? model.lastExecutedPesoSemantic : model.pesoSemantic,
      neighbors: useExecuted ? model.lastExecutedK : model.k,
      columns,
      rows,
    },
  };
}

// ui[impl search.selection.persist-across-queries]
export function buildExportSelection(model: SearchModel): ExportSelection {
  const current = snapshotCurrentSelection(model);
  const batches: SavedSearchSelection[] = current.batch
    ? [...model.accumulatedSelections, current.batch]
    : [...model.accumulatedSelections];

  if (batches.length === 0) {
    return {
      colIndices: [],
      rowIndices: [],
      totalRowCount: 0,
      columnCount: 0,
      searchCount: 0,
      csv: "",
      flatValues: [],
      busquedas: [],
      weightLabel: "0 KB",
    };
  }

  const unifiedColumns: string[] = [];
  for (const batch of batches) {
    for (const col of batch.columns) {
      if (!unifiedColumns.includes(col)) {
        unifiedColumns.push(col);
      }
    }
  }

  const headerLine = unifiedColumns.length > 1 ? [unifiedColumns.map(escapeCsvCell).join(",")] : [];

  const dataLines: string[] = [];
  const flatValues: string[] = [];
  const busquedas: SearchSource[] = [];
  const seenSources = new Set<string>();

  for (const batch of batches) {
    const sourceKey = `${batch.strategy}:${batch.query}:${batch.neighbors}:${batch.peso_fts}:${batch.peso_semantic}`;
    if (!seenSources.has(sourceKey)) {
      seenSources.add(sourceKey);
      busquedas.push({
        query: batch.query,
        strategy: batch.strategy,
        peso_fts: batch.peso_fts,
        peso_semantic: batch.peso_semantic,
        neighbors: batch.neighbors,
      });
    }

    const colMap = new Map<string, number>();
    batch.columns.forEach((col, idx) => colMap.set(col, idx));

    for (const row of batch.rows) {
      const aligned = unifiedColumns.map((col) => {
        const idx = colMap.get(col);
        return idx !== undefined ? (row[idx] ?? "") : "";
      });
      dataLines.push(aligned.map(escapeCsvCell).join(","));
      flatValues.push(aligned.length === 1 ? aligned[0] : aligned.join(" | "));
    }
  }

  const csv = [...headerLine, ...dataLines].join("\n");
  const bytes = new TextEncoder().encode(csv).length;
  const weightLabel = `${(bytes / 1024).toFixed(2)} KB`;

  return {
    colIndices: current.colIndices,
    rowIndices: current.rowIndices,
    totalRowCount: dataLines.length,
    columnCount: unifiedColumns.length,
    searchCount: busquedas.length,
    csv,
    flatValues,
    busquedas,
    weightLabel,
  };
}

export function buildSearchParams(model: SearchModel): SearchQueryParams {
  const params: SearchQueryParams = {
    query: model.query,
    document: model.doc ?? "",
    strategy: model.strategy,
    peso_fts: model.pesoFts,
    peso_semantic: model.pesoSemantic,
    k: model.k,
  };
  if (model.limit !== null && Number.isFinite(model.limit) && model.limit > 0) {
    params.limit = Math.floor(model.limit);
  }
  return params;
}

// ui[impl search.filters.append-chips]
export function appendFilterChip(currentQuery: string, field: string): string {
  const trimmed = currentQuery.trim();
  const token = `${field}:`;
  if (!trimmed) return token;
  if (trimmed.endsWith(",")) return `${trimmed} ${token}`;
  return `${trimmed}, ${token}`;
}

// ui[impl search.url.hydrate-params]
// ui[impl search.strategy.fts-fallback]
export function initSearch(
  doc: string | null,
  urlSearch = "",
  hasVectors = true,
): UpdateResult<SearchModel, SearchCmd> {
  const params = new URLSearchParams(urlSearch);
  const rawStrategy = params.get("strategy");
  const strategy: SearchStrategy =
    rawStrategy === "ReciprocalRankFusion" && hasVectors ? "ReciprocalRankFusion" : "Fts";
  const pesoFts = Number(params.get("peso_fts")) || 50;
  const pesoSemantic = Number(params.get("peso_semantic")) || 100 - pesoFts;
  const rawLimit = Number(params.get("limit"));
  const limit = Number.isFinite(rawLimit) && rawLimit > 0 ? Math.floor(rawLimit) : null;

  return noCmd({
    doc,
    hasVectors,
    query: params.get("query") || "",
    strategy,
    lastExecutedQuery: "",
    lastExecutedStrategy: strategy,
    lastExecutedPesoFts: pesoFts,
    lastExecutedPesoSemantic: pesoSemantic,
    lastExecutedK: Number(params.get("neighbors")) || Number(params.get("k")) || 1000,
    k: Number(params.get("neighbors")) || Number(params.get("k")) || 1000,
    limit,
    pesoFts,
    pesoSemantic,
    isLoading: false,
    hasSearched: false,
    startedAt: null,
    elapsedMs: null,
    error: null,
    statusMessage: "",
    columns: [],
    columnOrder: [],
    hiddenColumnIndices: [],
    rows: [],
    page: 0,
    pageSize: PAGE_SIZE,
    expandedCells: [],
    inspectedRowIndex: null,
    selectedColumns: [],
    selectedRows: [],
    lastSelectedRow: null,
    accumulatedSelections: [],
    favoritePromptOpen: false,
    favoriteNameDraft: "",
    favoriteSaved: false,
    isSavingFavorite: false,
  });
}

export function updateSearch(
  model: SearchModel,
  msg: SearchMsg,
): UpdateResult<SearchModel, SearchCmd> {
  switch (msg.type) {
    case "DOCUMENT_CHANGED": {
      const hasVectors = msg.hasVectors ?? model.hasVectors;
      const strategy =
        !hasVectors && model.strategy === "ReciprocalRankFusion" ? "Fts" : model.strategy;
      const docChanged = msg.doc !== model.doc;
      return noCmd({
        ...model,
        doc: msg.doc,
        hasVectors,
        strategy,
        columnOrder: docChanged ? [] : model.columnOrder,
        accumulatedSelections: docChanged ? [] : model.accumulatedSelections,
        selectedColumns: docChanged ? [] : model.selectedColumns,
        selectedRows: docChanged ? [] : model.selectedRows,
        lastSelectedRow: docChanged ? null : model.lastSelectedRow,
      });
    }

    case "HYDRATE_URL_PARAMS": {
      const params = new URLSearchParams(msg.urlSearch);
      const query = params.get("query");
      if (!query) return noCmd(model);
      const rawStrategy = params.get("strategy");
      const strategy: SearchStrategy =
        rawStrategy === "ReciprocalRankFusion" && model.hasVectors ? "ReciprocalRankFusion" : "Fts";
      const pesoFts = Number(params.get("peso_fts")) || model.pesoFts;
      const pesoSemantic = Number(params.get("peso_semantic")) || 100 - pesoFts;
      const k = Number(params.get("neighbors")) || Number(params.get("k")) || model.k;
      const rawLimit = Number(params.get("limit"));
      const limit = Number.isFinite(rawLimit) && rawLimit > 0 ? Math.floor(rawLimit) : model.limit;
      return noCmd({
        ...model,
        query,
        strategy,
        k,
        limit,
        pesoFts,
        pesoSemantic,
      });
    }

    case "SET_QUERY":
      return noCmd({ ...model, query: msg.query });

    case "SELECT_HISTORY_QUERY":
      return withCmd({ ...model, query: msg.query }, { type: "FOCUS_SEARCH_INPUT" });

    case "INSERT_FILTER_CHIP":
      return withCmd(
        { ...model, query: appendFilterChip(model.query, msg.field) },
        { type: "FOCUS_SEARCH_INPUT" },
      );

    case "SET_STRATEGY": {
      if (msg.strategy === "ReciprocalRankFusion" && !model.hasVectors) {
        return noCmd(model);
      }
      return noCmd({ ...model, strategy: msg.strategy });
    }

    case "SET_K":
      return noCmd({ ...model, k: msg.k });

    // ui[impl search.params.result-limit]
    case "SET_LIMIT": {
      const limit =
        msg.limit !== null && Number.isFinite(msg.limit) && msg.limit > 0
          ? Math.floor(msg.limit)
          : null;
      return noCmd({ ...model, limit });
    }

    case "SET_BALANCE": {
      const clamped = Math.max(0, Math.min(100, msg.pesoFts));
      return noCmd({
        ...model,
        pesoFts: clamped,
        pesoSemantic: 100 - clamped,
      });
    }

    case "SEARCH_SUBMITTED": {
      if (!model.query.trim()) return noCmd(model);
      const committed = snapshotCurrentSelection(model).batch;
      const accumulatedSelections = committed
        ? [...model.accumulatedSelections, committed]
        : model.accumulatedSelections;
      const next: SearchModel = {
        ...model,
        lastExecutedQuery: model.query,
        lastExecutedStrategy: model.strategy,
        lastExecutedPesoFts: model.pesoFts,
        lastExecutedPesoSemantic: model.pesoSemantic,
        lastExecutedK: model.k,
        isLoading: true,
        hasSearched: true,
        startedAt: msg.now ?? Date.now(),
        elapsedMs: null,
        error: null,
        statusMessage: "Buscando resultados...",
        columns: [],
        hiddenColumnIndices: [],
        rows: [],
        page: 0,
        expandedCells: [],
        inspectedRowIndex: null,
        selectedColumns: [],
        selectedRows: [],
        lastSelectedRow: null,
        accumulatedSelections,
        favoritePromptOpen: false,
        favoriteNameDraft: "",
        favoriteSaved: false,
        isSavingFavorite: false,
      };
      return withCmd(next, {
        type: "FETCH_SEARCH",
        params: buildSearchParams(next),
      });
    }

    case "SEARCH_CANCELLED":
      return withCmd(
        {
          ...model,
          isLoading: false,
          statusMessage:
            model.rows.length > 0 ? `Se encontraron ${model.rows.length} resultados` : "",
        },
        { type: "CANCEL_SEARCH" },
      );

    case "SEARCH_SUCCEEDED": {
      const hiddenColumnIndices = msg.columns
        .map((name, idx) => (DEFAULT_HIDDEN_COLUMNS.has(name) ? idx : -1))
        .filter((idx) => idx >= 0);
      const defaultOrder = msg.columns.map((_, idx) => idx);
      const columnOrder =
        model.columnOrder.length === msg.columns.length &&
        model.columnOrder.every((idx) => idx >= 0 && idx < msg.columns.length)
          ? model.columnOrder
          : defaultOrder;
      const elapsedMs =
        model.startedAt !== null ? Math.max(0, (msg.now ?? Date.now()) - model.startedAt) : null;
      const timing = elapsedMs !== null ? ` · ${elapsedMs} ms` : "";
      const countLabel = msg.rows.length === 1 ? "1 resultado" : `${msg.rows.length} resultados`;
      return noCmd({
        ...model,
        isLoading: false,
        columns: msg.columns,
        columnOrder,
        hiddenColumnIndices,
        rows: msg.rows,
        elapsedMs,
        statusMessage: `Se encontraron ${countLabel}${timing}`,
      });
    }

    case "SEARCH_FAILED":
      return noCmd({
        ...model,
        isLoading: false,
        error: msg.error,
      });

    case "SET_PAGE": {
      const maxPage = totalPages(model) - 1;
      const page = Math.max(0, Math.min(maxPage, msg.page));
      return noCmd({ ...model, page });
    }

    case "SET_PAGE_SIZE": {
      const pageSize =
        Number.isFinite(msg.pageSize) && msg.pageSize > 0 ? Math.floor(msg.pageSize) : PAGE_SIZE;
      return noCmd({ ...model, pageSize, page: 0 });
    }

    case "TOGGLE_CELL": {
      const expanded = model.expandedCells.includes(msg.key)
        ? model.expandedCells.filter((k) => k !== msg.key)
        : [...model.expandedCells, msg.key];
      return noCmd({ ...model, expandedCells: expanded });
    }

    case "OPEN_ROW_DRAWER":
      if (msg.rowIndex < 0 || msg.rowIndex >= model.rows.length) {
        return noCmd(model);
      }
      return noCmd({ ...model, inspectedRowIndex: msg.rowIndex });

    case "CLOSE_ROW_DRAWER":
      return noCmd({ ...model, inspectedRowIndex: null });

    case "TOGGLE_COLUMN": {
      if (msg.columnIndex < 0 || msg.columnIndex >= model.columns.length) {
        return noCmd(model);
      }
      const exists = model.selectedColumns.includes(msg.columnIndex);
      const selectedColumns = exists
        ? model.selectedColumns.filter((c) => c !== msg.columnIndex)
        : [...model.selectedColumns, msg.columnIndex];
      return noCmd({
        ...model,
        selectedColumns,
        favoriteSaved: false,
      });
    }

    // ui[impl search.columns.debug-hidden-default]
    case "TOGGLE_COLUMN_VISIBILITY": {
      if (msg.columnIndex < 0 || msg.columnIndex >= model.columns.length) {
        return noCmd(model);
      }
      const isHidden = model.hiddenColumnIndices.includes(msg.columnIndex);
      const hiddenColumnIndices = isHidden
        ? model.hiddenColumnIndices.filter((c) => c !== msg.columnIndex)
        : [...model.hiddenColumnIndices, msg.columnIndex];
      const selectedColumns = isHidden
        ? model.selectedColumns
        : model.selectedColumns.filter((c) => c !== msg.columnIndex);
      return noCmd({
        ...model,
        hiddenColumnIndices,
        selectedColumns,
      });
    }

    case "REORDER_COLUMN": {
      const currentOrder = effectiveColumnOrder(model);
      const nextOrder = reorderColumnOrder(currentOrder, msg.fromColIndex, msg.toColIndex);
      return noCmd({
        ...model,
        columnOrder: nextOrder,
      });
    }

    case "RESET_COLUMN_ORDER":
      return noCmd({
        ...model,
        columnOrder: model.columns.map((_, idx) => idx),
      });

    case "TOGGLE_ROW": {
      if (msg.rowIndex < 0 || msg.rowIndex >= model.rows.length) {
        return noCmd(model);
      }
      if (msg.shiftKey && model.lastSelectedRow !== null) {
        const start = Math.min(model.lastSelectedRow, msg.rowIndex);
        const end = Math.max(model.lastSelectedRow, msg.rowIndex);
        const nextSet = new Set(model.selectedRows);
        for (let i = start; i <= end; i++) {
          nextSet.add(i);
        }
        return noCmd({
          ...model,
          selectedRows: Array.from(nextSet).sort((a, b) => a - b),
          lastSelectedRow: msg.rowIndex,
          favoriteSaved: false,
        });
      }

      const exists = model.selectedRows.includes(msg.rowIndex);
      const selectedRows = exists
        ? model.selectedRows.filter((r) => r !== msg.rowIndex)
        : [...model.selectedRows, msg.rowIndex].sort((a, b) => a - b);
      return noCmd({
        ...model,
        selectedRows,
        lastSelectedRow: msg.rowIndex,
        favoriteSaved: false,
      });
    }

    case "TOGGLE_PAGE_ROWS": {
      const size = model.pageSize > 0 ? model.pageSize : PAGE_SIZE;
      const start = model.page * size;
      const end = Math.min(model.rows.length, start + size);
      const pageIndices: number[] = [];
      for (let i = start; i < end; i++) pageIndices.push(i);
      if (pageIndices.length === 0) return noCmd(model);

      const selectedSet = new Set(model.selectedRows);
      const allSelected = pageIndices.every((i) => selectedSet.has(i));
      if (allSelected) {
        for (const i of pageIndices) selectedSet.delete(i);
      } else {
        for (const i of pageIndices) selectedSet.add(i);
      }
      return noCmd({
        ...model,
        selectedRows: Array.from(selectedSet).sort((a, b) => a - b),
        lastSelectedRow: pageIndices[pageIndices.length - 1] ?? null,
        favoriteSaved: false,
      });
    }

    case "RESET_DOWNLOAD":
      return noCmd({
        ...model,
        selectedColumns: [],
        selectedRows: [],
        lastSelectedRow: null,
        accumulatedSelections: [],
        favoritePromptOpen: false,
        favoriteNameDraft: "",
        favoriteSaved: false,
        isSavingFavorite: false,
      });

    case "DOWNLOAD_CSV_REQUESTED": {
      const exported = buildExportSelection(model);
      if (exported.totalRowCount === 0) return noCmd(model);
      const dateStamp = new Date().toLocaleDateString("es-AR").replace(/\//g, "");
      const filename = `busqueda_${model.query.replace(/\s+/g, "_")}_${dateStamp}.csv`;
      return withCmd(
        {
          ...model,
          selectedColumns: [],
          selectedRows: [],
          lastSelectedRow: null,
          accumulatedSelections: [],
        },
        {
          type: "DOWNLOAD_CSV",
          csv: exported.csv,
          filename,
        },
      );
    }

    // ui[impl search.favorites.inline-prompt]
    case "SAVE_FAVORITE_REQUESTED": {
      const exported = buildExportSelection(model);
      if (exported.flatValues.length === 0 || !model.doc) {
        return noCmd(model);
      }
      return noCmd({
        ...model,
        favoritePromptOpen: true,
        favoriteNameDraft: "",
        favoriteSaved: false,
      });
    }

    case "SET_FAVORITE_NAME":
      return noCmd({ ...model, favoriteNameDraft: msg.name });

    case "CANCEL_FAVORITE_PROMPT":
      return noCmd({
        ...model,
        favoritePromptOpen: false,
        favoriteNameDraft: "",
        isSavingFavorite: false,
      });

    case "SAVE_FAVORITE_CONFIRMED": {
      if (model.isSavingFavorite) {
        return noCmd(model);
      }
      const exported = buildExportSelection(model);
      if (!model.doc || exported.flatValues.length === 0) {
        return noCmd(model);
      }
      const sanitized = model.favoriteNameDraft.replace(/[^a-zA-Z0-9_\-\s]/g, "").trim();
      if (!sanitized) return noCmd(model);
      return withCmd(
        { ...model, isSavingFavorite: true, error: null },
        {
          type: "SAVE_FAVORITE",
          doc: model.doc,
          nombre: sanitized,
          data: exported.flatValues,
          busquedas: exported.busquedas,
        },
      );
    }

    case "SAVE_FAVORITE_SUCCEEDED":
      return noCmd({
        ...model,
        isSavingFavorite: false,
        favoritePromptOpen: false,
        favoriteNameDraft: "",
        favoriteSaved: true,
      });

    case "SAVE_FAVORITE_FAILED":
      return noCmd({
        ...model,
        isSavingFavorite: false,
        error: msg.error,
      });
  }
}
