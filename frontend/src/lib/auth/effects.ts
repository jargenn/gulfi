import { api, formatFetchError } from "../api/client";
import { refreshCatalog } from "../catalog/effects";
import { formatThrownError } from "../errors/format";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import { type AuthCmd, type AuthMsg, initAuth, updateAuth } from "./state";

function executeAuthCmd(cmd: AuthCmd, dispatch: Dispatch<AuthMsg>): Cleanup | void {
  switch (cmd.type) {
    case "FETCH_STATUS": {
      const controller = new AbortController();
      void (async () => {
        try {
          const { data, error, response } = await api.GET("/api/auth/status", {
            signal: controller.signal,
          });
          if (!response.ok || !data) {
            dispatch({
              type: "STATUS_FAILED",
              error: await formatFetchError(error, response, "network"),
            });
            return;
          }
          dispatch({ type: "STATUS_LOADED", status: data });
        } catch (err) {
          if (controller.signal.aborted) return;
          dispatch({
            type: "STATUS_FAILED",
            error: formatThrownError(err, "network"),
          });
        }
      })();
      return () => controller.abort();
    }

    case "SUBMIT_LOGIN": {
      const controller = new AbortController();
      void (async () => {
        try {
          const { data, error, response } = await api.POST("/api/auth/login", {
            body: { password: cmd.password },
            signal: controller.signal,
          });
          if (!response.ok || !data) {
            dispatch({
              type: "LOGIN_FAILED",
              error:
                response.status === 401
                  ? "Contraseña incorrecta."
                  : await formatFetchError(error, response, "unknown"),
            });
            return;
          }
          dispatch({ type: "LOGIN_SUCCEEDED", status: data });
          refreshCatalog();
        } catch (err) {
          if (controller.signal.aborted) return;
          dispatch({
            type: "LOGIN_FAILED",
            error: formatThrownError(err, "network"),
          });
        }
      })();
      return () => controller.abort();
    }

    case "SUBMIT_LOGOUT": {
      void (async () => {
        try {
          await api.POST("/api/auth/logout");
        } finally {
          dispatch({ type: "LOGOUT_SUCCEEDED" });
        }
      })();
      return;
    }
  }
}

const authRuntime = createRuntime({
  init: initAuth,
  update: updateAuth,
  execute: executeAuthCmd,
});

export const authModel = authRuntime.model;
export const dispatchAuth = authRuntime.dispatch;

export function logout() {
  authRuntime.dispatch({ type: "LOGOUT_REQUESTED" });
}
