import { get } from "svelte/store";
import { activeDocumentStore } from "../catalog/effects";
import { formatThrownError, readResponseError } from "../errors/format";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import {
  initSearch,
  type SearchCmd,
  type SearchModel,
  type SearchMsg,
  updateSearch,
} from "./state";

const apiUrl = import.meta.env.VITE_API_URL ?? "";

type SearchRuntime = ReturnType<typeof createRuntime<SearchModel, SearchMsg, SearchCmd>>;

let sharedRuntime: SearchRuntime | null = null;
let activeController: AbortController | null = null;

function cancelActiveSearch() {
  if (activeController) {
    activeController.abort();
    activeController = null;
  }
}

function executeSearchCmd(cmd: SearchCmd, dispatch: Dispatch<SearchMsg>): Cleanup | void {
  switch (cmd.type) {
    case "FETCH_SEARCH": {
      cancelActiveSearch();
      const controller = new AbortController();
      activeController = controller;
      void (async () => {
        try {
          const response = await fetch(`${apiUrl}/api/search?${cmd.params.toString()}`, {
            signal: controller.signal,
          });
          if (!response.ok) {
            dispatch({
              type: "SEARCH_FAILED",
              error: await readResponseError(response, "search"),
            });
            return;
          }
          const data: { columns?: string[]; rows?: string[][] } = await response.json();
          dispatch({
            type: "SEARCH_SUCCEEDED",
            columns: data.columns ?? [],
            rows: data.rows ?? [],
          });
        } catch (err) {
          if (controller.signal.aborted) return;
          dispatch({
            type: "SEARCH_FAILED",
            error: formatThrownError(err, "search"),
          });
        } finally {
          if (activeController === controller) {
            activeController = null;
          }
        }
      })();
      return () => {
        if (activeController === controller) {
          cancelActiveSearch();
        }
      };
    }

    case "CANCEL_SEARCH":
      cancelActiveSearch();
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
          const response = await fetch(`${apiUrl}/api/${encodeURIComponent(cmd.doc)}/favorites`, {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({
              nombre: cmd.nombre,
              data: cmd.data,
              busquedas: cmd.busquedas,
            }),
            signal: controller.signal,
          });
          if (!response.ok) {
            dispatch({
              type: "SAVE_FAVORITE_FAILED",
              error: await readResponseError(response, "save_favorite"),
            });
            return;
          }
          dispatch({ type: "SAVE_FAVORITE_SUCCEEDED" });
        } catch (err) {
          if (controller.signal.aborted) return;
          dispatch({
            type: "SAVE_FAVORITE_FAILED",
            error: formatThrownError(err, "save_favorite"),
          });
        }
      })();
      return () => controller.abort();
    }
  }
}

function getSharedSearchRuntime(): SearchRuntime {
  if (sharedRuntime) return sharedRuntime;

  const initialDoc = get(activeDocumentStore);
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
  activeDocumentStore.subscribe((doc) => {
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

  sharedRuntime = runtime;
  return runtime;
}

export function createSearchRuntime() {
  const runtime = getSharedSearchRuntime();

  if (window.location.search) {
    runtime.dispatch({
      type: "HYDRATE_URL_PARAMS",
      urlSearch: window.location.search,
    });
  }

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
    },
  };
}
