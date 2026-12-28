import { describe, expect, it } from "vite-plus/test";
import {
  appendFilterChip,
  buildExportSelection,
  buildSearchParams,
  CELL_PREVIEW_MAX_CHARS,
  cellKey,
  cellPreviewText,
  initSearch,
  isCellLong,
  PAGE_SIZE,
  pageRows,
  stripHtml,
  totalPages,
  updateSearch,
  visibleColumnIndices,
} from "./state";

describe("search TEA update", () => {
  // ui[verify search.url.hydrate-params]
  it("hydrates initial state from URL search params", () => {
    const [model] = initSearch(
      "candidates",
      "?query=rust&strategy=ReciprocalRankFusion&peso_fts=70&peso_semantic=30&neighbors=50",
      true,
    );
    expect(model.query).toBe("rust");
    expect(model.strategy).toBe("ReciprocalRankFusion");
    expect(model.pesoFts).toBe(70);
    expect(model.pesoSemantic).toBe(30);
    expect(model.k).toBe(50);
  });

  // ui[verify search.strategy.fts-fallback]
  it("falls back to Fts when active dataset has no vectors", () => {
    let [model] = initSearch("candidates", "?strategy=ReciprocalRankFusion", true);
    expect(model.strategy).toBe("ReciprocalRankFusion");

    [model] = updateSearch(model, {
      type: "DOCUMENT_CHANGED",
      doc: "notes",
      hasVectors: false,
    });
    expect(model.strategy).toBe("Fts");
    expect(model.hasVectors).toBe(false);

    [model] = updateSearch(model, {
      type: "SET_STRATEGY",
      strategy: "ReciprocalRankFusion",
    });
    expect(model.strategy).toBe("Fts");
  });

  // ui[verify search.results.paginate-and-select]
  it("fetches results, tracks elapsed ms, paginates purely, and selects columns", () => {
    let [model, cmds] = initSearch("candidates");
    [model] = updateSearch(model, { type: "SET_QUERY", query: "rust" });
    [model, cmds] = updateSearch(model, { type: "SEARCH_SUBMITTED", now: 100 });
    expect(model.isLoading).toBe(true);
    expect(model.hasSearched).toBe(true);
    expect(cmds[0]?.type).toBe("FETCH_SEARCH");

    const batch = Array.from({ length: PAGE_SIZE + 3 }, (_, i) => [
      `user${i}@example.com`,
      `<b>Rust</b> engineer #${i}`,
    ]);
    [model, cmds] = updateSearch(model, {
      type: "SEARCH_SUCCEEDED",
      columns: ["email", "bio"],
      rows: batch,
      now: 118,
    });

    expect(model.isLoading).toBe(false);
    expect(model.elapsedMs).toBe(18);
    expect(model.statusMessage).toContain("13 resultados");
    expect(model.statusMessage).toContain("18 ms");
    expect(cmds).toEqual([]);
    expect(totalPages(model)).toBe(2);
    expect(pageRows(model)).toHaveLength(PAGE_SIZE);

    [model] = updateSearch(model, { type: "SET_PAGE", page: 1 });
    expect(model.page).toBe(1);
    expect(pageRows(model)).toHaveLength(3);

    [model] = updateSearch(model, { type: "OPEN_ROW_DRAWER", rowIndex: 10 });
    expect(model.inspectedRowIndex).toBe(10);
    [model] = updateSearch(model, { type: "CLOSE_ROW_DRAWER" });
    expect(model.inspectedRowIndex).toBeNull();

    [model] = updateSearch(model, { type: "TOGGLE_COLUMN", columnIndex: 1 });
    expect(model.selectedColumns).toEqual([1]);
    expect(buildExportSelection(model).flatValues[0]).toBe("Rust engineer #0");

    [model, cmds] = updateSearch(model, { type: "DOWNLOAD_CSV_REQUESTED" });
    expect(cmds[0]?.type).toBe("DOWNLOAD_CSV");
    expect(model.selectedColumns).toEqual([]);
  });

  it("exports whole columns, handpicked rows with Shift range, and combined subsets", () => {
    let [model] = initSearch("candidates");
    [model] = updateSearch(model, {
      type: "SEARCH_SUCCEEDED",
      columns: ["email", "bio", "city"],
      rows: [
        ["a@x.com", "Rust, dev", "Cordoba"],
        ["b@x.com", "ML eng", "Mendoza"],
        ["c@x.com", "DB arch", "Salta"],
        ["d@x.com", "Frontend", "Rosario"],
      ],
    });

    // 1. Handpicked rows via Shift range (0..2) without picking columns -> exports all columns for rows 0, 1, 2
    [model] = updateSearch(model, { type: "TOGGLE_ROW", rowIndex: 0 });
    [model] = updateSearch(model, {
      type: "TOGGLE_ROW",
      rowIndex: 2,
      shiftKey: true,
    });
    expect(model.selectedRows).toEqual([0, 1, 2]);
    let exported = buildExportSelection(model);
    expect(exported.colIndices).toEqual([0, 1, 2]);
    expect(exported.rowIndices).toEqual([0, 1, 2]);
    expect(exported.csv).toContain('a@x.com,"Rust, dev",Cordoba');
    expect(exported.csv).not.toContain("d@x.com");

    // 2. Also pick 2 specific columns -> intersection of selected columns x selected rows
    [model] = updateSearch(model, { type: "TOGGLE_COLUMN", columnIndex: 0 });
    [model] = updateSearch(model, { type: "TOGGLE_COLUMN", columnIndex: 2 });
    exported = buildExportSelection(model);
    expect(exported.csv).toBe("email,city\na@x.com,Cordoba\nb@x.com,Mendoza\nc@x.com,Salta");
  });

  // ui[verify search.filters.append-chips]
  it("appends filter chips cleanly and focuses search input", () => {
    expect(appendFilterChip("", "city")).toBe("city:");
    expect(appendFilterChip("rust", "city")).toBe("rust, city:");
    expect(appendFilterChip("rust,", "city")).toBe("rust, city:");

    let [model, cmds] = initSearch("candidates");
    [model, cmds] = updateSearch(model, {
      type: "INSERT_FILTER_CHIP",
      field: "skills",
    });
    expect(model.query).toBe("skills:");
    expect(cmds).toEqual([{ type: "FOCUS_SEARCH_INPUT" }]);
  });

  // ui[verify search.cells.strip-and-truncate]
  it("strips HTML markup from highlighted cells", () => {
    expect(stripHtml(" <mark>Hello</mark>\nWorld ")).toBe("HelloWorld");
  });

  it("detects long cells, truncates safely, and toggles expansion state", () => {
    const shortCell = "short text";
    const longCell = `<mark>${"a".repeat(CELL_PREVIEW_MAX_CHARS + 25)}</mark>`;

    expect(isCellLong(shortCell)).toBe(false);
    expect(isCellLong(longCell)).toBe(true);
    expect(cellPreviewText(longCell)).toBe(`${"a".repeat(CELL_PREVIEW_MAX_CHARS)}…`);

    let [model] = initSearch("candidates");
    const key = cellKey(12, 1);
    [model] = updateSearch(model, { type: "TOGGLE_CELL", key });
    expect(model.expandedCells).toEqual([key]);

    [model] = updateSearch(model, { type: "TOGGLE_CELL", key });
    expect(model.expandedCells).toEqual([]);
  });

  // ui[verify search.favorites.inline-prompt]
  it("handles inline favorite prompt without imperative modals", () => {
    let [model, cmds] = initSearch("candidates");
    [model] = updateSearch(model, { type: "SET_QUERY", query: "rust" });
    [model] = updateSearch(model, {
      type: "SEARCH_SUCCEEDED",
      columns: ["email"],
      rows: [["a@b.com"]],
    });
    [model] = updateSearch(model, { type: "TOGGLE_COLUMN", columnIndex: 0 });

    [model, cmds] = updateSearch(model, { type: "SAVE_FAVORITE_REQUESTED" });
    expect(model.favoritePromptOpen).toBe(true);
    expect(cmds).toEqual([]);

    [model] = updateSearch(model, {
      type: "SET_FAVORITE_NAME",
      name: "rust_devs!",
    });
    [model, cmds] = updateSearch(model, { type: "SAVE_FAVORITE_CONFIRMED" });
    expect(model.isSavingFavorite).toBe(true);
    expect(model.favoritePromptOpen).toBe(true);
    expect(cmds).toEqual([
      {
        type: "SAVE_FAVORITE",
        doc: "candidates",
        nombre: "rust_devs",
        data: ["a@b.com"],
        busquedas: [
          {
            query: "rust",
            strategy: "Fts",
            peso_fts: 50,
            peso_semantic: 50,
            neighbors: 1000,
          },
        ],
      },
    ]);

    // Ignores duplicate confirm while in flight
    const [dupModel, dupCmds] = updateSearch(model, { type: "SAVE_FAVORITE_CONFIRMED" });
    expect(dupModel.isSavingFavorite).toBe(true);
    expect(dupCmds).toEqual([]);

    // Keeps prompt and draft open on failure so the user can pick another name
    [model] = updateSearch(model, {
      type: "SAVE_FAVORITE_FAILED",
      error: "Ya existe un favorito con ese nombre.",
    });
    expect(model.isSavingFavorite).toBe(false);
    expect(model.favoritePromptOpen).toBe(true);
    expect(model.favoriteNameDraft).toBe("rust_devs!");
    expect(model.error).toBe("Ya existe un favorito con ese nombre.");

    [model] = updateSearch(model, { type: "SAVE_FAVORITE_SUCCEEDED" });
    expect(model.isSavingFavorite).toBe(false);
    expect(model.favoritePromptOpen).toBe(false);
    expect(model.favoriteNameDraft).toBe("");
    expect(model.favoriteSaved).toBe(true);
  });

  // ui[verify search.columns.debug-hidden-default]
  it("hides debug columns by default and lets users toggle visibility", () => {
    let [model] = initSearch("candidates");
    [model] = updateSearch(model, {
      type: "SEARCH_SUCCEEDED",
      columns: [
        "score",
        "email",
        "bio",
        "input",
        "vec_rank",
        "fts_rank",
        "vec_distance",
        "fts_score",
      ],
      rows: [["0.032", "a@x.com", "Rust dev", "bio: Rust dev", "1", "1", "0.120", "2.400"]],
    });

    expect(model.hiddenColumnIndices).toEqual([3, 4, 5, 6, 7]);
    expect(visibleColumnIndices(model)).toEqual([0, 1, 2]);

    // Exporting a handpicked row excludes hidden columns by default
    [model] = updateSearch(model, { type: "TOGGLE_ROW", rowIndex: 0 });
    expect(buildExportSelection(model).csv).not.toContain("bio: Rust dev");

    // User can re-show input or hide another column
    [model] = updateSearch(model, {
      type: "TOGGLE_COLUMN_VISIBILITY",
      columnIndex: 3,
    });
    expect(model.hiddenColumnIndices).toEqual([4, 5, 6, 7]);
    expect(buildExportSelection(model).csv).toContain("bio: Rust dev");

    [model] = updateSearch(model, {
      type: "TOGGLE_COLUMN_VISIBILITY",
      columnIndex: 0,
    });
    expect(model.hiddenColumnIndices).toEqual([4, 5, 6, 7, 0]);
  });

  // ui[verify search.columns.reorder-and-export]
  it("reorders columns without mutating rows, preserves order across searches, and respects order in CSV export", () => {
    let [model] = initSearch("candidates");
    [model] = updateSearch(model, {
      type: "SEARCH_SUCCEEDED",
      columns: ["email", "bio", "city"],
      rows: [
        ["a@x.com", "Rust dev", "Cordoba"],
        ["b@x.com", "ML eng", "Mendoza"],
      ],
    });

    expect(model.columnOrder).toEqual([0, 1, 2]);

    // Drag 'city' (2) onto 'email' (0) -> [2, 0, 1]
    [model] = updateSearch(model, {
      type: "REORDER_COLUMN",
      fromColIndex: 2,
      toColIndex: 0,
    });
    expect(model.columnOrder).toEqual([2, 0, 1]);
    expect(visibleColumnIndices(model)).toEqual([2, 0, 1]);

    // Export follows visual column order
    [model] = updateSearch(model, { type: "TOGGLE_ROW", rowIndex: 0 });
    expect(buildExportSelection(model).csv).toBe("city,email,bio\nCordoba,a@x.com,Rust dev");

    // Re-searching same dataset preserves custom order
    [model] = updateSearch(model, { type: "SET_QUERY", query: "ml" });
    [model] = updateSearch(model, { type: "SEARCH_SUBMITTED", now: 10 });
    [model] = updateSearch(model, {
      type: "SEARCH_SUCCEEDED",
      columns: ["email", "bio", "city"],
      rows: [["b@x.com", "ML eng", "Mendoza"]],
      now: 20,
    });
    expect(model.columnOrder).toEqual([2, 0, 1]);

    // Reset restores original order
    [model] = updateSearch(model, { type: "RESET_COLUMN_ORDER" });
    expect(model.columnOrder).toEqual([0, 1, 2]);
  });

  // ui[verify search.params.result-limit]
  it("includes voluntary result limit in search query params when set", () => {
    let [model] = initSearch("candidates");
    [model] = updateSearch(model, { type: "SET_QUERY", query: "rust" });
    expect(buildSearchParams(model).limit).toBeUndefined();

    [model] = updateSearch(model, { type: "SET_LIMIT", limit: 25 });
    expect(model.limit).toBe(25);
    expect(buildSearchParams(model).limit).toBe(25);

    [model] = updateSearch(model, { type: "SET_LIMIT", limit: null });
    expect(model.limit).toBeNull();
    expect(buildSearchParams(model).limit).toBeUndefined();
  });

  it("supports changing page size and resets page to 0", () => {
    let [model] = initSearch("candidates");
    const batch = Array.from({ length: 30 }, (_, i) => [`row-${i}`]);
    [model] = updateSearch(model, {
      type: "SEARCH_SUCCEEDED",
      columns: ["name"],
      rows: batch,
    });
    expect(model.pageSize).toBe(PAGE_SIZE);
    expect(totalPages(model)).toBe(3);

    [model] = updateSearch(model, { type: "SET_PAGE", page: 2 });
    expect(model.page).toBe(2);

    [model] = updateSearch(model, { type: "SET_PAGE_SIZE", pageSize: 25 });
    expect(model.pageSize).toBe(25);
    expect(model.page).toBe(0);
    expect(totalPages(model)).toBe(2);
    expect(pageRows(model)).toHaveLength(25);
  });

  // ui[verify search.selection.persist-across-queries]
  it("persists and aggregates selected column data across searches for CSV export and favorites", () => {
    let [model, cmds] = initSearch("candidates", "", true);

    // Search #1: Fts for "rust", select email column
    [model] = updateSearch(model, { type: "SET_QUERY", query: "rust" });
    [model] = updateSearch(model, { type: "SEARCH_SUBMITTED", now: 10 });
    [model] = updateSearch(model, {
      type: "SEARCH_SUCCEEDED",
      columns: ["email", "bio"],
      rows: [
        ["a@x.com", "Rust dev"],
        ["b@x.com", "Systems"],
      ],
      now: 20,
    });
    [model] = updateSearch(model, { type: "TOGGLE_COLUMN", columnIndex: 0 });

    // Search #2: switch to hybrid and search "python" -> previous selection is preserved
    [model] = updateSearch(model, {
      type: "SET_STRATEGY",
      strategy: "ReciprocalRankFusion",
    });
    [model] = updateSearch(model, { type: "SET_QUERY", query: "python" });
    [model] = updateSearch(model, { type: "SEARCH_SUBMITTED", now: 30 });
    expect(model.accumulatedSelections).toHaveLength(1);
    expect(buildExportSelection(model).totalRowCount).toBe(2);

    [model] = updateSearch(model, {
      type: "SEARCH_SUCCEEDED",
      columns: ["email", "bio"],
      rows: [["c@x.com", "Python ML"]],
      now: 40,
    });
    [model] = updateSearch(model, { type: "TOGGLE_COLUMN", columnIndex: 0 });

    // Combined export includes both searches
    const exported = buildExportSelection(model);
    expect(exported.totalRowCount).toBe(3);
    expect(exported.searchCount).toBe(2);
    expect(exported.csv).toBe("a@x.com\nb@x.com\nc@x.com");
    expect(exported.flatValues).toEqual(["a@x.com", "b@x.com", "c@x.com"]);
    expect(exported.busquedas).toEqual([
      {
        query: "rust",
        strategy: "Fts",
        peso_fts: 50,
        peso_semantic: 50,
        neighbors: 1000,
      },
      {
        query: "python",
        strategy: "ReciprocalRankFusion",
        peso_fts: 50,
        peso_semantic: 50,
        neighbors: 1000,
      },
    ]);

    // Saving as favorite sends all aggregated data and both queries
    [model] = updateSearch(model, { type: "SAVE_FAVORITE_REQUESTED" });
    [model] = updateSearch(model, { type: "SET_FAVORITE_NAME", name: "devs" });
    [model, cmds] = updateSearch(model, { type: "SAVE_FAVORITE_CONFIRMED" });
    expect(cmds).toEqual([
      {
        type: "SAVE_FAVORITE",
        doc: "candidates",
        nombre: "devs",
        data: ["a@x.com", "b@x.com", "c@x.com"],
        busquedas: [
          {
            query: "rust",
            strategy: "Fts",
            peso_fts: 50,
            peso_semantic: 50,
            neighbors: 1000,
          },
          {
            query: "python",
            strategy: "ReciprocalRankFusion",
            peso_fts: 50,
            peso_semantic: 50,
            neighbors: 1000,
          },
        ],
      },
    ]);

    // Exporting CSV clears accumulated and current selections
    [model, cmds] = updateSearch(model, { type: "DOWNLOAD_CSV_REQUESTED" });
    expect(cmds[0]).toMatchObject({
      type: "DOWNLOAD_CSV",
      csv: "a@x.com\nb@x.com\nc@x.com",
    });
    expect(model.accumulatedSelections).toEqual([]);
    expect(buildExportSelection(model).totalRowCount).toBe(0);

    // Switching dataset clears accumulated selections
    [model] = updateSearch(model, { type: "TOGGLE_COLUMN", columnIndex: 0 });
    [model] = updateSearch(model, { type: "SEARCH_SUBMITTED", now: 50 });
    expect(model.accumulatedSelections).toHaveLength(1);
    [model] = updateSearch(model, {
      type: "DOCUMENT_CHANGED",
      doc: "other_dataset",
      hasVectors: false,
    });
    expect(model.accumulatedSelections).toEqual([]);
  });
});
