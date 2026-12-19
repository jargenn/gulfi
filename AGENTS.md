# Agent Guidelines

## Code Review Requirement

- Always present the **full diff** (e.g., unified `diff` code blocks) of every code change made so the user can review all modifications directly.
- Do not omit, summarize away, or truncate hunks of modified code when reporting changes.

## Execution Model

- **Do not spawn subagents** (no `invoke_subagent`, `define_subagent`, swarms, or multi-agent workflows). Perform all research, edits, and verification directly in the main agent session.

## Commands
- Always look first for a Justfile file and check if any recipe there is useful
