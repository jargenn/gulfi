import { describe, expect, it } from "vite-plus/test";
import type { DocumentSummary } from "../api/types";
import { activeDocument, formatBytes, indexModeLabel, initCatalog, updateCatalog } from "./state";

const makeDoc = (name: string, fts_count: number, vec_count: number): DocumentSummary => ({
  name,
  fields: [{ name: "body", unique: false, vec_input: true }],
  row_count: 42,
  fts_count,
  vec_count,
  size_bytes: 12_800,
  embedding_model: "text-embedding-3-small",
  updated_at: "2026-12-20 18:00:00",
});

describe("catalog TEA update", () => {
  // ui[verify catalog.selection.clear-when-empty]
  it("clears stale active selection when catalog is empty", () => {
    let [model, cmds] = initCatalog("deleted_doc");
    expect(cmds).toEqual([{ type: "FETCH_DOCUMENTS" }]);

    [model, cmds] = updateCatalog(model, {
      type: "LOAD_SUCCEEDED",
      documents: [],
    });
    expect(model.activeName).toBeNull();
    expect(cmds).toEqual([{ type: "SYNC_SELECTED_DOCUMENT", name: null }]);
  });

  // ui[verify catalog.selection.fallback-first]
  it("falls back to first available dataset when saved selection is missing", () => {
    let [model, cmds] = initCatalog("stale");
    const docs = [makeDoc("articles", 42, 42), makeDoc("notes", 42, 0)];

    [model, cmds] = updateCatalog(model, {
      type: "LOAD_SUCCEEDED",
      documents: docs,
    });
    expect(model.activeName).toBe("articles");
    expect(activeDocument(model)?.row_count).toBe(42);
    expect(cmds).toEqual([{ type: "SYNC_SELECTED_DOCUMENT", name: "articles" }]);
  });

  // ui[verify catalog.delete.select-next]
  it("deletes active dataset and selects next remaining dataset", () => {
    let [model, cmds] = initCatalog("articles");
    [model] = updateCatalog(model, {
      type: "LOAD_SUCCEEDED",
      documents: [makeDoc("articles", 42, 42), makeDoc("notes", 42, 0)],
    });

    [model, cmds] = updateCatalog(model, {
      type: "DELETE_REQUESTED",
      name: "articles",
    });
    expect(model.deletingName).toBe("articles");
    expect(cmds).toEqual([{ type: "DELETE_DOCUMENT", name: "articles" }]);

    [model, cmds] = updateCatalog(model, {
      type: "DELETE_SUCCEEDED",
      name: "articles",
    });
    expect(model.documents).toHaveLength(1);
    expect(model.activeName).toBe("notes");
    expect(cmds).toEqual([{ type: "SYNC_SELECTED_DOCUMENT", name: "notes" }]);
  });

  // ui[verify catalog.format.labels-and-sizes]
  it("formats Spanish index mode labels and byte sizes", () => {
    expect(indexModeLabel(makeDoc("a", 10, 10))).toBe("Búsqueda vectorial disponible");
    expect(indexModeLabel(makeDoc("b", 10, 0))).toBe("Solo FTS");
    expect(indexModeLabel(makeDoc("c", 0, 10))).toBe("Solo Vectores");
    expect(indexModeLabel(makeDoc("d", 0, 0))).toBe("Sin índice");
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(12_800)).toBe("12.5 KB");
    expect(formatBytes(2_621_440)).toBe("2.50 MB");
  });
});
