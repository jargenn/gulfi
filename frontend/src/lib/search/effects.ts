import { get } from "svelte/store";
import { activeDocumentStore } from "../catalog/effects";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import {
	initSearch,
	type SearchCmd,
	type SearchMsg,
	updateSearch,
} from "./state";

const apiUrl = import.meta.env.VITE_API_URL ?? "";

export function createSearchRuntime() {
	const initialDoc = get(activeDocumentStore);
	let activeEventSource: EventSource | null = null;

	function closeStream() {
		if (activeEventSource) {
			activeEventSource.close();
			activeEventSource = null;
		}
	}

	function executeSearchCmd(
		cmd: SearchCmd,
		dispatch: Dispatch<SearchMsg>,
	): Cleanup | void {
		switch (cmd.type) {
			case "START_STREAM": {
				closeStream();
				const sseUrl = `${apiUrl}/api/search?${cmd.params.toString()}`;
				const source = new EventSource(sseUrl);
				activeEventSource = source;

				source.onmessage = (event) => {
					try {
						const message = JSON.parse(event.data);
						if (message.type === "metadata") {
							dispatch({
								type: "STREAM_METADATA",
								columns: message.columns ?? [],
							});
						} else if (message.type === "rows" && message.data) {
							dispatch({ type: "STREAM_ROWS", rows: message.data });
						} else if (message.type === "complete") {
							dispatch({ type: "STREAM_COMPLETED" });
						} else if (message.type === "error") {
							dispatch({
								type: "STREAM_ERROR",
								error: {
									err: message.msg ?? "Error en la búsqueda",
									date: new Date().toISOString(),
								},
							});
						}
					} catch {
						// Ignore malformed SSE chunks
					}
				};

				source.onerror = () => {
					if (source.readyState === EventSource.CLOSED) {
						dispatch({ type: "STREAM_COMPLETED" });
					} else {
						dispatch({
							type: "STREAM_ERROR",
							error: {
								err: "Error en la conexión SSE",
								date: new Date().toISOString(),
							},
						});
					}
				};

				return () => {
					if (activeEventSource === source) {
						closeStream();
					}
				};
			}

			case "STOP_STREAM":
				closeStream();
				return;

			case "FOCUS_SEARCH_INPUT":
				document.getElementById("search-input")?.focus();
				return;

			case "DOWNLOAD_CSV": {
				const blob = new Blob([cmd.csv], { type: "text/csv" });
				const url = URL.createObjectURL(blob);
				const a = document.createElement("a");
				a.href = url;
				a.download = cmd.filename;
				a.click();
				URL.revokeObjectURL(url);
				return;
			}

			case "SAVE_FAVORITE": {
				const controller = new AbortController();
				void (async () => {
					try {
						const response = await fetch(
							`${apiUrl}/api/${encodeURIComponent(cmd.doc)}/favorites`,
							{
								method: "POST",
								headers: { "Content-Type": "application/json" },
								body: JSON.stringify({
									nombre: cmd.nombre,
									data: cmd.data,
									busquedas: [{ query: cmd.query, strategy: cmd.strategy }],
								}),
								signal: controller.signal,
							},
						);
						if (!response.ok) {
							dispatch({
								type: "SAVE_FAVORITE_FAILED",
								error: "Error al guardar favorito",
							});
							return;
						}
						dispatch({ type: "SAVE_FAVORITE_SUCCEEDED" });
					} catch (err) {
						if (controller.signal.aborted) return;
						dispatch({
							type: "SAVE_FAVORITE_FAILED",
							error:
								err instanceof Error
									? err.message
									: "Error al guardar favorito",
						});
					}
				})();
				return () => controller.abort();
			}
		}
	}

	const runtime = createRuntime({
		init: () =>
			initSearch(
				initialDoc?.name ?? null,
				window.location.search,
				(initialDoc?.vec_count ?? 0) > 0,
			),
		update: updateSearch,
		execute: executeSearchCmd,
	});

	let lastDocKey = `${initialDoc?.name ?? ""}:${(initialDoc?.vec_count ?? 0) > 0}`;
	const unsubscribe = activeDocumentStore.subscribe((doc) => {
		const hasVectors = (doc?.vec_count ?? 0) > 0;
		const key = `${doc?.name ?? ""}:${hasVectors}`;
		if (key !== lastDocKey) {
			lastDocKey = key;
			runtime.dispatch({
				type: "DOCUMENT_CHANGED",
				doc: doc?.name ?? null,
				hasVectors,
			});
		}
	});

	function handleKeydown(event: KeyboardEvent) {
		const key = event.key.toLowerCase();
		if (event.ctrlKey && !event.shiftKey && key === "b") {
			event.preventDefault();
			document.getElementById("search-input")?.focus();
		} else if (event.ctrlKey && event.shiftKey && key === "s") {
			event.preventDefault();
			runtime.dispatch({ type: "DOWNLOAD_CSV_REQUESTED" });
		} else if (event.ctrlKey && event.shiftKey && key === "f") {
			event.preventDefault();
			runtime.dispatch({ type: "SAVE_FAVORITE_REQUESTED" });
		}
	}

	document.addEventListener("keydown", handleKeydown, { capture: true });

	return {
		model: runtime.model,
		dispatch: runtime.dispatch,
		destroy: () => {
			document.removeEventListener("keydown", handleKeydown, { capture: true });
			unsubscribe();
			closeStream();
			runtime.destroy();
		},
	};
}
