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

export interface IngestPreview {
	suggested_name: string;
	files: number;
	profile: SchemaProfile;
}

export type IngestStrategy = "none" | "fts" | "vector" | "all";

export interface SyncStatistics {
	total_inserted: number;
	average: number;
	time_elapsed: number;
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
	  }
	| {
			step: "configure";
			files: File[];
			fileNames: string[];
			preview: IngestPreview;
			datasetName: string;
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
			preview: IngestPreview;
			datasetName: string;
			embedCols: string[];
			uniqueCols: string[];
			strategy: IngestStrategy;
			force: boolean;
			progress: number;
	  }
	| {
			step: "done";
			report: IngestReport;
			datasetName: string;
	  };

export type IngestMsg =
	| { type: "DRAG_ENTER" }
	| { type: "DRAG_LEAVE" }
	| { type: "FILES_SELECTED"; files: File[] }
	| { type: "PREVIEW_SUCCEEDED"; preview: IngestPreview }
	| { type: "PREVIEW_FAILED"; error: string }
	| { type: "SET_NAME"; name: string }
	| { type: "SET_STRATEGY"; strategy: IngestStrategy }
	| { type: "TOGGLE_FORCE" }
	| { type: "TOGGLE_EMBED_COL"; col: string }
	| { type: "TOGGLE_UNIQUE_COL"; col: string }
	| { type: "SUBMIT_REQUESTED" }
	| { type: "SUBMIT_PROGRESS_TICK" }
	| { type: "SUBMIT_SUCCEEDED"; report: IngestReport }
	| { type: "SUBMIT_FAILED"; error: string }
	| { type: "RESET" };

export type IngestCmd =
	| { type: "PREVIEW_FILES"; files: File[] }
	| {
			type: "SUBMIT_INGEST";
			payload: {
				files: File[];
				datasetName: string;
				embedCols: string[];
				uniqueCols: string[];
				strategy: IngestStrategy;
				force: boolean;
			};
	  }
	| { type: "SELECT_DOCUMENT"; name: string };

export const SUPPORTED_EXTENSIONS = [
	".csv",
	".tsv",
	".json",
	".jsonl",
	".ndjson",
] as const;

export function init(): UpdateResult<IngestModel, IngestCmd> {
	return noCmd({
		step: "drop",
		isDragging: false,
		error: null,
	});
}

function toggleInList(list: string[], item: string): string[] {
	return list.includes(item)
		? list.filter((entry) => entry !== item)
		: [...list, item];
}

export function canSubmit(model: IngestModel): boolean {
	return (
		model.step === "configure" &&
		model.embedCols.length > 0 &&
		model.datasetName.trim().length > 0
	);
}

export function update(
	model: IngestModel,
	msg: IngestMsg,
): UpdateResult<IngestModel, IngestCmd> {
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
			if (msg.files.length === 0) {
				return noCmd({
					step: "drop",
					isDragging: false,
					error:
						"Select at least one supported file (.csv, .tsv, .json, .jsonl, .ndjson).",
				});
			}
			return withCmd(
				{
					step: "previewing",
					files: msg.files,
					fileNames: msg.files.map((f) => f.name),
				},
				{ type: "PREVIEW_FILES", files: msg.files },
			);
		}

		case "PREVIEW_SUCCEEDED": {
			if (model.step !== "previewing") return noCmd(model);
			const cols = msg.preview.profile.columns;
			const suggestedEmbed = cols
				.filter((c) => c.suggested_embed)
				.map((c) => c.name);
			const embedCols =
				suggestedEmbed.length > 0
					? suggestedEmbed
					: cols.slice(0, 1).map((c) => c.name);
			const uniqueCols = cols
				.filter((c) => c.suggested_unique)
				.map((c) => c.name);

			return noCmd({
				step: "configure",
				files: model.files,
				fileNames: model.fileNames,
				preview: msg.preview,
				datasetName: msg.preview.suggested_name,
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

		case "SET_NAME":
			if (model.step !== "configure") return noCmd(model);
			return noCmd({ ...model, datasetName: msg.name, error: null });

		case "SET_STRATEGY":
			if (model.step !== "configure") return noCmd(model);
			return noCmd({ ...model, strategy: msg.strategy, error: null });

		case "TOGGLE_FORCE":
			if (model.step !== "configure") return noCmd(model);
			return noCmd({ ...model, force: !model.force, error: null });

		case "TOGGLE_EMBED_COL":
			if (model.step !== "configure") return noCmd(model);
			return noCmd({
				...model,
				embedCols: toggleInList(model.embedCols, msg.col),
				error: null,
			});

		case "TOGGLE_UNIQUE_COL":
			if (model.step !== "configure") return noCmd(model);
			return noCmd({
				...model,
				uniqueCols: toggleInList(model.uniqueCols, msg.col),
				error: null,
			});

		case "SUBMIT_REQUESTED": {
			if (model.step !== "configure" || !canSubmit(model)) return noCmd(model);
			const datasetName = model.datasetName.trim();
			return withCmd(
				{
					step: "submitting",
					files: model.files,
					fileNames: model.fileNames,
					preview: model.preview,
					datasetName,
					embedCols: model.embedCols,
					uniqueCols: model.uniqueCols,
					strategy: model.strategy,
					force: model.force,
					progress: 10,
				},
				{
					type: "SUBMIT_INGEST",
					payload: {
						files: model.files,
						datasetName,
						embedCols: model.embedCols,
						uniqueCols: model.uniqueCols,
						strategy: model.strategy,
						force: model.force,
					},
				},
			);
		}

		case "SUBMIT_PROGRESS_TICK": {
			if (model.step !== "submitting") return noCmd(model);
			const next = Math.min(92, model.progress + (92 - model.progress) * 0.14);
			return noCmd({ ...model, progress: Math.round(next * 10) / 10 });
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
				preview: model.preview,
				datasetName: model.datasetName,
				embedCols: model.embedCols,
				uniqueCols: model.uniqueCols,
				strategy: model.strategy,
				force: model.force,
				error: msg.error,
			});
	}
}

export function buildPreviewFormData(files: File[]): FormData {
	const form = new FormData();
	for (const file of files) {
		form.append("file", file, file.name);
	}
	return form;
}

export function buildIngestFormData(payload: {
	files: File[];
	datasetName: string;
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
	form.append("embed_cols", payload.embedCols.join(","));
	if (payload.uniqueCols.length > 0) {
		form.append("unique_cols", payload.uniqueCols.join(","));
	}
	form.append("strategy", payload.strategy);
	if (payload.force) {
		form.append("force", "true");
	}
	return form;
}
