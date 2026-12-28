import { describe, expect, it } from "vite-plus/test";
import type { History } from "../api/types";
import {
  buildHistorySearchUrl,
  filterHistoryItems,
  initFloatingHistory,
  initHistory,
  updateFloatingHistory,
  updateHistory,
} from "./state";

const sampleHistory: History = {
  id: 7,
  query: "rust",
  filters: "city:Cordoba",
  strategy: "Fts",
  doc: "candidates",
  peso_fts: 50,
  peso_semantic: 50,
  neighbors: 100,
  fecha: "2026-12-20",
};

describe("history TEA update", () => {
  // ui[verify history.items.fetch-and-delete]
  it("fetches and deletes full history items", () => {
    let [model, cmds] = initHistory("candidates");
    expect(cmds).toEqual([{ type: "FETCH_HISTORY_FULL", doc: "candidates" }]);

    [model] = updateHistory(model, {
      type: "LOAD_SUCCEEDED",
      items: [sampleHistory],
    });
    expect(model.items).toHaveLength(1);

    [model, cmds] = updateHistory(model, {
      type: "DELETE_REQUESTED",
      id: 7,
      query: "rust",
    });
    expect(cmds).toEqual([
      {
        type: "DELETE_HISTORY_ITEM",
        doc: "candidates",
        id: 7,
        query: "rust",
      },
    ]);

    [model] = updateHistory(model, { type: "DELETE_SUCCEEDED", id: 7 });
    expect(model.items).toEqual([]);
  });

  // ui[verify history.floating.select-and-url]
  it("opens floating history, fetches summary, and emits trimmed query selection", () => {
    let [model, cmds] = initFloatingHistory("candidates");
    expect(model.visible).toBe(false);
    expect(cmds).toEqual([]);

    [model, cmds] = updateFloatingHistory(model, { type: "OPEN" });
    expect(model.visible).toBe(true);
    expect(cmds).toEqual([{ type: "FETCH_HISTORY_SUMMARY", doc: "candidates" }]);

    [model, cmds] = updateFloatingHistory(model, {
      type: "SELECT_QUERY",
      query: "  hybrid search  ",
    });
    expect(model.visible).toBe(false);
    expect(cmds).toEqual([{ type: "EMIT_QUERY_SELECTED", query: "hybrid search" }]);
  });

  // ui[verify history.floating.select-and-url]
  it("builds search URL from history item", () => {
    const url = buildHistorySearchUrl(sampleHistory);
    expect(url).toContain("query=rust%2C+city%3ACordoba");
    expect(url).toContain("strategy=Fts");
    expect(url).toContain("doc=candidates");
  });

  it("filters history items by query/filters, strategy, and date with AND semantics", () => {
    const items: History[] = [
      sampleHistory,
      {
        ...sampleHistory,
        id: 8,
        query: "python ml",
        filters: null,
        strategy: "ReciprocalRankFusion",
        fecha: "2026-12-25",
      },
      {
        ...sampleHistory,
        id: 9,
        query: "rust async",
        filters: "seniority:sr",
        strategy: "ReciprocalRankFusion",
        fecha: "2026-12-25",
      },
    ];

    expect(filterHistoryItems(items, { query: "", strategy: "", date: "" })).toHaveLength(3);

    expect(
      filterHistoryItems(items, { query: "cordoba", strategy: "", date: "" }).map((i) => i.id),
    ).toEqual([7]);

    expect(
      filterHistoryItems(items, { query: "", strategy: "ReciprocalRankFusion", date: "" }).map(
        (i) => i.id,
      ),
    ).toEqual([8, 9]);

    expect(
      filterHistoryItems(items, { query: "rust", strategy: "", date: "12-25" }).map((i) => i.id),
    ).toEqual([9]);

    expect(filterHistoryItems(items, { query: "python", strategy: "Fts", date: "" })).toEqual([]);
  });
});
