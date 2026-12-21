import { noCmd, type UpdateResult, withCmd } from "../tea/runtime";

export interface RuntimeConfig {
  runtime: {
    version: string;
    sqlite_version: string;
    vector_engine: string;
  };
  application: {
    name: string;
    host: string;
    port: number;
    log_level: string;
    open_browser: boolean;
  };
  database: {
    path: string;
  };
  embedding_provider: {
    endpoint_url: string;
    model: string;
    auth_configured: boolean;
    dimensions: number;
    encoding_format: string;
    chunk_size: number;
    concurrency: number;
    base_delay_secs: number;
  };
}

export interface ConfigModel {
  config: RuntimeConfig | null;
  isLoading: boolean;
  error: string | null;
}

export type ConfigMsg =
  | { type: "REFRESH_REQUESTED" }
  | { type: "LOAD_SUCCEEDED"; config: RuntimeConfig }
  | { type: "LOAD_FAILED"; error: string };

export type ConfigCmd = { type: "FETCH_CONFIG" };

// ui[impl config.runtime.load-and-refresh]
export function initConfig(): UpdateResult<ConfigModel, ConfigCmd> {
  return withCmd({ config: null, isLoading: true, error: null }, { type: "FETCH_CONFIG" });
}

export function updateConfig(
  model: ConfigModel,
  msg: ConfigMsg,
): UpdateResult<ConfigModel, ConfigCmd> {
  switch (msg.type) {
    case "REFRESH_REQUESTED":
      return withCmd({ ...model, isLoading: true, error: null }, { type: "FETCH_CONFIG" });

    case "LOAD_SUCCEEDED":
      return noCmd({
        config: msg.config,
        isLoading: false,
        error: null,
      });

    case "LOAD_FAILED":
      return noCmd({
        ...model,
        isLoading: false,
        error: msg.error,
      });
  }
}
