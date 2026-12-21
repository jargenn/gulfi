import { refreshCatalog, selectDocument } from "../catalog/effects";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import {
	buildIngestFormData,
	buildPreviewFormData,
	type IngestCmd,
	type IngestPreview,
	type IngestReport,
	init,
	type IngestMsg,
	update,
} from "./state";

const apiUrl = import.meta.env.VITE_API_URL ?? "";

async function readErrorMessage(response: Response): Promise<string> {
	try {
		const text = await response.text();
		if (!text) return `Request failed (${response.status})`;
		try {
			const parsed = JSON.parse(text);
			return parsed.error ?? parsed.message ?? text;
		} catch {
			return text;
		}
	} catch {
		return `Request failed (${response.status})`;
	}
}

function executeIngestCmd(
	cmd: IngestCmd,
	dispatch: Dispatch<IngestMsg>,
): Cleanup | void {
	switch (cmd.type) {
		case "PREVIEW_FILES": {
			const controller = new AbortController();
			void (async () => {
				try {
					const response = await fetch(`${apiUrl}/api/ingest/preview`, {
						method: "POST",
						body: buildPreviewFormData(cmd.files),
						signal: controller.signal,
					});

					if (!response.ok) {
						const error = await readErrorMessage(response);
						dispatch({ type: "PREVIEW_FAILED", error });
						return;
					}

					const preview: IngestPreview = await response.json();
					dispatch({ type: "PREVIEW_SUCCEEDED", preview });
				} catch (err) {
					if (controller.signal.aborted) return;
					const error =
						err instanceof Error ? err.message : "Failed to preview files";
					dispatch({ type: "PREVIEW_FAILED", error });
				}
			})();
			return () => controller.abort();
		}

		case "SUBMIT_INGEST": {
			const controller = new AbortController();
			const timer = window.setInterval(() => {
				dispatch({ type: "SUBMIT_PROGRESS_TICK" });
			}, 220);

			void (async () => {
				try {
					const response = await fetch(`${apiUrl}/api/ingest`, {
						method: "POST",
						body: buildIngestFormData(cmd.payload),
						signal: controller.signal,
					});

					if (!response.ok) {
						const error = await readErrorMessage(response);
						dispatch({ type: "SUBMIT_FAILED", error });
						return;
					}

					const report: IngestReport = await response.json();
					dispatch({ type: "SUBMIT_SUCCEEDED", report });
				} catch (err) {
					if (controller.signal.aborted) return;
					const error =
						err instanceof Error ? err.message : "Failed to ingest dataset";
					dispatch({ type: "SUBMIT_FAILED", error });
				} finally {
					window.clearInterval(timer);
				}
			})();

			return () => {
				controller.abort();
				window.clearInterval(timer);
			};
		}

		case "SELECT_DOCUMENT":
			selectDocument(cmd.name);
			refreshCatalog();
			return;
	}
}

export function createIngestRuntime() {
	return createRuntime({
		init,
		update,
		execute: executeIngestCmd,
	});
}
