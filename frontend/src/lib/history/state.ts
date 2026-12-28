import type { History, HistorySummaryItem } from "../api/types";
import { noCmd, type UpdateResult, withCmd } from "../tea/runtime";

export type { History, HistorySummaryItem };

export interface HistoryModel {
  doc: string | null;
  items: History[];
  isLoading: boolean;
  error: string | null;
}

export type HistoryMsg =
  | { type: "DOCUMENT_CHANGED"; doc: string | null }
  | { type: "LOAD_SUCCEEDED"; items: History[] }
  | { type: "LOAD_FAILED"; error: string }
  | { type: "DELETE_REQUESTED"; id: number; query: string }
  | { type: "DELETE_SUCCEEDED"; id: number }
  | { type: "DELETE_FAILED"; error: string };

export type HistoryCmd =
  | { type: "FETCH_HISTORY_FULL"; doc: string }
  | { type: "DELETE_HISTORY_ITEM"; doc: string; id: number; query: string };

export function initHistory(doc: string | null): UpdateResult<HistoryModel, HistoryCmd> {
  if (!doc) {
    return noCmd({ doc: null, items: [], isLoading: false, error: null });
  }
  return withCmd(
    { doc, items: [], isLoading: true, error: null },
    { type: "FETCH_HISTORY_FULL", doc },
  );
}

// ui[impl history.items.fetch-and-delete]
export function updateHistory(
  model: HistoryModel,
  msg: HistoryMsg,
): UpdateResult<HistoryModel, HistoryCmd> {
  switch (msg.type) {
    case "DOCUMENT_CHANGED":
      if (!msg.doc) {
        return noCmd({ doc: null, items: [], isLoading: false, error: null });
      }
      return withCmd(
        { doc: msg.doc, items: [], isLoading: true, error: null },
        { type: "FETCH_HISTORY_FULL", doc: msg.doc },
      );

    case "LOAD_SUCCEEDED":
      return noCmd({
        ...model,
        items: msg.items,
        isLoading: false,
        error: null,
      });

    case "LOAD_FAILED":
      return noCmd({ ...model, isLoading: false, error: msg.error });

    case "DELETE_REQUESTED":
      if (!model.doc) return noCmd(model);
      return withCmd(
        { ...model, error: null },
        {
          type: "DELETE_HISTORY_ITEM",
          doc: model.doc,
          id: msg.id,
          query: msg.query,
        },
      );

    case "DELETE_SUCCEEDED":
      return noCmd({
        ...model,
        items: model.items.filter((item) => item.id !== msg.id),
        error: null,
      });

    case "DELETE_FAILED":
      return noCmd({ ...model, error: msg.error });
  }
}

// ui[impl history.floating.select-and-url]
export function buildHistorySearchUrl(item: History): string {
  const params = new URLSearchParams();
  const query = item.filters ? `${item.query}, ${item.filters}` : item.query;
  params.append("query", query);
  params.append("strategy", item.strategy);
  params.append("doc", item.doc);
  params.append("peso_fts", item.peso_fts.toString());
  params.append("peso_semantic", item.peso_semantic.toString());
  params.append("neighbors", item.neighbors.toString());
  return `/?${params.toString()}`;
}

export interface HistoryColumnFilters {
  query: string;
  strategy: "" | History["strategy"];
  date: string;
}

export function filterHistoryItems(items: History[], filters: HistoryColumnFilters): History[] {
  const queryNeedle = filters.query.trim().toLowerCase();
  const strategyNeedle = filters.strategy;
  const dateNeedle = filters.date.trim().toLowerCase();

  if (!queryNeedle && !strategyNeedle && !dateNeedle) return items;

  return items.filter((item) => {
    if (queryNeedle) {
      const matchesQuery =
        item.query.toLowerCase().includes(queryNeedle) ||
        (item.filters ?? "").toLowerCase().includes(queryNeedle);
      if (!matchesQuery) return false;
    }
    if (strategyNeedle && item.strategy !== strategyNeedle) {
      return false;
    }
    if (dateNeedle && !item.fecha.toLowerCase().includes(dateNeedle)) {
      return false;
    }
    return true;
  });
}

export interface FloatingHistoryModel {
  doc: string | null;
  visible: boolean;
  items: HistorySummaryItem[];
  error: string | null;
}

export type FloatingHistoryMsg =
  | { type: "DOCUMENT_CHANGED"; doc: string | null }
  | { type: "OPEN" }
  | { type: "CLOSE" }
  | { type: "LOAD_SUCCEEDED"; items: HistorySummaryItem[] }
  | { type: "LOAD_FAILED"; error: string }
  | { type: "SELECT_QUERY"; query: string }
  | { type: "DELETE_REQUESTED"; id: number; query: string }
  | { type: "DELETE_SUCCEEDED"; id: number }
  | { type: "DELETE_FAILED"; error: string };

export type FloatingHistoryCmd =
  | { type: "FETCH_HISTORY_SUMMARY"; doc: string }
  | { type: "DELETE_HISTORY_ITEM"; doc: string; id: number; query: string }
  | { type: "EMIT_QUERY_SELECTED"; query: string };

export function initFloatingHistory(
  doc: string | null,
): UpdateResult<FloatingHistoryModel, FloatingHistoryCmd> {
  return noCmd({ doc, visible: false, items: [], error: null });
}

export function updateFloatingHistory(
  model: FloatingHistoryModel,
  msg: FloatingHistoryMsg,
): UpdateResult<FloatingHistoryModel, FloatingHistoryCmd> {
  switch (msg.type) {
    case "DOCUMENT_CHANGED":
      return noCmd({ ...model, doc: msg.doc, items: [] });

    case "OPEN":
      if (!model.doc) {
        return noCmd({ ...model, visible: true, items: [], error: null });
      }
      return withCmd(
        { ...model, visible: true, error: null },
        { type: "FETCH_HISTORY_SUMMARY", doc: model.doc },
      );

    case "CLOSE":
      return noCmd({ ...model, visible: false });

    case "LOAD_SUCCEEDED":
      return noCmd({ ...model, items: msg.items, error: null });

    case "LOAD_FAILED":
      return noCmd({ ...model, error: msg.error });

    case "SELECT_QUERY":
      return withCmd(
        { ...model, visible: false },
        { type: "EMIT_QUERY_SELECTED", query: msg.query.trim() },
      );

    case "DELETE_REQUESTED":
      if (!model.doc) return noCmd(model);
      return withCmd(
        { ...model, error: null },
        {
          type: "DELETE_HISTORY_ITEM",
          doc: model.doc,
          id: msg.id,
          query: msg.query,
        },
      );

    case "DELETE_SUCCEEDED":
      return noCmd({
        ...model,
        items: model.items.filter((item) => item.id !== msg.id),
        error: null,
      });

    case "DELETE_FAILED":
      return noCmd({ ...model, error: msg.error });
  }
}
