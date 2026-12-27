export type FallbackKey =
  | "fetch_documents"
  | "delete_document"
  | "fetch_favorites"
  | "delete_favorite"
  | "save_favorite"
  | "fetch_history"
  | "delete_history"
  | "fetch_config"
  | "save_config"
  | "reset_config"
  | "preview_files"
  | "ingest_dataset"
  | "search"
  | "network"
  | "unknown";

export const FALLBACK_ES: Record<FallbackKey, string> = {
  fetch_documents: "No se pudieron cargar los datasets.",
  delete_document: "No se pudo eliminar el dataset.",
  fetch_favorites: "No se pudieron cargar los favoritos.",
  delete_favorite: "No se pudo eliminar el favorito.",
  save_favorite: "No se pudo guardar el favorito.",
  fetch_history: "No se pudo cargar el historial.",
  delete_history: "No se pudo eliminar el elemento del historial.",
  fetch_config: "No se pudo obtener la configuración.",
  save_config: "No se pudo guardar la configuración.",
  reset_config: "No se pudo restaurar la configuración por defecto.",
  preview_files: "No se pudieron analizar los archivos.",
  ingest_dataset: "No se pudo cargar el dataset.",
  search: "Ocurrió un error al realizar la búsqueda.",
  network: "No se pudo conectar con el servidor.",
  unknown: "Ocurrió un error inesperado. Intentalo más tarde.",
};

export interface ApiErrorPayload {
  code?: string;
  type?: string;
  params?: Record<string, unknown>;
  err?: string;
  msg?: string;
  error?: string;
  message?: string;
  valid_fields?: string[];
  invalid_fields?: string[];
  token?: string;
}

// ui[impl errors.es.csv-utf8-location]
export function translateRawDetail(raw: string): string {
  const text = raw.replace(/^HttpError:\s*/i, "").trim();
  if (!text) return "";

  // CSV UTF-8 encoding error
  const csvUtf8 = text.match(
    /^CSV error in '([^']+)' \(delimiter ([^)]+)\)(?: at line (\d+), record (\d+) \(byte (\d+)\))?: invalid UTF-8 in column (\d+) \(byte offset (\d+)\)/i,
  );
  if (csvUtf8) {
    const [, file, delim, line, record, byte, col, offset] = csvUtf8;
    const loc = line ? ` en la línea ${line}, registro ${record} (byte ${byte})` : "";
    return `Error de CSV en '${file}' (delimitador ${delim})${loc}: UTF-8 inválido en la columna ${col} (byte ${offset}). El archivo puede estar codificado en Latin-1/Windows-1252 en lugar de UTF-8.`;
  }

  // CSV unequal column count
  const csvCols = text.match(
    /^CSV error in '([^']+)' \(delimiter ([^)]+)\)(?: at line (\d+), record (\d+) \(byte (\d+)\))?: expected (\d+) columns but found (\d+)/i,
  );
  if (csvCols) {
    const [, file, delim, line, record, byte, expected, found] = csvCols;
    const loc = line ? ` en la línea ${line}, registro ${record} (byte ${byte})` : "";
    return `Error de CSV en '${file}' (delimitador ${delim})${loc}: se esperaban ${expected} columnas pero se encontraron ${found} (revisá comillas sin cerrar o el delimitador).`;
  }

  // Generic CSV error
  const csvGeneric = text.match(
    /^CSV error in '([^']+)' \(delimiter ([^)]+)\)(?: at line (\d+), record (\d+) \(byte (\d+)\))?: (.+)$/i,
  );
  if (csvGeneric) {
    const [, file, delim, line, record, byte, detail] = csvGeneric;
    const loc = line ? ` en la línea ${line}, registro ${record} (byte ${byte})` : "";
    return `Error de CSV en '${file}' (delimitador ${delim})${loc}: ${detail}`;
  }

  // JSON parse error
  const jsonErr = text.match(/Failed to parse JSON input '([^']+)' at '([^']*)': (.+)$/i);
  if (jsonErr) {
    const [, file, path, detail] = jsonErr;
    const at = path ? ` en '${path}'` : "";
    return `Error al leer el JSON '${file}'${at}: ${detail}`;
  }

  if (/At least one 'file' part/i.test(text)) {
    return "Debés seleccionar al menos un archivo (.csv, .tsv, .json, .jsonl o .ndjson).";
  }
  if (/At least one column must be specified in '(?:search_fields|embed_cols)'/i.test(text)) {
    return "Debés elegir al menos una columna para embeber.";
  }
  if (/Could not determine file type for '([^']+)'/i.test(text)) {
    const m = text.match(/Could not determine file type for '([^']+)'/i);
    return `No se pudo detectar el tipo de archivo para '${m?.[1] ?? ""}' (se esperaba .csv, .tsv, .json, .jsonl o .ndjson).`;
  }
  if (/UNIQUE constraint failed/i.test(text)) {
    return "Hay valores duplicados en una columna marcada como única.";
  }
  if (/Embedding generation failed/i.test(text)) {
    return "No se pudieron generar los embeddings. Revisá la configuración del proveedor en Configuración.";
  }
  if (/Document '?([^']+)'? (?:doesn't exist|not found)/i.test(text)) {
    const m = text.match(/Document '?([^']+)'? (?:doesn't exist|not found)/i);
    return `El dataset '${m?.[1] ?? ""}' no existe.`;
  }
  if (/JSON files that start as a list|JSON root must be/i.test(text)) {
    return "El formato del archivo JSON no es válido para cargar.";
  }

  return text;
}

export function formatErrorCode(
  payload: ApiErrorPayload,
  fallback: FallbackKey = "unknown",
): string {
  const raw = payload.err ?? payload.msg ?? payload.error ?? payload.message ?? "";
  const code = payload.code ?? payload.type;
  const params = payload.params ?? {};

  switch (code) {
    case "missing_document":
      return raw ? translateRawDetail(raw) : "El dataset seleccionado no existe.";

    // ui[impl errors.es.invalid-fields]
    case "invalid_fields": {
      const invalid = (params.invalid_fields ?? payload.invalid_fields ?? []) as string[];
      const valid = (params.valid_fields ?? payload.valid_fields ?? []) as string[];
      if (invalid.length > 0 && valid.length > 0) {
        return `Campos inválidos: [${invalid.join(", ")}]. Campos válidos: [${valid.join(", ")}].`;
      }
      return "La consulta incluye campos que no existen en este dataset.";
    }

    case "invalid_token": {
      const token = (params.token ?? payload.token) as string | undefined;
      return token
        ? `Token inválido en la consulta: '${token}'.`
        : "Hay un token inválido en la consulta.";
    }

    case "missing_query":
    case "empty_input":
      return "Ingresá un término de búsqueda.";

    case "missing_value": {
      const token = (params.token ?? payload.token) as string | undefined;
      return token
        ? `Falta el valor después de '${token}' en la consulta.`
        : "Falta un valor en el filtro de búsqueda.";
    }

    case "missing_key": {
      const token = (params.token ?? payload.token) as string | undefined;
      return token
        ? `Falta el nombre del campo antes de '${token}' en la consulta.`
        : "Falta el nombre de la columna en el filtro de búsqueda.";
    }

    case "embedding_error":
      return "No se pudieron generar los embeddings. Revisá el proveedor en Configuración.";

    case "auth_error":
      return "Error de autenticación.";

    case "invalid_input":
      return raw ? translateRawDetail(raw) : FALLBACK_ES[fallback];

    case "internal_error":
      return raw ? translateRawDetail(raw) : "Error interno del servidor. Intentalo más tarde.";

    default:
      return raw ? translateRawDetail(raw) : FALLBACK_ES[fallback];
  }
}
