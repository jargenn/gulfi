import { noCmd, type UpdateResult, withCmd } from "../tea/runtime";
import type { SearchStrategy, ServerError } from "../types";

export const PAGE_SIZE = 10;
export const CELL_PREVIEW_MAX_CHARS = 160;

export interface SearchModel {
	doc: string | null;
	hasVectors: boolean;
	query: string;
	strategy: SearchStrategy;
	k: number;
	pesoFts: number;
	pesoSemantic: number;
	isStreaming: boolean;
	hasSearched: boolean;
	startedAt: number | null;
	elapsedMs: number | null;
	error: ServerError | null;
	statusMessage: string;
	columns: string[];
	rows: string[][];
	page: number;
	expandedCells: string[];
	inspectedRowIndex: number | null;
	selectedHeader: string | null;
	selectedColumnData: string[];
	favoritePromptOpen: boolean;
	favoriteNameDraft: string;
	favoriteSaved: boolean;
}

export type SearchMsg =
	| { type: "DOCUMENT_CHANGED"; doc: string | null; hasVectors?: boolean }
	| { type: "SET_QUERY"; query: string }
	| { type: "SELECT_HISTORY_QUERY"; query: string }
	| { type: "INSERT_FILTER_CHIP"; field: string }
	| { type: "SET_STRATEGY"; strategy: SearchStrategy }
	| { type: "SET_K"; k: number }
	| { type: "SET_BALANCE"; pesoFts: number }
	| { type: "SEARCH_SUBMITTED"; now?: number }
	| { type: "SEARCH_CANCELLED" }
	| { type: "STREAM_METADATA"; columns: string[] }
	| { type: "STREAM_ROWS"; rows: string[][] }
	| { type: "STREAM_COMPLETED"; now?: number }
	| { type: "STREAM_ERROR"; error: ServerError }
	| { type: "SET_PAGE"; page: number }
	| { type: "TOGGLE_CELL"; key: string }
	| { type: "OPEN_ROW_DRAWER"; rowIndex: number }
	| { type: "CLOSE_ROW_DRAWER" }
	| { type: "SELECT_COLUMN"; columnIndex: number }
	| { type: "RESET_DOWNLOAD" }
	| { type: "DOWNLOAD_CSV_REQUESTED" }
	| { type: "SAVE_FAVORITE_REQUESTED" }
	| { type: "SET_FAVORITE_NAME"; name: string }
	| { type: "CANCEL_FAVORITE_PROMPT" }
	| { type: "SAVE_FAVORITE_CONFIRMED" }
	| { type: "SAVE_FAVORITE_SUCCEEDED" }
	| { type: "SAVE_FAVORITE_FAILED"; error: string };

export type SearchCmd =
	| { type: "START_STREAM"; params: URLSearchParams }
	| { type: "STOP_STREAM" }
	| { type: "FOCUS_SEARCH_INPUT" }
	| { type: "DOWNLOAD_CSV"; csv: string; filename: string }
	| {
			type: "SAVE_FAVORITE";
			doc: string;
			nombre: string;
			data: string[];
			query: string;
			strategy: SearchStrategy;
	  };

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
	return Math.max(1, Math.ceil(model.rows.length / PAGE_SIZE));
}

export function pageRows(model: SearchModel): string[][] {
	const start = model.page * PAGE_SIZE;
	return model.rows.slice(start, start + PAGE_SIZE);
}

export function downloadWeightLabel(data: string[]): string {
	if (data.length === 0) return "0 KB";
	const bytes = new TextEncoder().encode(JSON.stringify(data)).length;
	return `${(bytes / 1024).toFixed(2)} KB`;
}

export function buildSearchParams(model: SearchModel): URLSearchParams {
	const params = new URLSearchParams();
	params.append("query", model.query);
	params.append("strategy", model.strategy);
	if (model.doc) {
		params.append("document", model.doc);
	}
	params.append("k", model.k.toString());
	params.append("peso_fts", model.pesoFts.toString());
	params.append("peso_semantic", model.pesoSemantic.toString());
	params.append("batch_size", "10");
	return params;
}

export function appendFilterChip(currentQuery: string, field: string): string {
	const trimmed = currentQuery.trim();
	const token = `${field}:`;
	if (!trimmed) return token;
	if (trimmed.endsWith(",")) return `${trimmed} ${token}`;
	return `${trimmed}, ${token}`;
}

export function initSearch(
	doc: string | null,
	urlSearch = "",
	hasVectors = true,
): UpdateResult<SearchModel, SearchCmd> {
	const params = new URLSearchParams(urlSearch);
	const rawStrategy = params.get("strategy");
	const strategy: SearchStrategy =
		rawStrategy === "ReciprocalRankFusion" && hasVectors
			? "ReciprocalRankFusion"
			: "Fts";
	const pesoFts = Number(params.get("peso_fts")) || 50;
	const pesoSemantic = Number(params.get("peso_semantic")) || 100 - pesoFts;

	return noCmd({
		doc,
		hasVectors,
		query: params.get("query") || "",
		strategy,
		k: Number(params.get("neighbors")) || Number(params.get("k")) || 1000,
		pesoFts,
		pesoSemantic,
		isStreaming: false,
		hasSearched: false,
		startedAt: null,
		elapsedMs: null,
		error: null,
		statusMessage: "",
		columns: [],
		rows: [],
		page: 0,
		expandedCells: [],
		inspectedRowIndex: null,
		selectedHeader: null,
		selectedColumnData: [],
		favoritePromptOpen: false,
		favoriteNameDraft: "",
		favoriteSaved: false,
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
				!hasVectors && model.strategy === "ReciprocalRankFusion"
					? "Fts"
					: model.strategy;
			return noCmd({
				...model,
				doc: msg.doc,
				hasVectors,
				strategy,
			});
		}

		case "SET_QUERY":
			return noCmd({ ...model, query: msg.query });

		case "SELECT_HISTORY_QUERY":
			return withCmd(
				{ ...model, query: msg.query },
				{ type: "FOCUS_SEARCH_INPUT" },
			);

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
			const next: SearchModel = {
				...model,
				isStreaming: true,
				hasSearched: true,
				startedAt: msg.now ?? Date.now(),
				elapsedMs: null,
				error: null,
				statusMessage: "Recibiendo resultados...",
				columns: [],
				rows: [],
				page: 0,
				expandedCells: [],
				inspectedRowIndex: null,
				selectedHeader: null,
				selectedColumnData: [],
				favoritePromptOpen: false,
				favoriteNameDraft: "",
				favoriteSaved: false,
			};
			return withCmd(next, {
				type: "START_STREAM",
				params: buildSearchParams(next),
			});
		}

		case "SEARCH_CANCELLED":
			return withCmd(
				{
					...model,
					isStreaming: false,
					statusMessage:
						model.rows.length > 0
							? `Se encontraron ${model.rows.length} resultados`
							: "",
				},
				{ type: "STOP_STREAM" },
			);

		case "STREAM_METADATA":
			return noCmd({
				...model,
				columns: msg.columns,
				statusMessage: "Recibiendo resultados...",
			});

		case "STREAM_ROWS": {
			const rows = [...model.rows, ...msg.rows];
			return noCmd({
				...model,
				rows,
				statusMessage: `Recibiendo resultados (${rows.length})`,
			});
		}

		case "STREAM_COMPLETED": {
			const elapsedMs =
				model.startedAt !== null
					? Math.max(0, (msg.now ?? Date.now()) - model.startedAt)
					: null;
			const timing = elapsedMs !== null ? ` · ${elapsedMs} ms` : "";
			const countLabel =
				model.rows.length === 1
					? "1 resultado"
					: `${model.rows.length} resultados`;
			return withCmd(
				{
					...model,
					isStreaming: false,
					elapsedMs,
					statusMessage: `Se encontraron ${countLabel}${timing}`,
				},
				{ type: "STOP_STREAM" },
			);
		}

		case "STREAM_ERROR":
			return withCmd(
				{
					...model,
					isStreaming: false,
					error: msg.error,
				},
				{ type: "STOP_STREAM" },
			);

		case "SET_PAGE": {
			const maxPage = totalPages(model) - 1;
			const page = Math.max(0, Math.min(maxPage, msg.page));
			return noCmd({ ...model, page });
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

		case "SELECT_COLUMN": {
			const header = model.columns[msg.columnIndex];
			if (!header) return noCmd(model);
			const data = model.rows.map((row) =>
				stripHtml(row[msg.columnIndex] ?? ""),
			);
			return noCmd({
				...model,
				selectedHeader: header,
				selectedColumnData: data,
			});
		}

		case "RESET_DOWNLOAD":
			return noCmd({
				...model,
				selectedHeader: null,
				selectedColumnData: [],
				favoritePromptOpen: false,
				favoriteNameDraft: "",
				favoriteSaved: false,
			});

		case "DOWNLOAD_CSV_REQUESTED": {
			if (model.selectedColumnData.length === 0) return noCmd(model);
			const dateStamp = new Date()
				.toLocaleDateString("es-AR")
				.replace(/\//g, "");
			const filename = `busqueda_${model.query.replace(/\s+/g, "_")}_${dateStamp}.csv`;
			return withCmd(
				{
					...model,
					selectedHeader: null,
					selectedColumnData: [],
				},
				{
					type: "DOWNLOAD_CSV",
					csv: model.selectedColumnData.join("\n"),
					filename,
				},
			);
		}

		case "SAVE_FAVORITE_REQUESTED":
			if (model.selectedColumnData.length === 0 || !model.doc) {
				return noCmd(model);
			}
			return noCmd({
				...model,
				favoritePromptOpen: true,
				favoriteNameDraft: "",
				favoriteSaved: false,
			});

		case "SET_FAVORITE_NAME":
			return noCmd({ ...model, favoriteNameDraft: msg.name });

		case "CANCEL_FAVORITE_PROMPT":
			return noCmd({
				...model,
				favoritePromptOpen: false,
				favoriteNameDraft: "",
			});

		case "SAVE_FAVORITE_CONFIRMED": {
			if (!model.doc || model.selectedColumnData.length === 0) {
				return noCmd(model);
			}
			const sanitized = model.favoriteNameDraft
				.replace(/[^a-zA-Z0-9_\-\s]/g, "")
				.trim();
			if (!sanitized) return noCmd(model);
			return withCmd(
				{ ...model, favoritePromptOpen: false, favoriteNameDraft: "" },
				{
					type: "SAVE_FAVORITE",
					doc: model.doc,
					nombre: sanitized,
					data: model.selectedColumnData,
					query: model.query,
					strategy: model.strategy,
				},
			);
		}

		case "SAVE_FAVORITE_SUCCEEDED":
			return noCmd({ ...model, favoriteSaved: true });

		case "SAVE_FAVORITE_FAILED":
			return noCmd({
				...model,
				error: { err: msg.error, date: new Date().toISOString() },
			});
	}
}
