import { noCmd, type UpdateResult, withCmd } from "../tea/runtime";

export interface RuntimeConfig {
  runtime: {
    version: string;
    sqlite_version: string;
    vector_engine: string;
    config_path?: string;
  };
  application: {
    name: string;
    host: string;
    port: number;
    log_level: string;
    log_file?: string;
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

export interface ConfigDraft {
  name: string;
  host: string;
  port: string;
  log_level: string;
  log_file: string;
  open_browser: boolean;
  db_path: string;
  endpoint_url: string;
  model: string;
  auth_token: string;
  clear_auth_token: boolean;
  dimensions: string;
  encoding_format: string;
  chunk_size: string;
  concurrency: string;
  base_delay_secs: string;
}

export interface UpdateConfigPayload {
  application: {
    name: string;
    host: string;
    port: number;
    log_level: string;
    log_file: string | null;
    open_browser: boolean;
  };
  database: {
    path: string;
  };
  embedding_provider: {
    endpoint_url: string;
    model: string;
    auth_token: string | null;
    clear_auth_token: boolean;
    dimensions: number | null;
    encoding_format: string | null;
    chunk_size: number;
    concurrency: number;
    base_delay_secs: number;
  };
}

export interface UpdateConfigResponse {
  config: RuntimeConfig;
  restart_required: boolean;
}

export interface ConfigModel {
  config: RuntimeConfig | null;
  draft: ConfigDraft | null;
  isLoading: boolean;
  isSaving: boolean;
  isResetting: boolean;
  isDirty: boolean;
  error: string | null;
  notice: string | null;
  restartRequired: boolean;
}

export type ConfigMsg =
  | { type: "REFRESH_REQUESTED" }
  | { type: "LOAD_SUCCEEDED"; config: RuntimeConfig }
  | { type: "LOAD_FAILED"; error: string }
  | { type: "FIELD_CHANGED"; patch: Partial<ConfigDraft> }
  | { type: "SAVE_REQUESTED" }
  | { type: "SAVE_SUCCEEDED"; response: UpdateConfigResponse }
  | { type: "SAVE_FAILED"; error: string }
  | { type: "RESET_REQUESTED" }
  | { type: "RESET_SUCCEEDED"; response: UpdateConfigResponse }
  | { type: "RESET_FAILED"; error: string };

export type ConfigCmd =
  | { type: "FETCH_CONFIG" }
  | { type: "SAVE_CONFIG"; payload: UpdateConfigPayload }
  | { type: "RESET_CONFIG" };

export function draftFromConfig(config: RuntimeConfig): ConfigDraft {
  return {
    name: config.application.name,
    host: config.application.host,
    port: String(config.application.port),
    log_level: config.application.log_level,
    log_file: config.application.log_file ?? "./gulfi.log",
    open_browser: config.application.open_browser,
    db_path: config.database.path,
    endpoint_url: config.embedding_provider.endpoint_url,
    model: config.embedding_provider.model,
    auth_token: "",
    clear_auth_token: false,
    dimensions: String(config.embedding_provider.dimensions),
    encoding_format: config.embedding_provider.encoding_format,
    chunk_size: String(config.embedding_provider.chunk_size),
    concurrency: String(config.embedding_provider.concurrency),
    base_delay_secs: String(config.embedding_provider.base_delay_secs),
  };
}

function parsePositiveInt(raw: string, label: string): { value: number } | { error: string } {
  const trimmed = raw.trim();
  if (!/^\d+$/.test(trimmed)) {
    return { error: `${label} debe ser un número entero positivo.` };
  }
  const value = Number.parseInt(trimmed, 10);
  if (!Number.isFinite(value) || value <= 0) {
    return { error: `${label} debe ser mayor a 0.` };
  }
  return { value };
}

function parseNonNegativeInt(raw: string, label: string): { value: number } | { error: string } {
  const trimmed = raw.trim();
  if (!/^\d+$/.test(trimmed)) {
    return { error: `${label} debe ser un número entero mayor o igual a 0.` };
  }
  const value = Number.parseInt(trimmed, 10);
  if (!Number.isFinite(value) || value < 0) {
    return { error: `${label} debe ser mayor o igual a 0.` };
  }
  return { value };
}

export function buildUpdatePayload(
  draft: ConfigDraft,
): { payload: UpdateConfigPayload } | { error: string } {
  const port = parsePositiveInt(draft.port, "El puerto");
  if ("error" in port) return port;
  if (port.value > 65535) {
    return { error: "El puerto debe estar entre 1 y 65535." };
  }

  const chunkSize = parsePositiveInt(draft.chunk_size, "El tamaño de lote (chunk_size)");
  if ("error" in chunkSize) return chunkSize;

  const concurrency = parsePositiveInt(draft.concurrency, "La concurrencia");
  if ("error" in concurrency) return concurrency;

  const baseDelay = parseNonNegativeInt(draft.base_delay_secs, "La espera base");
  if ("error" in baseDelay) return baseDelay;

  let dimensions: number | null = null;
  if (draft.dimensions.trim().length > 0) {
    const parsedDim = parsePositiveInt(draft.dimensions, "Las dimensiones");
    if ("error" in parsedDim) return parsedDim;
    dimensions = parsedDim.value;
  }

  const token = draft.auth_token.trim();

  return {
    payload: {
      application: {
        name: draft.name.trim(),
        host: draft.host.trim(),
        port: port.value,
        log_level: draft.log_level.trim(),
        log_file: draft.log_file.trim() || null,
        open_browser: draft.open_browser,
      },
      database: {
        path: draft.db_path.trim(),
      },
      embedding_provider: {
        endpoint_url: draft.endpoint_url.trim(),
        model: draft.model.trim(),
        auth_token: draft.clear_auth_token ? null : token || null,
        clear_auth_token: draft.clear_auth_token,
        dimensions,
        encoding_format: draft.encoding_format.trim() || null,
        chunk_size: chunkSize.value,
        concurrency: concurrency.value,
        base_delay_secs: baseDelay.value,
      },
    },
  };
}

// ui[impl config.runtime.load-and-refresh]
export function initConfig(): UpdateResult<ConfigModel, ConfigCmd> {
  return withCmd(
    {
      config: null,
      draft: null,
      isLoading: true,
      isSaving: false,
      isResetting: false,
      isDirty: false,
      error: null,
      notice: null,
      restartRequired: false,
    },
    { type: "FETCH_CONFIG" },
  );
}

export function updateConfig(
  model: ConfigModel,
  msg: ConfigMsg,
): UpdateResult<ConfigModel, ConfigCmd> {
  switch (msg.type) {
    case "REFRESH_REQUESTED":
      return withCmd(
        { ...model, isLoading: true, error: null, notice: null },
        { type: "FETCH_CONFIG" },
      );

    case "LOAD_SUCCEEDED":
      return noCmd({
        ...model,
        config: msg.config,
        draft: draftFromConfig(msg.config),
        isLoading: false,
        isDirty: false,
        error: null,
      });

    case "LOAD_FAILED":
      return noCmd({
        ...model,
        isLoading: false,
        error: msg.error,
      });

    case "FIELD_CHANGED": {
      if (!model.draft) return noCmd(model);
      const nextDraft: ConfigDraft = { ...model.draft, ...msg.patch };
      if (msg.patch.clear_auth_token) {
        nextDraft.auth_token = "";
      } else if (msg.patch.auth_token && msg.patch.auth_token.length > 0) {
        nextDraft.clear_auth_token = false;
      }
      return noCmd({
        ...model,
        draft: nextDraft,
        isDirty: true,
        error: null,
        notice: null,
      });
    }

    case "SAVE_REQUESTED": {
      if (!model.draft || model.isSaving || model.isResetting) return noCmd(model);
      const built = buildUpdatePayload(model.draft);
      if ("error" in built) {
        return noCmd({ ...model, error: built.error, notice: null });
      }
      return withCmd(
        { ...model, isSaving: true, error: null, notice: null },
        { type: "SAVE_CONFIG", payload: built.payload },
      );
    }

    case "SAVE_SUCCEEDED": {
      const { config, restart_required } = msg.response;
      return noCmd({
        ...model,
        config,
        draft: draftFromConfig(config),
        isSaving: false,
        isDirty: false,
        error: null,
        restartRequired: restart_required,
        notice: restart_required
          ? "Configuración guardada. Reiniciá Gulfi para aplicar cambios de servidor, logs o base de datos."
          : "Configuración guardada y aplicada.",
      });
    }

    case "SAVE_FAILED":
      return noCmd({
        ...model,
        isSaving: false,
        error: msg.error,
      });

    case "RESET_REQUESTED": {
      if (model.isSaving || model.isResetting) return noCmd(model);
      return withCmd(
        { ...model, isResetting: true, error: null, notice: null },
        { type: "RESET_CONFIG" },
      );
    }

    case "RESET_SUCCEEDED": {
      const { config, restart_required } = msg.response;
      return noCmd({
        ...model,
        config,
        draft: draftFromConfig(config),
        isResetting: false,
        isDirty: false,
        error: null,
        restartRequired: restart_required,
        notice: restart_required
          ? "Valores por defecto restaurados. Reiniciá Gulfi para aplicar cambios de servidor, logs o base de datos."
          : "Valores por defecto restaurados y aplicados.",
      });
    }

    case "RESET_FAILED":
      return noCmd({
        ...model,
        isResetting: false,
        error: msg.error,
      });
  }
}
