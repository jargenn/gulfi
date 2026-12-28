import {
  type ApiErrorPayload,
  FALLBACK_ES,
  type FallbackKey,
  formatErrorCode,
  formatHttpStatusError,
  tryTranslateRawDetail,
} from "./es";

export { type ApiErrorPayload, type FallbackKey };

function isJsonParseErrorMessage(message: string): boolean {
  return /json\.parse|unexpected (?:token|end of json|character)|is not valid json|json input/i.test(
    message,
  );
}

function invalidServerJsonMessage(fallback: FallbackKey): string {
  const prefix =
    fallback === "unknown" || fallback === "network" ? "" : `${FALLBACK_ES[fallback]} `;
  return `${prefix}El servidor devolvió una respuesta inválida (no se pudo leer el JSON).`;
}

function timeoutMessage(fallback: FallbackKey): string {
  const prefix =
    fallback === "unknown" || fallback === "network" ? "" : `${FALLBACK_ES[fallback]} `;
  return `${prefix}La solicitud tardó demasiado en responder.`;
}

function shouldLogToConsole(): boolean {
  return import.meta.env?.MODE !== "test";
}

export interface ClientErrorLogContext {
  operation: FallbackKey;
  url?: string;
  status?: number;
  statusText?: string;
  code?: string;
  params?: Record<string, unknown>;
  date?: string;
  serverError?: string;
  userMessage: string;
  payload?: ApiErrorPayload | null;
  rawError?: unknown;
}

export function logClientError(context: ClientErrorLogContext): void {
  if (!shouldLogToConsole()) return;
  const isServerOrNetwork = context.status === undefined || context.status >= 500;
  const label = `[gulfi:${context.operation}] ${context.status ? `HTTP ${context.status}` : "client error"}${context.code ? ` (${context.code})` : ""}`;
  if (isServerOrNetwork) {
    console.error(label, context);
  } else {
    console.warn(label, context);
  }
}

// ui[impl errors.es.http-json-body]
export function formatApiError(
  payload: ApiErrorPayload | null | undefined,
  fallback: FallbackKey = "unknown",
  status?: number,
): string {
  if (!payload) {
    return status ? formatHttpStatusError(status, fallback) : FALLBACK_ES[fallback];
  }
  return formatErrorCode(payload, fallback, status);
}

export function formatRawResponseError(
  text: string | undefined,
  response: Response,
  fallback: FallbackKey = "unknown",
): string {
  const trimmed = text?.trim() ?? "";
  if (!trimmed) {
    const userMessage = response.ok
      ? `${fallback === "unknown" || fallback === "network" ? "" : `${FALLBACK_ES[fallback]} `}El servidor devolvió una respuesta vacía.`
      : formatHttpStatusError(response.status, fallback);
    logClientError({
      operation: fallback,
      url: response.url,
      status: response.status,
      statusText: response.statusText,
      userMessage,
    });
    return userMessage;
  }

  try {
    const parsed = JSON.parse(trimmed) as ApiErrorPayload;
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      const userMessage = formatApiError(parsed, fallback, response.status);
      logClientError({
        operation: fallback,
        url: response.url,
        status: response.status,
        statusText: response.statusText,
        code: parsed.code ?? parsed.type,
        params: parsed.params,
        date: parsed.date,
        serverError: parsed.err ?? parsed.msg ?? parsed.error ?? parsed.message,
        userMessage,
        payload: parsed,
      });
      return userMessage;
    }
  } catch {
    // Non-JSON response body (e.g., proxy HTML or plain-text rejection)
  }

  const userMessage =
    tryTranslateRawDetail(trimmed) ?? formatHttpStatusError(response.status, fallback);
  logClientError({
    operation: fallback,
    url: response.url,
    status: response.status,
    statusText: response.statusText,
    serverError: trimmed,
    userMessage,
  });
  return userMessage;
}

export async function readResponseError(
  response: Response,
  fallback: FallbackKey = "unknown",
): Promise<string> {
  if (response.bodyUsed) {
    return formatRawResponseError(undefined, response, fallback);
  }
  try {
    const text = await response.text();
    return formatRawResponseError(text, response, fallback);
  } catch (err) {
    const userMessage = formatHttpStatusError(response.status, fallback);
    logClientError({
      operation: fallback,
      url: response.url,
      status: response.status,
      statusText: response.statusText,
      userMessage,
      rawError: err,
    });
    return userMessage;
  }
}

// ui[impl errors.es.network-type-error]
export function formatThrownError(err: unknown, fallback: FallbackKey = "unknown"): string {
  let userMessage: string;
  if (err instanceof TypeError) {
    userMessage = FALLBACK_ES.network;
  } else if (err instanceof SyntaxError) {
    userMessage = invalidServerJsonMessage(fallback);
  } else if (
    typeof DOMException !== "undefined" &&
    err instanceof DOMException &&
    err.name === "TimeoutError"
  ) {
    userMessage = timeoutMessage(fallback);
  } else if (err instanceof Error) {
    if (/failed to fetch|networkerror|load failed|network request failed/i.test(err.message)) {
      userMessage = FALLBACK_ES.network;
    } else if (isJsonParseErrorMessage(err.message)) {
      userMessage = invalidServerJsonMessage(fallback);
    } else {
      userMessage = tryTranslateRawDetail(err.message) ?? FALLBACK_ES[fallback];
    }
  } else {
    userMessage = FALLBACK_ES[fallback];
  }
  logClientError({
    operation: fallback,
    userMessage,
    rawError: err,
  });
  return userMessage;
}
