import { get } from "svelte/store";
import { selectedDocument } from "../../stores";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import {
	type FavoriteItem,
	type FavoritesCmd,
	type FavoritesMsg,
	init,
	update,
} from "./state";

const apiUrl = import.meta.env.VITE_API_URL ?? "";

function executeFavoritesCmd(
	cmd: FavoritesCmd,
	dispatch: Dispatch<FavoritesMsg>,
): Cleanup | void {
	switch (cmd.type) {
		case "FETCH_FAVORITES": {
			const controller = new AbortController();
			void (async () => {
				try {
					const response = await fetch(
						`${apiUrl}/api/${encodeURIComponent(cmd.doc)}/favorites`,
						{ signal: controller.signal },
					);
					if (!response.ok) {
						dispatch({
							type: "LOAD_FAILED",
							error: `Failed to fetch favorites (${response.status})`,
						});
						return;
					}
					const payload: { favorites: FavoriteItem[] } = await response.json();
					dispatch({
						type: "LOAD_SUCCEEDED",
						items: payload.favorites ?? [],
					});
				} catch (err) {
					if (controller.signal.aborted) return;
					dispatch({
						type: "LOAD_FAILED",
						error:
							err instanceof Error ? err.message : "Failed to fetch favorites",
					});
				}
			})();
			return () => controller.abort();
		}

		case "DELETE_FAVORITE": {
			const controller = new AbortController();
			void (async () => {
				try {
					const response = await fetch(
						`${apiUrl}/api/${encodeURIComponent(cmd.doc)}/favorites?nombre=${encodeURIComponent(cmd.nombre)}`,
						{ method: "DELETE", signal: controller.signal },
					);
					if (!response.ok) {
						dispatch({
							type: "DELETE_FAILED",
							error: `Failed to delete favorite '${cmd.nombre}'`,
						});
						return;
					}
					dispatch({ type: "DELETE_SUCCEEDED", nombre: cmd.nombre });
				} catch (err) {
					if (controller.signal.aborted) return;
					dispatch({
						type: "DELETE_FAILED",
						error:
							err instanceof Error ? err.message : "Failed to delete favorite",
					});
				}
			})();
			return () => controller.abort();
		}

		case "DOWNLOAD_CSV": {
			const blob = new Blob([cmd.csv], { type: "text/csv" });
			const url = URL.createObjectURL(blob);
			const link = document.createElement("a");
			link.href = url;
			link.download = cmd.filename;
			link.click();
			URL.revokeObjectURL(url);
			return;
		}
	}
}

export function createFavoritesRuntime() {
	const initialDoc = get(selectedDocument);
	const runtime = createRuntime({
		init: () => init(initialDoc),
		update,
		execute: executeFavoritesCmd,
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
