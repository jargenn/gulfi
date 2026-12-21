# Search & Results

This chapter specifies search state hydration, strategy fallback, pagination,
column management, CSV export, filter chips, cell rendering, and inline
favorites in the web UI.

## Initialization & Query Parameters

ui[search.url.hydrate-params]
The search state machine MUST hydrate its initial query, filters, and strategy
from URL search parameters when present.

ui[search.strategy.fts-fallback]
When the active dataset does not have vector embeddings available, the search
state machine MUST fall back to the `Fts` search strategy.

ui[search.params.result-limit]
When a voluntary result limit is configured by the user, search requests MUST
include that limit in the query parameters.

## Results, Columns & Export

ui[search.results.paginate-and-select]
The search state machine MUST fetch results, track elapsed query duration in
milliseconds, paginate results purely, and support column and row selection
(including Shift-range handpicking).

ui[search.columns.debug-hidden-default]
Debug columns MUST be hidden by default in the results table and users MUST be
able to toggle their visibility.

ui[search.columns.reorder-and-export]
Column reordering MUST preserve row immutability, persist column order across
subsequent searches, and apply the active column order when exporting CSV
(whole columns, handpicked rows, or combined subsets).

ui[search.selection.persist-across-queries]
Selected column and row data MUST be preserved and aggregated across subsequent
searches on the same dataset so users can export combined CSV results or save
multi-search favorites, and MUST clear when switching datasets, exporting, or
resetting selection.

## Filters, Cells & Inline Favorites

ui[search.filters.append-chips]
Appending a filter chip MUST update the active filter state cleanly and emit a
command to focus the search input.

ui[search.cells.strip-and-truncate]
Cell rendering helpers MUST strip HTML markup from highlighted cells, detect
and safely truncate long cell values, and toggle per-cell expansion state.

ui[search.favorites.inline-prompt]
Saving a favorite from search results MUST use an inline prompt state flow
without relying on imperative browser modals.
