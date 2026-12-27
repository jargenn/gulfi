import { api, formatFetchError } from "../api/client";
import { formatThrownError } from "../errors/format";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import { type ConfigCmd, type ConfigMsg, initConfig, updateConfig } from "./state";

function executeConfigCmd(cmd: ConfigCmd, dispatch: Dispatch<ConfigMsg>): Cleanup | void {
  switch (cmd.type) {
    case "FETCH_CONFIG": {
      const controller = new AbortController();
      void (async () => {
        try {
          const { data, error, response } = await api.GET("/api/config", {
            signal: controller.signal,
          });
          if (!response.ok || !data) {
            dispatch({
              type: "LOAD_FAILED",
              error: await formatFetchError(error, response, "fetch_config"),
            });
            return;
          }
          dispatch({ type: "LOAD_SUCCEEDED", config: data });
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
          const { data, error, response } = await api.PUT("/api/config", {
            body: cmd.payload,
            signal: controller.signal,
          });
          if (!response.ok || !data) {
            dispatch({
              type: "SAVE_FAILED",
              error: await formatFetchError(error, response, "save_config"),
            });
            return;
          }
          dispatch({ type: "SAVE_SUCCEEDED", response: data });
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
          const { data, error, response } = await api.POST("/api/config/reset", {
            signal: controller.signal,
          });
          if (!response.ok || !data) {
            dispatch({
              type: "RESET_FAILED",
              error: await formatFetchError(error, response, "reset_config"),
            });
            return;
          }
          dispatch({ type: "RESET_SUCCEEDED", response: data });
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
