# History & Favorites

This chapter specifies search history browsing/deletion and saved favorites
management in the web UI.

## Search History

ui[history.items.fetch-and-delete]
The history state machine MUST fetch full search history items and support
deleting individual history entries.

ui[history.floating.select-and-url]
Opening the floating history view MUST fetch a history summary, emit a trimmed
query selection when an item is chosen, and build valid search URLs from
history entries.

## Favorites

ui[favorites.crud.load-delete-export]
The favorites state machine MUST fetch favorites on `init` when a document is
selected, support loading and deleting favorite entries, and format favorite
payloads into newline-delimited CSV export declaratively.
