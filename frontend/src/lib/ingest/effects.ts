import { api, formatFetchError } from "../api/client";
import { refreshCatalog, selectDocument } from "../catalog/effects";
import { formatApiError, formatThrownError } from "../errors/format";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import {
  buildIngestFormData,
  buildPreviewFormData,
  type IngestCmd,
  type IngestMsg,
  type IngestStreamEvent,
  init,
  update,
} from "./state";

function executeIngestCmd(cmd: IngestCmd, dispatch: Dispatch<IngestMsg>): Cleanup | void {
  switch (cmd.type) {
    case "PREVIEW_FILES": {
      const controller = new AbortController();
      void (async () => {
        try {
          const { data, error, response } = await api.POST("/api/ingest/preview", {
            body: {} as never,
            bodySerializer: () => buildPreviewFormData(cmd.files, cmd.folderName),
            signal: controller.signal,
          });

          if (!response.ok || !data) {
            dispatch({
              type: "PREVIEW_FAILED",
              error: await formatFetchError(error, response, "preview_files"),
            });
            return;
          }

          dispatch({ type: "PREVIEW_SUCCEEDED", preview: data });
        } catch (err) {
          if (controller.signal.aborted) return;
          dispatch({
            type: "PREVIEW_FAILED",
            error: formatThrownError(err, "preview_files"),
          });
        }
      })();
      return () => controller.abort();
    }

    case "SUBMIT_INGEST": {
      const controller = new AbortController();

      void (async () => {
        try {
          const { data, error, response } = await api.POST("/api/ingest/stream", {
            body: {} as never,
            bodySerializer: () => buildIngestFormData(cmd.payload),
            parseAs: "stream",
            signal: controller.signal,
          });

          if (!response.ok) {
            dispatch({
              type: "SUBMIT_FAILED",
              error: await formatFetchError(error, response, "ingest_dataset"),
            });
            return;
          }

          if (!data) {
            dispatch({
              type: "SUBMIT_FAILED",
              error: formatApiError(null, "ingest_dataset"),
            });
            return;
          }

          const reader = data.getReader();
          const decoder = new TextDecoder();
          let buffer = "";
          let finished = false;

          const handleLine = (rawLine: string) => {
            const trimmed = rawLine.trim();
            if (!trimmed) return;
            let event: IngestStreamEvent;
            try {
              event = JSON.parse(trimmed) as IngestStreamEvent;
            } catch {
              return;
            }
            if (event.type === "done") {
              finished = true;
              dispatch({ type: "SUBMIT_SUCCEEDED", report: event.report });
            } else if (event.type === "error") {
              finished = true;
              dispatch({
                type: "SUBMIT_FAILED",
                error: formatApiError(event, "ingest_dataset"),
              });
            } else {
              dispatch({ type: "INGEST_EVENT", event });
            }
          };

          while (true) {
            const { done, value } = await reader.read();
            if (done) break;
            buffer += decoder.decode(value, { stream: true });
            const lines = buffer.split("\n");
            buffer = lines.pop() ?? "";
            for (const line of lines) {
              handleLine(line);
            }
          }

          buffer += decoder.decode();
          if (buffer.trim()) {
            handleLine(buffer);
          }

          if (!finished) {
            dispatch({
              type: "SUBMIT_FAILED",
              error: formatApiError(null, "ingest_dataset"),
            });
          }
        } catch (err) {
          if (controller.signal.aborted) return;
          dispatch({
            type: "SUBMIT_FAILED",
            error: formatThrownError(err, "ingest_dataset"),
          });
        }
      })();

      return () => {
        controller.abort();
      };
    }

    case "SELECT_DOCUMENT":
      selectDocument(cmd.name);
      refreshCatalog();
      return;
  }
}

export function createIngestRuntime() {
  return createRuntime({
    init,
    update,
    execute: executeIngestCmd,
  });
}
