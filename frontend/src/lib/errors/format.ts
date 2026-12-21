import {
  type ApiErrorPayload,
  FALLBACK_ES,
  type FallbackKey,
  formatErrorCode,
  translateRawDetail,
} from "./es";

export { type ApiErrorPayload, type FallbackKey };

// ui[impl errors.es.http-json-body]
export function formatApiError(
  payload: ApiErrorPayload | null | undefined,
  fallback: FallbackKey = "unknown",
): string {
  if (!payload) return FALLBACK_ES[fallback];
  return formatErrorCode(payload, fallback);
}

export async function readResponseError(
  response: Response,
  fallback: FallbackKey = "unknown",
): Promise<string> {
  try {
    const text = await response.text();
    if (!text) {
      return `${FALLBACK_ES[fallback]} (HTTP ${response.status})`;
    }
    try {
      const parsed = JSON.parse(text) as ApiErrorPayload;
      return formatApiError(parsed, fallback);
    } catch {
      return translateRawDetail(text) || FALLBACK_ES[fallback];
    }
  } catch {
    return `${FALLBACK_ES[fallback]} (HTTP ${response.status})`;
  }
}

// ui[impl errors.es.network-type-error]
export function formatThrownError(err: unknown, fallback: FallbackKey = "unknown"): string {
  if (err instanceof TypeError) {
    return FALLBACK_ES.network;
  }
  if (err instanceof Error) {
    if (/failed to fetch|networkerror|load failed/i.test(err.message)) {
      return FALLBACK_ES.network;
    }
    return translateRawDetail(err.message) || FALLBACK_ES[fallback];
  }
  return FALLBACK_ES[fallback];
}
