import { describe, expect, it } from "vite-plus/test";
import { initConfig, type RuntimeConfig, updateConfig } from "./state";

const sampleConfig: RuntimeConfig = {
  runtime: {
    version: "0.10.2",
    sqlite_version: "3.47.0",
    vector_engine: "pure-rust cosine",
    config_path: "/home/user/.config/gulfi/config.yml",
  },
  application: {
    name: "gulfi",
    host: "127.0.0.1",
    port: 3000,
    log_level: "info",
    log_file: "./gulfi.log",
    open_browser: false,
  },
  database: {
    path: "./gulfi.db",
  },
  embedding_provider: {
    endpoint_url: "https://api.openai.com/v1/embeddings",
    model: "text-embedding-3-small",
    auth_configured: true,
    dimensions: 1536,
    encoding_format: "float",
    chunk_size: 512,
    concurrency: 4,
    base_delay_secs: 2,
  },
};

describe("config TEA update", () => {
  // ui[verify config.runtime.load-and-refresh]
  it("fetches runtime config on init and handles load/refresh/error", () => {
    let [model, cmds] = initConfig();
    expect(model.isLoading).toBe(true);
    expect(cmds).toEqual([{ type: "FETCH_CONFIG" }]);

    [model, cmds] = updateConfig(model, {
      type: "LOAD_SUCCEEDED",
      config: sampleConfig,
    });
    expect(model.isLoading).toBe(false);
    expect(model.config?.application.port).toBe(3000);
    expect(model.draft?.port).toBe("3000");
    expect(model.isDirty).toBe(false);
    expect(cmds).toEqual([]);

    [model, cmds] = updateConfig(model, { type: "REFRESH_REQUESTED" });
    expect(model.isLoading).toBe(true);
    expect(cmds).toEqual([{ type: "FETCH_CONFIG" }]);

    [model] = updateConfig(model, { type: "LOAD_FAILED", error: "offline" });
    expect(model.isLoading).toBe(false);
    expect(model.error).toBe("offline");
  });

  it("edits draft fields, validates, saves, and handles reset to defaults", () => {
    let [model] = initConfig();
    [model] = updateConfig(model, { type: "LOAD_SUCCEEDED", config: sampleConfig });

    let cmds;
    [model, cmds] = updateConfig(model, {
      type: "FIELD_CHANGED",
      patch: { model: "text-embedding-3-large", port: "4000" },
    });
    expect(model.isDirty).toBe(true);
    expect(cmds).toEqual([]);

    [model, cmds] = updateConfig(model, { type: "SAVE_REQUESTED" });
    expect(model.isSaving).toBe(true);
    expect(cmds).toHaveLength(1);
    expect(cmds[0]?.type).toBe("SAVE_CONFIG");

    const updated: RuntimeConfig = {
      ...sampleConfig,
      application: { ...sampleConfig.application, port: 4000 },
      embedding_provider: {
        ...sampleConfig.embedding_provider,
        model: "text-embedding-3-large",
      },
    };
    [model, cmds] = updateConfig(model, {
      type: "SAVE_SUCCEEDED",
      response: { config: updated, restart_required: true },
    });
    expect(model.isSaving).toBe(false);
    expect(model.isDirty).toBe(false);
    expect(model.restartRequired).toBe(true);
    expect(model.notice).toContain("Reiniciá Gulfi");
    expect(cmds).toEqual([]);

    [model, cmds] = updateConfig(model, { type: "RESET_REQUESTED" });
    expect(model.isResetting).toBe(true);
    expect(cmds).toEqual([{ type: "RESET_CONFIG" }]);

    [model, cmds] = updateConfig(model, {
      type: "RESET_SUCCEEDED",
      response: { config: sampleConfig, restart_required: false },
    });
    expect(model.isResetting).toBe(false);
    expect(model.isDirty).toBe(false);
    expect(model.draft?.port).toBe("3000");
    expect(model.notice).toContain("Valores por defecto restaurados");
    expect(cmds).toEqual([]);
  });

  it("rejects invalid numeric fields before emitting SAVE_CONFIG", () => {
    let [model] = initConfig();
    [model] = updateConfig(model, { type: "LOAD_SUCCEEDED", config: sampleConfig });
    [model] = updateConfig(model, { type: "FIELD_CHANGED", patch: { port: "99999" } });

    const [nextModel, cmds] = updateConfig(model, { type: "SAVE_REQUESTED" });
    expect(nextModel.isSaving).toBe(false);
    expect(nextModel.error).toContain("puerto");
    expect(cmds).toEqual([]);
  });
});
