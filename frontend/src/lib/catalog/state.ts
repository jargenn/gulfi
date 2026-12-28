import type { DocumentSummary } from "../api/types";
import { noCmd, type UpdateResult, withCmd } from "../tea/runtime";

export interface CatalogModel {
  documents: DocumentSummary[];
  activeName: string | null;
  isLoading: boolean;
  deletingName: string | null;
  error: string | null;
}

export type CatalogMsg =
  | { type: "REFRESH_REQUESTED" }
  | { type: "LOAD_SUCCEEDED"; documents: DocumentSummary[] }
  | { type: "LOAD_FAILED"; error: string }
  | { type: "SELECT_DOCUMENT"; name: string | null }
  | { type: "DELETE_REQUESTED"; name: string }
  | { type: "DELETE_SUCCEEDED"; name: string }
  | { type: "DELETE_FAILED"; error: string };

export type CatalogCmd =
  | { type: "FETCH_DOCUMENTS" }
  | { type: "DELETE_DOCUMENT"; name: string }
  | { type: "SYNC_SELECTED_DOCUMENT"; name: string | null };

export function activeDocument(model: CatalogModel): DocumentSummary | null {
  if (!model.activeName) return null;
  return model.documents.find((d) => d.name === model.activeName) ?? null;
}

// ui[impl catalog.format.labels-and-sizes]
export function indexModeLabel(doc: DocumentSummary): string {
  if (doc.fts_count > 0 && doc.vec_count > 0) return "Búsqueda vectorial disponible";
  if (doc.fts_count > 0) return "Solo FTS";
  if (doc.vec_count > 0) return "Solo Vectores";
  return "Sin índice";
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(2)} MB`;
  return `${(mb / 1024).toFixed(2)} GB`;
}

function reconcileActiveName(documents: DocumentSummary[], current: string | null): string | null {
  if (documents.length === 0) return null;
  if (current && documents.some((doc) => doc.name === current)) {
    return current;
  }
  return documents[0].name;
}

export function initCatalog(savedName: string | null): UpdateResult<CatalogModel, CatalogCmd> {
  return withCmd(
    {
      documents: [],
      activeName: savedName,
      isLoading: true,
      deletingName: null,
      error: null,
    },
    { type: "FETCH_DOCUMENTS" },
  );
}

export function updateCatalog(
  model: CatalogModel,
  msg: CatalogMsg,
): UpdateResult<CatalogModel, CatalogCmd> {
  switch (msg.type) {
    case "REFRESH_REQUESTED":
      return withCmd({ ...model, isLoading: true, error: null }, { type: "FETCH_DOCUMENTS" });

    // ui[impl catalog.selection.clear-when-empty]
    // ui[impl catalog.selection.fallback-first]
    case "LOAD_SUCCEEDED": {
      const nextActive = reconcileActiveName(msg.documents, model.activeName);
      const nextModel: CatalogModel = {
        ...model,
        documents: msg.documents,
        activeName: nextActive,
        isLoading: false,
        error: null,
      };
      if (nextActive !== model.activeName) {
        return withCmd(nextModel, {
          type: "SYNC_SELECTED_DOCUMENT",
          name: nextActive,
        });
      }
      return noCmd(nextModel);
    }

    case "LOAD_FAILED":
      return noCmd({
        ...model,
        isLoading: false,
        error: msg.error,
      });

    case "SELECT_DOCUMENT":
      return withCmd(
        { ...model, activeName: msg.name },
        { type: "SYNC_SELECTED_DOCUMENT", name: msg.name },
      );

    case "DELETE_REQUESTED":
      return withCmd(
        { ...model, deletingName: msg.name, error: null },
        { type: "DELETE_DOCUMENT", name: msg.name },
      );

    // ui[impl catalog.delete.select-next]
    case "DELETE_SUCCEEDED": {
      const remaining = model.documents.filter((doc) => doc.name !== msg.name);
      const nextActive = reconcileActiveName(remaining, model.activeName);
      const nextModel: CatalogModel = {
        ...model,
        documents: remaining,
        activeName: nextActive,
        deletingName: null,
        error: null,
      };
      if (nextActive !== model.activeName) {
        return withCmd(nextModel, {
          type: "SYNC_SELECTED_DOCUMENT",
          name: nextActive,
        });
      }
      return noCmd(nextModel);
    }

    case "DELETE_FAILED":
      return noCmd({
        ...model,
        deletingName: null,
        error: msg.error,
      });
  }
}
