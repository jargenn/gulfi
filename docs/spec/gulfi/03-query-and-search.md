# Query DSL & Search Engine

This chapter specifies Gulfi's query DSL parser, full-text (`FTS5`) execution,
pure-Rust vector similarity, and Reciprocal Rank Fusion (`RRF`) hybrid search.

## Query DSL

gulfi[query.dsl.parse-operators]
The query DSL parser MUST parse free-text queries alongside filter comparison
operators (`:`, `=`, `!=`, `>`, `>=`, `<`, `<=`) and preserve commas inside
quoted filter values.

gulfi[query.dsl.structured-filters]
The query parser MUST support structured filter inputs and convert them into
typed filter predicates usable by the search engine.

gulfi[query.dsl.reject-malformed]
The query DSL parser MUST reject malformed inputs—including control characters,
empty queries, missing query prefixes, missing colons, missing keys or values,
and invalid tokens—with an explicit error and MUST NOT panic.

## Full-Text Search (`FTS5`)

gulfi[search.fts.escape-and-phrases]
FTS5 match expression construction MUST escape special characters safely while
preserving quoted phrase queries.

gulfi[search.fts.numeric-operators]
FTS5 search queries MUST apply numeric range and comparison filter operators
accurately against dataset columns.

## Vector & Hybrid Search

gulfi[search.vector.cosine-similarity]
Pure-Rust vector search MUST compute cosine similarity scores over stored
embeddings and rank results by descending similarity.

gulfi[search.hybrid.rrf-prefilter]
Hybrid search MUST apply structured pre-filters before fusion and combine
full-text and vector rankings using Reciprocal Rank Fusion (`RRF`).
