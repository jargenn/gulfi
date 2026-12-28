import createClient from "openapi-fetch";
import type { ApiErrorPayload, FallbackKey } from "../errors/es";
import {
  formatApiError,
  formatRawResponseError,
  logClientError,
  readResponseError,
} from "../errors/format";
import type { paths } from "./schema";

export function createApiClient(baseUrl = import.meta.env.VITE_API_URL ?? "") {
  return createClient<paths>({
    baseUrl,
    credentials: "same-origin",
  });
}

export const api = createApiClient();

export async function formatFetchError(
  error: unknown,
  response: Response,
  fallback: FallbackKey,
): Promise<string> {
  if (error && typeof error === "object" && !Array.isArray(error)) {
    const payload = error as ApiErrorPayload;
    const userMessage = formatApiError(payload, fallback, response.status);
    logClientError({
      operation: fallback,
      url: response.url,
      status: response.status,
      statusText: response.statusText,
      code: payload.code ?? payload.type,
      params: payload.params,
      date: payload.date,
      serverError: payload.err ?? payload.msg ?? payload.error ?? payload.message,
      userMessage,
      payload,
    });
    return userMessage;
  }
  if (typeof error === "string") {
    return formatRawResponseError(error, response, fallback);
  }
  if (response.bodyUsed) {
    return formatRawResponseError(undefined, response, fallback);
  }
  return readResponseError(response, fallback);
}
