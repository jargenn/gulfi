import { describe, expect, it } from "vite-plus/test";
import { initConfig, type RuntimeConfig, updateConfig } from "./state";

const sampleConfig: RuntimeConfig = {
  runtime: {
    version: "0.10.2",
    sqlite_version: "3.47.0",
    vector_engine: "pure-rust cosine",
  },
  application: {
    name: "gulfi",
    host: "127.0.0.1",
    port: 3000,
    log_level: "info",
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
    expect(cmds).toEqual([]);

    [model, cmds] = updateConfig(model, { type: "REFRESH_REQUESTED" });
    expect(model.isLoading).toBe(true);
    expect(cmds).toEqual([{ type: "FETCH_CONFIG" }]);

    [model] = updateConfig(model, { type: "LOAD_FAILED", error: "offline" });
    expect(model.isLoading).toBe(false);
    expect(model.error).toBe("offline");
  });
});
