import { describe, expect, it } from "vite-plus/test";
import {
	appendFilterChip,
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
} from "./state";

describe("search TEA update", () => {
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

	it("falls back to Fts when active dataset has no vectors", () => {
		let [model] = initSearch(
			"candidates",
			"?strategy=ReciprocalRankFusion",
			true,
		);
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

	it("streams metadata/rows, tracks elapsed ms, paginates purely, and selects columns", () => {
		let [model, cmds] = initSearch("candidates");
		[model] = updateSearch(model, { type: "SET_QUERY", query: "rust" });
		[model, cmds] = updateSearch(model, { type: "SEARCH_SUBMITTED", now: 100 });
		expect(model.isStreaming).toBe(true);
		expect(model.hasSearched).toBe(true);
		expect(cmds[0]?.type).toBe("START_STREAM");

		[model] = updateSearch(model, {
			type: "STREAM_METADATA",
			columns: ["email", "bio"],
		});

		const batch = Array.from({ length: PAGE_SIZE + 3 }, (_, i) => [
			`user${i}@example.com`,
			`<b>Rust</b> engineer #${i}`,
		]);
		[model] = updateSearch(model, { type: "STREAM_ROWS", rows: batch });
		[model, cmds] = updateSearch(model, { type: "STREAM_COMPLETED", now: 118 });

		expect(model.isStreaming).toBe(false);
		expect(model.elapsedMs).toBe(18);
		expect(model.statusMessage).toContain("13 resultados");
		expect(model.statusMessage).toContain("18 ms");
		expect(cmds).toEqual([{ type: "STOP_STREAM" }]);
		expect(totalPages(model)).toBe(2);
		expect(pageRows(model)).toHaveLength(PAGE_SIZE);

		[model] = updateSearch(model, { type: "SET_PAGE", page: 1 });
		expect(model.page).toBe(1);
		expect(pageRows(model)).toHaveLength(3);

		[model] = updateSearch(model, { type: "OPEN_ROW_DRAWER", rowIndex: 10 });
		expect(model.inspectedRowIndex).toBe(10);
		[model] = updateSearch(model, { type: "CLOSE_ROW_DRAWER" });
		expect(model.inspectedRowIndex).toBeNull();

		[model] = updateSearch(model, { type: "SELECT_COLUMN", columnIndex: 1 });
		expect(model.selectedHeader).toBe("bio");
		expect(model.selectedColumnData[0]).toBe("Rust engineer #0");

		[model, cmds] = updateSearch(model, { type: "DOWNLOAD_CSV_REQUESTED" });
		expect(cmds[0]?.type).toBe("DOWNLOAD_CSV");
		expect(model.selectedColumnData).toEqual([]);
	});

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

	it("strips HTML markup from highlighted cells", () => {
		expect(stripHtml(" <mark>Hello</mark>\nWorld ")).toBe("HelloWorld");
	});

	it("detects long cells, truncates safely, and toggles expansion state", () => {
		const shortCell = "short text";
		const longCell = `<mark>${"a".repeat(CELL_PREVIEW_MAX_CHARS + 25)}</mark>`;

		expect(isCellLong(shortCell)).toBe(false);
		expect(isCellLong(longCell)).toBe(true);
		expect(cellPreviewText(longCell)).toBe(
			`${"a".repeat(CELL_PREVIEW_MAX_CHARS)}…`,
		);

		let [model] = initSearch("candidates");
		const key = cellKey(12, 1);
		[model] = updateSearch(model, { type: "TOGGLE_CELL", key });
		expect(model.expandedCells).toEqual([key]);

		[model] = updateSearch(model, { type: "TOGGLE_CELL", key });
		expect(model.expandedCells).toEqual([]);
	});

	it("handles inline favorite prompt without imperative modals", () => {
		let [model, cmds] = initSearch("candidates");
		[model] = updateSearch(model, { type: "SET_QUERY", query: "rust" });
		[model] = updateSearch(model, {
			type: "STREAM_METADATA",
			columns: ["email"],
		});
		[model] = updateSearch(model, {
			type: "STREAM_ROWS",
			rows: [["a@b.com"]],
		});
		[model] = updateSearch(model, { type: "SELECT_COLUMN", columnIndex: 0 });

		[model, cmds] = updateSearch(model, { type: "SAVE_FAVORITE_REQUESTED" });
		expect(model.favoritePromptOpen).toBe(true);
		expect(cmds).toEqual([]);

		[model] = updateSearch(model, {
			type: "SET_FAVORITE_NAME",
			name: "rust_devs!",
		});
		[model, cmds] = updateSearch(model, { type: "SAVE_FAVORITE_CONFIRMED" });
		expect(model.favoritePromptOpen).toBe(false);
		expect(cmds).toEqual([
			{
				type: "SAVE_FAVORITE",
				doc: "candidates",
				nombre: "rust_devs",
				data: ["a@b.com"],
				query: "rust",
				strategy: "Fts",
			},
		]);

		[model] = updateSearch(model, { type: "SAVE_FAVORITE_SUCCEEDED" });
		expect(model.favoriteSaved).toBe(true);
	});
});
