import { describe, expect, it } from "vite-plus/test";
import {
	canSubmit,
	type IngestPreview,
	type IngestReport,
	init,
	update,
} from "./state";

const sampleFile = () => new File(["id,title\n1,Hello"], "articles.csv");

const samplePreview: IngestPreview = {
	suggested_name: "articles",
	files: 1,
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
	document: { name: "articles" },
	files_processed: 1,
	rows_inserted: 2,
	fts_synced: 2,
	vec_stats: null,
	elapsed_ms: 14,
};

describe("ingest TEA update", () => {
	it("emits PREVIEW_FILES on selection and pre-checks suggested columns", () => {
		let [model, cmds] = init();
		expect(model.step).toBe("drop");
		expect(cmds).toEqual([]);

		const file = sampleFile();
		[model, cmds] = update(model, { type: "FILES_SELECTED", files: [file] });
		expect(model.step).toBe("previewing");
		expect(cmds).toEqual([{ type: "PREVIEW_FILES", files: [file] }]);

		[model, cmds] = update(model, {
			type: "PREVIEW_SUCCEEDED",
			preview: samplePreview,
		});
		expect(model.step).toBe("configure");
		expect(cmds).toEqual([]);
		if (model.step !== "configure") return;

		expect(model.datasetName).toBe("articles");
		expect(model.embedCols).toEqual(["body"]);
		expect(model.uniqueCols).toEqual(["id"]);
		expect(canSubmit(model)).toBe(true);
	});

	it("disables submit when all embed columns are unchecked", () => {
		let [model] = init();
		[model] = update(model, { type: "FILES_SELECTED", files: [sampleFile()] });
		[model] = update(model, {
			type: "PREVIEW_SUCCEEDED",
			preview: samplePreview,
		});
		[model] = update(model, { type: "TOGGLE_EMBED_COL", col: "body" });

		expect(model.step).toBe("configure");
		if (model.step !== "configure") return;
		expect(model.embedCols).toEqual([]);
		expect(canSubmit(model)).toBe(false);

		const [unchanged, cmds] = update(model, { type: "SUBMIT_REQUESTED" });
		expect(unchanged.step).toBe("configure");
		expect(cmds).toEqual([]);
	});

	it("emits SUBMIT_INGEST, advances progress asymptotically, and emits SELECT_DOCUMENT on done", () => {
		let [model, cmds] = init();
		const file = sampleFile();
		[model] = update(model, { type: "FILES_SELECTED", files: [file] });
		[model] = update(model, {
			type: "PREVIEW_SUCCEEDED",
			preview: samplePreview,
		});
		[model, cmds] = update(model, { type: "SUBMIT_REQUESTED" });

		expect(model.step).toBe("submitting");
		expect(cmds).toHaveLength(1);
		expect(cmds[0].type).toBe("SUBMIT_INGEST");
		if (model.step !== "submitting") return;
		const startProgress = model.progress;

		for (let i = 0; i < 20; i++) {
			[model] = update(model, { type: "SUBMIT_PROGRESS_TICK" });
		}
		expect(model.step).toBe("submitting");
		if (model.step !== "submitting") return;
		expect(model.progress).toBeGreaterThan(startProgress);
		expect(model.progress).toBeLessThanOrEqual(92);

		[model, cmds] = update(model, {
			type: "SUBMIT_SUCCEEDED",
			report: sampleReport,
		});
		expect(model.step).toBe("done");
		expect(cmds).toEqual([{ type: "SELECT_DOCUMENT", name: "articles" }]);
	});

	it("preserves user selections when submission fails", () => {
		let [model] = init();
		[model] = update(model, { type: "FILES_SELECTED", files: [sampleFile()] });
		[model] = update(model, {
			type: "PREVIEW_SUCCEEDED",
			preview: samplePreview,
		});
		[model] = update(model, { type: "SET_NAME", name: "custom_articles" });
		[model] = update(model, { type: "SET_STRATEGY", strategy: "all" });
		[model] = update(model, { type: "TOGGLE_FORCE" });
		[model] = update(model, { type: "SUBMIT_REQUESTED" });
		[model] = update(model, {
			type: "SUBMIT_FAILED",
			error: "Embedding server unreachable",
		});

		expect(model.step).toBe("configure");
		if (model.step !== "configure") return;
		expect(model.datasetName).toBe("custom_articles");
		expect(model.strategy).toBe("all");
		expect(model.force).toBe(true);
		expect(model.error).toBe("Embedding server unreachable");
	});
});
