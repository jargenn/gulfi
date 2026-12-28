import { describe, expect, it } from "vite-plus/test";
import { type FavoriteItem, filterFavoriteItems, formatFavoriteCsv, init, update } from "./state";

const sampleFav: FavoriteItem = {
  id: 1,
  nombre: "rust_devs",
  data: "[alice@example.com, bob@example.com]",
  fecha: "2026-12-20",
  busquedas: [["rust", "Fts"]],
  detalles: [],
};

describe("favorites TEA update", () => {
  it("fetches favorites on init when a document is selected", () => {
    const [model, cmds] = init("candidates");
    expect(model.isLoading).toBe(true);
    expect(cmds).toEqual([{ type: "FETCH_FAVORITES", doc: "candidates" }]);
  });

  // ui[verify favorites.crud.load-delete-export]
  it("loads, deletes, and formats CSV export declaratively", () => {
    let [model, cmds] = init("candidates");
    [model, cmds] = update(model, {
      type: "LOAD_SUCCEEDED",
      items: [sampleFav],
    });
    expect(model.isLoading).toBe(false);
    expect(model.items).toHaveLength(1);
    expect(cmds).toEqual([]);

    [model, cmds] = update(model, {
      type: "DOWNLOAD_CSV_REQUESTED",
      data: sampleFav.data,
      nombre: sampleFav.nombre,
    });
    expect(cmds).toEqual([
      {
        type: "DOWNLOAD_CSV",
        csv: "alice@example.com\nbob@example.com",
        filename: "rust_devs.csv",
      },
    ]);

    [model, cmds] = update(model, {
      type: "DELETE_REQUESTED",
      nombre: "rust_devs",
    });
    expect(cmds).toEqual([{ type: "DELETE_FAVORITE", doc: "candidates", nombre: "rust_devs" }]);

    [model] = update(model, { type: "DELETE_SUCCEEDED", nombre: "rust_devs" });
    expect(model.items).toEqual([]);
  });

  // ui[verify favorites.crud.load-delete-export]
  it("formats bracketed favorite payloads into newline CSV", () => {
    expect(formatFavoriteCsv(" [a, b, c] ")).toBe("a\nb\nc");
  });

  it("filters favorite items by name, searches, and date with AND semantics", () => {
    const items: FavoriteItem[] = [
      sampleFav,
      {
        id: 2,
        nombre: "python_team",
        data: "[carol@example.com]",
        fecha: "2026-12-24",
        busquedas: [["python", "Semantic"]],
        detalles: [
          {
            query: "python",
            filters: "city:Mendoza",
            strategy: "Semantic",
            peso_fts: 0,
            peso_semantic: 100,
            neighbors: 50,
          },
        ],
      },
    ];
    const labels = {
      Fts: "Full Text Search",
      Semantic: "Búsqueda semántica",
    };

    expect(filterFavoriteItems(items, { name: "", searches: "", date: "" }, labels)).toHaveLength(
      2,
    );

    expect(
      filterFavoriteItems(items, { name: "rust", searches: "", date: "" }, labels).map((i) => i.id),
    ).toEqual([1]);

    expect(
      filterFavoriteItems(items, { name: "", searches: "mendoza", date: "" }, labels).map(
        (i) => i.id,
      ),
    ).toEqual([2]);

    expect(
      filterFavoriteItems(items, { name: "", searches: "semántica", date: "12-24" }, labels).map(
        (i) => i.id,
      ),
    ).toEqual([2]);

    expect(
      filterFavoriteItems(items, { name: "rust", searches: "", date: "12-24" }, labels),
    ).toEqual([]);
  });
});
