import { refreshCatalog } from "../catalog/effects";
import { formatThrownError, readResponseError } from "../errors/format";
import { type Cleanup, createRuntime, type Dispatch } from "../tea/runtime";
import { type AuthCmd, type AuthMsg, type AuthStatus, initAuth, updateAuth } from "./state";

const apiUrl = import.meta.env.VITE_API_URL ?? "";

function executeAuthCmd(cmd: AuthCmd, dispatch: Dispatch<AuthMsg>): Cleanup | void {
  switch (cmd.type) {
    case "FETCH_STATUS": {
      const controller = new AbortController();
      void (async () => {
        try {
          const response = await fetch(`${apiUrl}/api/auth/status`, {
            credentials: "same-origin",
            signal: controller.signal,
          });
          if (!response.ok) {
            dispatch({
              type: "STATUS_FAILED",
              error: await readResponseError(response, "network"),
            });
            return;
          }
          const status: AuthStatus = await response.json();
          dispatch({ type: "STATUS_LOADED", status });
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
          const response = await fetch(`${apiUrl}/api/auth/login`, {
            method: "POST",
            credentials: "same-origin",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ password: cmd.password }),
            signal: controller.signal,
          });
          if (!response.ok) {
            dispatch({
              type: "LOGIN_FAILED",
              error:
                response.status === 401
                  ? "Contraseña incorrecta."
                  : await readResponseError(response, "unknown"),
            });
            return;
          }
          const status: AuthStatus = await response.json();
          dispatch({ type: "LOGIN_SUCCEEDED", status });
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
          await fetch(`${apiUrl}/api/auth/logout`, {
            method: "POST",
            credentials: "same-origin",
          });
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
