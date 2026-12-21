import { formatThrownError, readResponseError } from "../errors/format";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import {
  type ConfigCmd,
  type ConfigMsg,
  initConfig,
  type RuntimeConfig,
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
  }
}

export function createConfigRuntime() {
  return createRuntime({
    init: initConfig,
    update: updateConfig,
    execute: executeConfigCmd,
  });
}
