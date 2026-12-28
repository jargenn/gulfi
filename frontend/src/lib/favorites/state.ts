import type { FavoriteItem, FavoriteSearchDetail } from "../api/types";
import { noCmd, type UpdateResult, withCmd } from "../tea/runtime";

export type { FavoriteItem, FavoriteSearchDetail };

export interface FavoritesModel {
  doc: string | null;
  items: FavoriteItem[];
  isLoading: boolean;
  error: string | null;
}

export type FavoritesMsg =
  | { type: "DOCUMENT_CHANGED"; doc: string | null }
  | { type: "LOAD_SUCCEEDED"; items: FavoriteItem[] }
  | { type: "LOAD_FAILED"; error: string }
  | { type: "DELETE_REQUESTED"; nombre: string }
  | { type: "DELETE_SUCCEEDED"; nombre: string }
  | { type: "DELETE_FAILED"; error: string }
  | { type: "DOWNLOAD_CSV_REQUESTED"; data: string; nombre: string };

export type FavoritesCmd =
  | { type: "FETCH_FAVORITES"; doc: string }
  | { type: "DELETE_FAVORITE"; doc: string; nombre: string }
  | { type: "DOWNLOAD_CSV"; csv: string; filename: string };

// ui[impl favorites.crud.load-delete-export]
export function formatFavoriteCsv(data: string): string {
  const cleaned = data.trim().replace(/^(\[)+|(\])+$/g, "");
  return cleaned
    .split(",")
    .map((item) => item.trim())
    .filter((item) => item.length > 0)
    .join("\n");
}

export interface FavoriteColumnFilters {
  name: string;
  searches: string;
  date: string;
}

export function filterFavoriteItems(
  items: FavoriteItem[],
  filters: FavoriteColumnFilters,
  strategyLabels: Record<string, string> = {},
): FavoriteItem[] {
  const nameNeedle = filters.name.trim().toLowerCase();
  const searchesNeedle = filters.searches.trim().toLowerCase();
  const dateNeedle = filters.date.trim().toLowerCase();

  if (!nameNeedle && !searchesNeedle && !dateNeedle) return items;

  return items.filter((fav) => {
    if (nameNeedle && !fav.nombre.toLowerCase().includes(nameNeedle)) {
      return false;
    }
    if (searchesNeedle) {
      const matchesBusquedas = fav.busquedas.some(
        ([query, strategy]) =>
          query.toLowerCase().includes(searchesNeedle) ||
          strategy.toLowerCase().includes(searchesNeedle) ||
          (strategyLabels[strategy] ?? "").toLowerCase().includes(searchesNeedle),
      );
      const matchesDetalles = (fav.detalles ?? []).some(
        (detail) =>
          detail.query.toLowerCase().includes(searchesNeedle) ||
          (detail.filters ?? "").toLowerCase().includes(searchesNeedle) ||
          detail.strategy.toLowerCase().includes(searchesNeedle) ||
          (strategyLabels[detail.strategy] ?? "").toLowerCase().includes(searchesNeedle),
      );
      const matchesData = fav.data.toLowerCase().includes(searchesNeedle);
      if (!matchesBusquedas && !matchesDetalles && !matchesData) {
        return false;
      }
    }
    if (dateNeedle && !fav.fecha.toLowerCase().includes(dateNeedle)) {
      return false;
    }
    return true;
  });
}

export function init(doc: string | null): UpdateResult<FavoritesModel, FavoritesCmd> {
  if (!doc) {
    return noCmd({ doc: null, items: [], isLoading: false, error: null });
  }
  return withCmd(
    { doc, items: [], isLoading: true, error: null },
    { type: "FETCH_FAVORITES", doc },
  );
}

export function update(
  model: FavoritesModel,
  msg: FavoritesMsg,
): UpdateResult<FavoritesModel, FavoritesCmd> {
  switch (msg.type) {
    case "DOCUMENT_CHANGED": {
      if (!msg.doc) {
        return noCmd({ doc: null, items: [], isLoading: false, error: null });
      }
      return withCmd(
        { doc: msg.doc, items: [], isLoading: true, error: null },
        { type: "FETCH_FAVORITES", doc: msg.doc },
      );
    }

    case "LOAD_SUCCEEDED":
      return noCmd({
        ...model,
        items: msg.items,
        isLoading: false,
        error: null,
      });

    case "LOAD_FAILED":
      return noCmd({
        ...model,
        isLoading: false,
        error: msg.error,
      });

    case "DELETE_REQUESTED": {
      if (!model.doc) return noCmd(model);
      return withCmd(
        { ...model, error: null },
        { type: "DELETE_FAVORITE", doc: model.doc, nombre: msg.nombre },
      );
    }

    case "DELETE_SUCCEEDED":
      return noCmd({
        ...model,
        items: model.items.filter((fav) => fav.nombre !== msg.nombre),
        error: null,
      });

    case "DELETE_FAILED":
      return noCmd({
        ...model,
        error: msg.error,
      });

    case "DOWNLOAD_CSV_REQUESTED":
      return withCmd(model, {
        type: "DOWNLOAD_CSV",
        csv: formatFavoriteCsv(msg.data),
        filename: `${msg.nombre}.csv`,
      });
  }
}
