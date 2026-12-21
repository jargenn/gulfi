# Command-Line Interface & Terminal Protocol

This chapter specifies Gulfi's CLI output formatting, user-facing diagnostics,
and terminal progress reporting.

## Command Output Formatting

gulfi[cli.output.ingest-summary]
The CLI MUST format ingestion summaries clearly for both rows-only runs and
runs that build `FTS5` and vector indexes, as well as incremental ingest events.

gulfi[cli.output.delete-status]
The CLI document deletion command MUST render distinct, clear status messages
for successful deletion and when the target dataset is not found.

## Diagnostics & Terminal Progress

gulfi[cli.error.actionable-tips]
CLI errors MUST include actionable user-facing tips explaining how to recover
from common failure modes.

gulfi[cli.osc7501.progress-sequences]
Terminal progress reporting MUST emit well-formed OSC 7501 escape sequences for
start, progress, completion, and error states.
