import { derived, get } from "svelte/store";
import { selectedDocument } from "../../stores";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import type { DocumentSummary } from "../types";
import {
	activeDocument,
	type CatalogCmd,
	type CatalogMsg,
	initCatalog,
	updateCatalog,
} from "./state";

const apiUrl = import.meta.env.VITE_API_URL ?? "";

function executeCatalogCmd(
	cmd: CatalogCmd,
	dispatch: Dispatch<CatalogMsg>,
): Cleanup | void {
	switch (cmd.type) {
		case "FETCH_DOCUMENTS": {
			const controller = new AbortController();
			void (async () => {
				try {
					const response = await fetch(`${apiUrl}/api/documents`, {
						signal: controller.signal,
					});
					if (!response.ok) {
						dispatch({
							type: "LOAD_FAILED",
							error: `No se pudieron cargar los datasets (${response.status})`,
						});
						return;
					}
					const documents: DocumentSummary[] = await response.json();
					dispatch({ type: "LOAD_SUCCEEDED", documents });
				} catch (err) {
					if (controller.signal.aborted) return;
					dispatch({
						type: "LOAD_FAILED",
						error:
							err instanceof Error
								? err.message
								: "No se pudieron cargar los datasets",
					});
				}
			})();
			return () => controller.abort();
		}

		case "DELETE_DOCUMENT": {
			const controller = new AbortController();
			void (async () => {
				try {
					const response = await fetch(
						`${apiUrl}/api/documents/${encodeURIComponent(cmd.name)}`,
						{ method: "DELETE", signal: controller.signal },
					);
					if (!response.ok) {
						dispatch({
							type: "DELETE_FAILED",
							error: `No se pudo eliminar el dataset '${cmd.name}'`,
						});
						return;
					}
					dispatch({ type: "DELETE_SUCCEEDED", name: cmd.name });
				} catch (err) {
					if (controller.signal.aborted) return;
					dispatch({
						type: "DELETE_FAILED",
						error:
							err instanceof Error
								? err.message
								: "No se pudo eliminar el dataset",
					});
				}
			})();
			return () => controller.abort();
		}

		case "SYNC_SELECTED_DOCUMENT":
			selectedDocument.set(cmd.name);
			return;
	}
}

const catalogRuntime = createRuntime({
	init: () => initCatalog(get(selectedDocument)),
	update: updateCatalog,
	execute: executeCatalogCmd,
});

export const catalogModel = catalogRuntime.model;
export const activeDocumentStore = derived(catalogModel, activeDocument);

export function refreshCatalog() {
	catalogRuntime.dispatch({ type: "REFRESH_REQUESTED" });
}

export function selectDocument(name: string | null) {
	catalogRuntime.dispatch({ type: "SELECT_DOCUMENT", name });
}

export function deleteDocument(name: string) {
	catalogRuntime.dispatch({ type: "DELETE_REQUESTED", name });
}
