import type {
	BadRequestError,
	ParsingGenericError,
	ParsingInvalidTokenError,
	ServerError,
} from "./types";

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
	if ("type" in error && error.type === "invalid_token") {
		const e = error as ParsingInvalidTokenError;
		return `${e.err}`;
	}

	if ("type" in error && error.type === "parsing_error") {
		const e = error as ParsingGenericError;
		return `${e.err}`;
	}

	if ("type" in error && error.type === "invalid_fields") {
		const e = error as BadRequestError;
		return `${e.err} Campos inválidos: [${e.invalid_fields.join(", ")}]. Campos válidos: [${e.valid_fields.join(", ")}]`;
	}

	return error.err || "Error interno del servidor. Intentalo más tarde.";
}
