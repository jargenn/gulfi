import { derived, get } from "svelte/store";
import { selectedDocument } from "../../stores";
import { api, formatFetchError } from "../api/client";
import { formatThrownError } from "../errors/format";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import {
  activeDocument,
  type CatalogCmd,
  type CatalogMsg,
  initCatalog,
  updateCatalog,
} from "./state";

function executeCatalogCmd(cmd: CatalogCmd, dispatch: Dispatch<CatalogMsg>): Cleanup | void {
  switch (cmd.type) {
    case "FETCH_DOCUMENTS": {
      const controller = new AbortController();
      void (async () => {
        try {
          const { data, error, response } = await api.GET("/api/documents", {
            signal: controller.signal,
          });
          if (!response.ok || !data) {
            dispatch({
              type: "LOAD_FAILED",
              error: await formatFetchError(error, response, "fetch_documents"),
            });
            return;
          }
          dispatch({ type: "LOAD_SUCCEEDED", documents: data });
        } catch (err) {
          if (controller.signal.aborted) return;
          dispatch({
            type: "LOAD_FAILED",
            error: formatThrownError(err, "fetch_documents"),
          });
        }
      })();
      return () => controller.abort();
    }

    case "DELETE_DOCUMENT": {
      const controller = new AbortController();
      void (async () => {
        try {
          const { error, response } = await api.DELETE("/api/documents/{doc}", {
            params: { path: { doc: cmd.name } },
            signal: controller.signal,
          });
          if (!response.ok) {
            dispatch({
              type: "DELETE_FAILED",
              error: await formatFetchError(error, response, "delete_document"),
            });
            return;
          }
          dispatch({ type: "DELETE_SUCCEEDED", name: cmd.name });
        } catch (err) {
          if (controller.signal.aborted) return;
          dispatch({
            type: "DELETE_FAILED",
            error: formatThrownError(err, "delete_document"),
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
