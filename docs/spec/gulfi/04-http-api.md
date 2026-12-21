# HTTP API & Streaming

This chapter specifies Gulfi's HTTP endpoints for dataset ingestion, SSE search
streaming, document management, and runtime configuration inspection.

## Dataset Ingestion Endpoints

gulfi[api.ingest.multipart-roundtrip]
The HTTP API MUST support uploading CSV datasets via multipart `POST /api/ingest`,
listing ingested datasets via `GET /api/documents`, and deleting them via
`DELETE /api/documents/:name`.

gulfi[api.ingest.reject-missing-inputs]
The ingest HTTP endpoint MUST reject requests that omit required `embed_cols`
or omit uploaded `file` parts with a client error response.

gulfi[api.ingest.stream-progress]
The streaming ingest endpoint MUST emit incremental progress events as files
are ingested, indexed in `FTS5`, and embedded.

gulfi[api.ingest.partial-embed-resilience]
When embedding generation partially fails during streaming ingestion, the
endpoint MUST still persist the ingested dataset and report the partial
embedding failure to the caller.

## Search Endpoint

gulfi[api.search.sse-stream]
`GET /api/search` MUST stream matching rows over Server-Sent Events (SSE),
applying structured filters and returning matching metadata.

gulfi[api.search.invalid-filters-path]
When the `filters` query parameter contains invalid JSON or an invalid field
structure, `GET /api/search` MUST return a structured error response identifying
the failing field path.

## Runtime Configuration

gulfi[api.config.redact-secrets]
The runtime configuration endpoint (`GET /api/config`) MUST redact sensitive
secret values before serializing configuration to the client.
