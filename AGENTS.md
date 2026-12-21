# Agent Guidelines

## Code Review Requirement

- Always present the **full diff** (e.g., unified `diff` code blocks) of every code change made so the user can review all modifications directly.
- Do not omit, summarize away, or truncate hunks of modified code when reporting changes.

## Execution Model

- **Do not spawn subagents** (no `invoke_subagent`, `define_subagent`, swarms, or multi-agent workflows). Perform all research, edits, and verification directly in the main agent session.

## Commands
- Always look first for a Justfile file and check if any recipe there is useful

## Spec Traceability (Tracey)

- Use the `tracey` skill and Tracey MCP tools (`tracey_status`, `tracey_rule`, `tracey_validate`, etc.) when working on code or tests covered by specs in `docs/spec/`.
- When adding or modifying behavior covered by an existing requirement, add or update the corresponding `impl` and `verify` annotations and run `tracey_validate` to confirm references are valid.
- Treat `docs/spec/` as **read-only unless explicitly asked**: only annotate code and tests against specs written by the user; never create or edit files in `docs/spec/` unprompted.
