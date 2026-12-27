import createClient from "openapi-fetch";
import type { ApiErrorPayload, FallbackKey } from "../errors/es";
import { formatApiError, readResponseError } from "../errors/format";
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
  if (error && typeof error === "object") {
    return formatApiError(error as ApiErrorPayload, fallback);
  }
  return readResponseError(response, fallback);
}
