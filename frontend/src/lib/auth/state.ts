import type { AuthStatus } from "../api/types";
import { noCmd, type UpdateResult, withCmd } from "../tea/runtime";

export type { AuthStatus };

export interface AuthModel {
  checked: boolean;
  enabled: boolean;
  authenticated: boolean;
  appName: string;
  password: string;
  isSubmitting: boolean;
  error: string | null;
}

export type AuthMsg =
  | { type: "STATUS_LOADED"; status: AuthStatus }
  | { type: "STATUS_FAILED"; error: string }
  | { type: "PASSWORD_CHANGED"; value: string }
  | { type: "LOGIN_SUBMITTED" }
  | { type: "LOGIN_SUCCEEDED"; status: AuthStatus }
  | { type: "LOGIN_FAILED"; error: string }
  | { type: "LOGOUT_REQUESTED" }
  | { type: "LOGOUT_SUCCEEDED" };

export type AuthCmd =
  | { type: "FETCH_STATUS" }
  | { type: "SUBMIT_LOGIN"; password: string }
  | { type: "SUBMIT_LOGOUT" };

export function initAuth(): UpdateResult<AuthModel, AuthCmd> {
  return withCmd(
    {
      checked: false,
      enabled: false,
      authenticated: false,
      appName: "Gulfi",
      password: "",
      isSubmitting: false,
      error: null,
    },
    { type: "FETCH_STATUS" },
  );
}

// ui[impl auth.gate.login-and-logout]
export function updateAuth(model: AuthModel, msg: AuthMsg): UpdateResult<AuthModel, AuthCmd> {
  switch (msg.type) {
    case "STATUS_LOADED":
      return noCmd({
        ...model,
        checked: true,
        enabled: msg.status.enabled,
        authenticated: msg.status.authenticated,
        appName: msg.status.app_name?.trim() || model.appName,
        error: null,
      });

    case "STATUS_FAILED":
      return noCmd({
        ...model,
        checked: true,
        error: msg.error,
      });

    case "PASSWORD_CHANGED":
      return noCmd({
        ...model,
        password: msg.value,
        error: null,
      });

    case "LOGIN_SUBMITTED": {
      if (model.isSubmitting) return noCmd(model);
      const trimmed = model.password.trim();
      if (!trimmed) {
        return noCmd({ ...model, error: "Ingresá la contraseña." });
      }
      return withCmd(
        { ...model, isSubmitting: true, error: null },
        { type: "SUBMIT_LOGIN", password: trimmed },
      );
    }

    case "LOGIN_SUCCEEDED":
      return noCmd({
        ...model,
        checked: true,
        enabled: msg.status.enabled,
        authenticated: msg.status.authenticated,
        appName: msg.status.app_name?.trim() || model.appName,
        password: "",
        isSubmitting: false,
        error: null,
      });

    case "LOGIN_FAILED":
      return noCmd({
        ...model,
        isSubmitting: false,
        error: msg.error,
      });

    case "LOGOUT_REQUESTED":
      return withCmd({ ...model, isSubmitting: true, error: null }, { type: "SUBMIT_LOGOUT" });

    case "LOGOUT_SUCCEEDED":
      return noCmd({
        ...model,
        authenticated: false,
        password: "",
        isSubmitting: false,
        error: null,
      });
  }
}
