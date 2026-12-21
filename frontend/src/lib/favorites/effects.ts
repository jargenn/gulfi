import { get } from "svelte/store";
import { selectedDocument } from "../../stores";
import { formatThrownError, readResponseError } from "../errors/format";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import { type FavoriteItem, type FavoritesCmd, type FavoritesMsg, init, update } from "./state";

const apiUrl = import.meta.env.VITE_API_URL ?? "";

function executeFavoritesCmd(cmd: FavoritesCmd, dispatch: Dispatch<FavoritesMsg>): Cleanup | void {
  switch (cmd.type) {
    case "FETCH_FAVORITES": {
      const controller = new AbortController();
      void (async () => {
        try {
          const response = await fetch(`${apiUrl}/api/${encodeURIComponent(cmd.doc)}/favorites`, {
            signal: controller.signal,
          });
          if (!response.ok) {
            dispatch({
              type: "LOAD_FAILED",
              error: await readResponseError(response, "fetch_favorites"),
            });
            return;
          }
          const payload: { favoritos?: FavoriteItem[]; favorites?: FavoriteItem[] } =
            await response.json();
          dispatch({
            type: "LOAD_SUCCEEDED",
            items: payload.favoritos ?? payload.favorites ?? [],
          });
        } catch (err) {
          if (controller.signal.aborted) return;
          dispatch({
            type: "LOAD_FAILED",
            error: formatThrownError(err, "fetch_favorites"),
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
              error: await readResponseError(response, "delete_favorite"),
            });
            return;
          }
          dispatch({ type: "DELETE_SUCCEEDED", nombre: cmd.nombre });
        } catch (err) {
          if (controller.signal.aborted) return;
          dispatch({
            type: "DELETE_FAILED",
            error: formatThrownError(err, "delete_favorite"),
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
