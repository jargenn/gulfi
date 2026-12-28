import { describe, expect, it } from "vite-plus/test";
import { initAuth, updateAuth } from "./state";

// ui[verify auth.gate.login-and-logout]
describe("auth TEA update", () => {
  it("fetches auth status on init and handles login/logout transitions", () => {
    let [model, cmds] = initAuth();
    expect(model.checked).toBe(false);
    expect(cmds).toEqual([{ type: "FETCH_STATUS" }]);

    [model, cmds] = updateAuth(model, {
      type: "STATUS_LOADED",
      status: { enabled: true, authenticated: false, app_name: "Gulfi" },
    });
    expect(model.checked).toBe(true);
    expect(model.enabled).toBe(true);
    expect(model.authenticated).toBe(false);
    expect(model.appName).toBe("Gulfi");
    expect(cmds).toEqual([]);

    // Empty password rejected locally
    [model, cmds] = updateAuth(model, { type: "LOGIN_SUBMITTED" });
    expect(model.error).toBe("Ingresá la contraseña.");
    expect(cmds).toEqual([]);

    [model] = updateAuth(model, { type: "PASSWORD_CHANGED", value: "secret" });
    [model, cmds] = updateAuth(model, { type: "LOGIN_SUBMITTED" });
    expect(model.isSubmitting).toBe(true);
    expect(cmds).toEqual([{ type: "SUBMIT_LOGIN", password: "secret" }]);

    [model, cmds] = updateAuth(model, {
      type: "LOGIN_SUCCEEDED",
      status: { enabled: true, authenticated: true, app_name: "Gulfi" },
    });
    expect(model.authenticated).toBe(true);
    expect(model.password).toBe("");
    expect(model.isSubmitting).toBe(false);
    expect(cmds).toEqual([]);

    [model, cmds] = updateAuth(model, { type: "LOGOUT_REQUESTED" });
    expect(cmds).toEqual([{ type: "SUBMIT_LOGOUT" }]);

    [model] = updateAuth(model, { type: "LOGOUT_SUCCEEDED" });
    expect(model.authenticated).toBe(false);
  });
});
