# Deployment, Security & Operations

This chapter specifies Gulfi's production deployment, no-NGINX edge security,
configuration override, headless logging, and SQLite operational requirements.

## Authentication & Sessions

gulfi[deploy.auth.full-gate-and-sessions]
When `auth_settings.password` or `auth_settings.api_token` is configured, all
`/api/*` routes except `/api/health_check` and `/api/auth/*` MUST require either
a valid SQLite-persisted `gulfi_session` cookie (`HttpOnly`, `SameSite=Lax`, and
`Secure` over HTTPS) or a constant-time-verified Bearer `api_token`, returning
`401 Unauthorized` otherwise.

gulfi[deploy.auth.non-loopback-guard]
Binding a non-loopback host address without authentication configured MUST fail
at startup unless `auth_settings.allow_unauthenticated_remote` is explicitly
enabled.

## Built-in TLS & Listener Binding

gulfi[deploy.tls.validation-and-redirect]
Partial TLS configuration (`cert_path` without `key_path`, `key_path` without
`cert_path`, or `redirect_http_port` without TLS enabled) MUST fail fast at
startup; when TLS is enabled with `redirect_http_port`, HTTP requests MUST
redirect to HTTPS with `308 Permanent Redirect`.

gulfi[deploy.net.fail-fast-bind]
If the configured host and port cannot be bound, server startup MUST fail with
an error rather than falling back to an ephemeral port.

## Edge Hardening

gulfi[deploy.hardening.security-headers]
HTTP responses MUST include `X-Content-Type-Options: nosniff`,
`X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, and
`Content-Security-Policy`, and MUST emit `Strict-Transport-Security` when TLS is
enabled.

gulfi[deploy.hardening.rate-limiting]
The server MUST enforce per-IP token-bucket rate limits on `/api/auth/login`,
`/api/ingest*`, and general `/api/*` routes, returning `429 Too Many Requests`
with a `Retry-After` header when a client exceeds its quota.

gulfi[deploy.hardening.ingest-concurrency]
Concurrent ingest requests exceeding the configured permit cap MUST be rejected
immediately with `503 Service Unavailable` before buffering multipart uploads.

gulfi[deploy.hardening.sanitize-500]
Internal server errors (`500`) MUST log detailed diagnostics server-side and
return a generic `"Internal server error"` message to HTTP clients without
leaking internal paths or error details.

## Configuration & Journald Logging

gulfi[deploy.config.env-overrides]
`GULFI_*` environment variables using `__` as the nested section separator MUST
override values loaded from `config.yml`, and empty `log_file` values MUST
disable file logging.

gulfi[deploy.logging.journald-and-json]
The logging pipeline MUST support disabling file output (`log_file: null` or
`--no-log-file`), emitting structured `json` console logs (`--log-format json`),
and omitting ANSI escape sequences when `stdout` is not a TTY or `NO_COLOR` is
set.

## Storage Concurrency, Health Checks & Backups

gulfi[deploy.storage.read-pool-and-health]
Read-only API endpoints and `GET /api/health_check` (`SELECT 1`) MUST execute
against the WAL read-only connection pool so concurrent reads and liveness
probes succeed while write operations hold the primary database mutex.

gulfi[deploy.storage.online-backup]
`gulfi backup <OUTPUT>` MUST produce a consistent, compacted standalone SQLite
snapshot via `VACUUM INTO` while the database is open in WAL mode, refusing to
overwrite an existing destination file unless `--overwrite` is passed.

## Systemd & NixOS Packaging *(Non-Normative)*

- Gulfi exports a typed NixOS module (`nix/module.nix`, exposed via `flake.nix`
  as `nixosModules.default` and `nixosModules.gulfi`) configuring
  `services.gulfi.*`.
- Secrets (`GULFI_AUTH_SETTINGS__PASSWORD`, `GULFI_AUTH_SETTINGS__API_TOKEN`,
  `GULFI_EMBEDDING_PROVIDER__AUTH_TOKEN`) are injected via systemd
  `EnvironmentFile` rather than stored in `/nix/store`.
- The generated `gulfi.service` unit runs with `DynamicUser=true`,
  `StateDirectory="gulfi"`, `ProtectSystem="strict"`, `PrivateTmp=true`,
  `NoNewPrivileges=true`, `ProtectHome=true`, `MemoryDenyWriteExecute=true`,
  `UMask="0077"`, `--no-log-file`, and automatic `CAP_NET_BIND_SERVICE` when
  binding ports below `1024`.
- Enabling `services.gulfi.backup.enable` provisions a hardened `gulfi-backup`
  oneshot service and `systemd` timer that runs `gulfi backup` on schedule and
  optionally prunes snapshots older than `keepDays`.
