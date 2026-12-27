import { get } from "svelte/store";
import { selectedDocument } from "../../stores";
import { api, formatFetchError } from "../api/client";
import { formatThrownError } from "../errors/format";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import { type FavoriteItem, type FavoritesCmd, type FavoritesMsg, init, update } from "./state";

function executeFavoritesCmd(cmd: FavoritesCmd, dispatch: Dispatch<FavoritesMsg>): Cleanup | void {
  switch (cmd.type) {
    case "FETCH_FAVORITES": {
      const controller = new AbortController();
      void (async () => {
        try {
          const { data, error, response } = await api.GET("/api/{doc}/favorites", {
            params: { path: { doc: cmd.doc } },
            signal: controller.signal,
          });
          if (!response.ok || !data) {
            dispatch({
              type: "LOAD_FAILED",
              error: await formatFetchError(error, response, "fetch_favorites"),
            });
            return;
          }
          dispatch({
            type: "LOAD_SUCCEEDED",
            items: data.favoritos as FavoriteItem[],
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
          const { error, response } = await api.DELETE("/api/{doc}/favorites", {
            params: {
              path: { doc: cmd.doc },
              query: { nombre: cmd.nombre },
            },
            signal: controller.signal,
          });
          if (!response.ok) {
            dispatch({
              type: "DELETE_FAILED",
              error: await formatFetchError(error, response, "delete_favorite"),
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
