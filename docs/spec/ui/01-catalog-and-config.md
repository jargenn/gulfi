# Catalog & Runtime Configuration

This chapter specifies dataset catalog selection, deletion fallback behavior,
formatting helpers, and runtime configuration loading in the web UI.

## Dataset Catalog

ui[catalog.selection.clear-when-empty]
When the loaded dataset catalog is empty, the catalog state machine MUST clear
any stale active dataset selection.

ui[catalog.selection.fallback-first]
When a previously saved active dataset selection is no longer present in the
loaded catalog, the catalog state machine MUST fall back to selecting the first
available dataset.

ui[catalog.delete.select-next]
When the currently active dataset is deleted, the catalog state machine MUST
select the next remaining dataset (or clear selection if none remain).

ui[catalog.format.labels-and-sizes]
Catalog formatting helpers MUST render localized Spanish index mode labels and
human-readable byte sizes.

## Runtime Configuration

ui[config.runtime.load-and-refresh]
The configuration state machine MUST fetch runtime configuration on `init` and
handle load, manual refresh, and error state transitions cleanly.

## Authentication Gate

ui[auth.gate.login-and-logout]
When backend authentication is enabled and the session is unauthenticated, the
authentication state machine MUST gate the interface behind the login flow,
transition to authenticated on successful login, and return to the login gate on
logout.
