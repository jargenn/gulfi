import { get } from "svelte/store";
import { selectedDocument } from "../../stores";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import type { History } from "../types";
import {
	type FloatingHistoryCmd,
	type FloatingHistoryMsg,
	type HistoryCmd,
	type HistoryMsg,
	type HistorySummaryItem,
	initFloatingHistory,
	initHistory,
	updateFloatingHistory,
	updateHistory,
} from "./state";

const apiUrl = import.meta.env.VITE_API_URL ?? "";

function executeHistoryCmd(
	cmd: HistoryCmd,
	dispatch: Dispatch<HistoryMsg>,
): Cleanup | void {
	switch (cmd.type) {
		case "FETCH_HISTORY_FULL": {
			const controller = new AbortController();
			void (async () => {
				try {
					const response = await fetch(
						`${apiUrl}/api/${encodeURIComponent(cmd.doc)}/history-full`,
						{ signal: controller.signal },
					);
					if (!response.ok) {
						dispatch({
							type: "LOAD_FAILED",
							error: `Failed to fetch history (${response.status})`,
						});
						return;
					}
					const items: History[] = await response.json();
					dispatch({ type: "LOAD_SUCCEEDED", items });
				} catch (err) {
					if (controller.signal.aborted) return;
					dispatch({
						type: "LOAD_FAILED",
						error:
							err instanceof Error ? err.message : "Failed to fetch history",
					});
				}
			})();
			return () => controller.abort();
		}

		case "DELETE_HISTORY_ITEM": {
			const controller = new AbortController();
			void (async () => {
				try {
					const response = await fetch(
						`${apiUrl}/api/${encodeURIComponent(cmd.doc)}/history?query=${encodeURIComponent(cmd.query)}`,
						{ method: "DELETE", signal: controller.signal },
					);
					if (!response.ok) {
						dispatch({
							type: "DELETE_FAILED",
							error: "Failed to delete history item",
						});
						return;
					}
					dispatch({ type: "DELETE_SUCCEEDED", id: cmd.id });
				} catch (err) {
					if (controller.signal.aborted) return;
					dispatch({
						type: "DELETE_FAILED",
						error:
							err instanceof Error
								? err.message
								: "Failed to delete history item",
					});
				}
			})();
			return () => controller.abort();
		}
	}
}

export function createHistoryRuntime() {
	const initialDoc = get(selectedDocument);
	const runtime = createRuntime({
		init: () => initHistory(initialDoc),
		update: updateHistory,
		execute: executeHistoryCmd,
	});

	let lastDoc = initialDoc;
	const unsubscribe = selectedDocument.subscribe((doc) => {
		if (doc !== lastDoc) {
			lastDoc = doc;
			runtime.dispatch({ type: "DOCUMENT_CHANGED", doc });
		}
	});

	return {
		model: runtime.model,
		dispatch: runtime.dispatch,
		destroy: () => {
			unsubscribe();
			runtime.destroy();
		},
	};
}

export function createFloatingHistoryRuntime(
	getOnSelectQuery?: () => ((query: string) => void) | undefined,
) {
	const initialDoc = get(selectedDocument);

	function executeFloatingCmd(
		cmd: FloatingHistoryCmd,
		dispatch: Dispatch<FloatingHistoryMsg>,
	): Cleanup | void {
		switch (cmd.type) {
			case "FETCH_HISTORY_SUMMARY": {
				const controller = new AbortController();
				void (async () => {
					try {
						const response = await fetch(
							`${apiUrl}/api/${encodeURIComponent(cmd.doc)}/history`,
							{ signal: controller.signal },
						);
						if (!response.ok) {
							dispatch({
								type: "LOAD_FAILED",
								error: `Failed to fetch history (${response.status})`,
							});
							return;
						}
						const items: HistorySummaryItem[] = await response.json();
						dispatch({ type: "LOAD_SUCCEEDED", items });
					} catch (err) {
						if (controller.signal.aborted) return;
						dispatch({
							type: "LOAD_FAILED",
							error:
								err instanceof Error ? err.message : "Failed to fetch history",
						});
					}
				})();
				return () => controller.abort();
			}

			case "DELETE_HISTORY_ITEM": {
				const controller = new AbortController();
				void (async () => {
					try {
						const response = await fetch(
							`${apiUrl}/api/${encodeURIComponent(cmd.doc)}/history?query=${encodeURIComponent(cmd.query)}`,
							{ method: "DELETE", signal: controller.signal },
						);
						if (!response.ok) {
							dispatch({
								type: "DELETE_FAILED",
								error: "Failed to delete history item",
							});
							return;
						}
						dispatch({ type: "DELETE_SUCCEEDED", id: cmd.id });
					} catch (err) {
						if (controller.signal.aborted) return;
						dispatch({
							type: "DELETE_FAILED",
							error:
								err instanceof Error
									? err.message
									: "Failed to delete history item",
						});
					}
				})();
				return () => controller.abort();
			}

			case "EMIT_QUERY_SELECTED": {
				const cb = getOnSelectQuery?.();
				if (cb) {
					cb(cmd.query);
				} else {
					document.dispatchEvent(
						new CustomEvent("select-query", {
							detail: { query_trimmed: cmd.query },
							bubbles: true,
						}),
					);
				}
				return;
			}
		}
	}

	const runtime = createRuntime({
		init: () => initFloatingHistory(initialDoc),
		update: updateFloatingHistory,
		execute: executeFloatingCmd,
	});

	let lastDoc = initialDoc;
	const unsubscribe = selectedDocument.subscribe((doc) => {
		if (doc !== lastDoc) {
			lastDoc = doc;
			runtime.dispatch({ type: "DOCUMENT_CHANGED", doc });
		}
	});

	function onKeydown(event: KeyboardEvent) {
		if (event.ctrlKey && event.key === "h") {
			event.preventDefault();
			runtime.dispatch({ type: "OPEN" });
		}
		if (event.key === "Escape") {
			runtime.dispatch({ type: "CLOSE" });
		}
	}

	window.addEventListener("keydown", onKeydown);

	return {
		model: runtime.model,
		dispatch: runtime.dispatch,
		destroy: () => {
			window.removeEventListener("keydown", onKeydown);
			unsubscribe();
			runtime.destroy();
		},
	};
}
