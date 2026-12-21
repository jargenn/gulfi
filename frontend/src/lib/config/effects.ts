import { formatThrownError, readResponseError } from "../errors/format";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import {
  type ConfigCmd,
  type ConfigMsg,
  initConfig,
  type RuntimeConfig,
  type UpdateConfigResponse,
  updateConfig,
} from "./state";

const apiUrl = import.meta.env.VITE_API_URL ?? "";

function executeConfigCmd(cmd: ConfigCmd, dispatch: Dispatch<ConfigMsg>): Cleanup | void {
  switch (cmd.type) {
    case "FETCH_CONFIG": {
      const controller = new AbortController();
      void (async () => {
        try {
          const response = await fetch(`${apiUrl}/api/config`, {
            signal: controller.signal,
          });
          if (!response.ok) {
            dispatch({
              type: "LOAD_FAILED",
              error: await readResponseError(response, "fetch_config"),
            });
            return;
          }
          const config: RuntimeConfig = await response.json();
          dispatch({ type: "LOAD_SUCCEEDED", config });
        } catch (err) {
          if (controller.signal.aborted) return;
          dispatch({
            type: "LOAD_FAILED",
            error: formatThrownError(err, "fetch_config"),
          });
        }
      })();
      return () => controller.abort();
    }

    case "SAVE_CONFIG": {
      const controller = new AbortController();
      void (async () => {
        try {
          const response = await fetch(`${apiUrl}/api/config`, {
            method: "PUT",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify(cmd.payload),
            signal: controller.signal,
          });
          if (!response.ok) {
            dispatch({
              type: "SAVE_FAILED",
              error: await readResponseError(response, "save_config"),
            });
            return;
          }
          const result: UpdateConfigResponse = await response.json();
          dispatch({ type: "SAVE_SUCCEEDED", response: result });
        } catch (err) {
          if (controller.signal.aborted) return;
          dispatch({
            type: "SAVE_FAILED",
            error: formatThrownError(err, "save_config"),
          });
        }
      })();
      return () => controller.abort();
    }

    case "RESET_CONFIG": {
      const controller = new AbortController();
      void (async () => {
        try {
          const response = await fetch(`${apiUrl}/api/config/reset`, {
            method: "POST",
            signal: controller.signal,
          });
          if (!response.ok) {
            dispatch({
              type: "RESET_FAILED",
              error: await readResponseError(response, "reset_config"),
            });
            return;
          }
          const result: UpdateConfigResponse = await response.json();
          dispatch({ type: "RESET_SUCCEEDED", response: result });
        } catch (err) {
          if (controller.signal.aborted) return;
          dispatch({
            type: "RESET_FAILED",
            error: formatThrownError(err, "reset_config"),
          });
        }
      })();
      return () => controller.abort();
    }
  }
}

export function createConfigRuntime() {
  return createRuntime({
    init: initConfig,
    update: updateConfig,
    execute: executeConfigCmd,
  });
}
