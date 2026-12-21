import { formatApiError } from "./errors/format";
import type { ServerError } from "./types";

export function getBgColor(strategy: string) {
  switch (strategy) {
    case "Fts":
      return "fts";
    case "ReciprocalRankFusion":
      return "reciprocal-rank-fusion";
    case "Semantic":
      return "semantic";
    default:
      return "";
  }
}

export function renderSearchError(error: ServerError): string {
  return formatApiError(error, "search");
}
