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
  date?: string;
  valid_fields?: string[];
  invalid_fields?: string[];
  token?: string;
}

function contextPrefix(fallback: FallbackKey): string {
  if (fallback === "unknown" || fallback === "network") return "";
  return `${FALLBACK_ES[fallback]} `;
}

export function formatHttpStatusError(status: number, fallback: FallbackKey = "unknown"): string {
  const prefix = contextPrefix(fallback);
  switch (status) {
    case 401:
      return "Sesión expirada o sin autorización. Iniciá sesión de nuevo.";
    case 403:
      return "No tenés permisos para realizar esta acción.";
    case 404:
      return `${prefix}El recurso solicitado no existe.`;
    case 408:
      return `${prefix}La solicitud tardó demasiado (tiempo de espera agotado).`;
    case 413:
      return `${prefix}El archivo o solicitud supera el tamaño máximo permitido.`;
    case 415:
      return `${prefix}El formato de la solicitud no es compatible.`;
    case 422:
      return `${prefix}Los datos enviados no son válidos.`;
    case 429:
      return "Demasiadas solicitudes. Esperá unos segundos e intentalo de nuevo.";
    case 500:
      return `${prefix}Error interno del servidor. Intentalo más tarde.`;
    case 502:
    case 503:
    case 504:
      return `${prefix}El servidor no está disponible en este momento. Intentalo más tarde.`;
    default:
      return status > 0 ? `${FALLBACK_ES[fallback]} (HTTP ${status})` : FALLBACK_ES[fallback];
  }
}

// ui[impl errors.es.csv-utf8-location]
export function tryTranslateRawDetail(raw: string): string | null {
  const text = raw.replace(/^HttpError:\s*/i, "").trim();
  if (!text) return null;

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

  return null;
}

export function translateRawDetail(raw: string, fallback: FallbackKey = "unknown"): string {
  return tryTranslateRawDetail(raw) ?? FALLBACK_ES[fallback];
}

export function formatErrorCode(
  payload: ApiErrorPayload,
  fallback: FallbackKey = "unknown",
  status?: number,
): string {
  const raw = payload.err ?? payload.msg ?? payload.error ?? payload.message ?? "";
  const code = payload.code ?? payload.type;
  const params = payload.params ?? {};
  const prefix = contextPrefix(fallback);

  switch (code) {
    case "missing_document":
      return (raw && tryTranslateRawDetail(raw)) || "El dataset seleccionado no existe.";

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

    case "json_object_instead_of_array": {
      const file = typeof params.file === "string" ? params.file : undefined;
      return file
        ? `El archivo JSON '${file}' comienza con un objeto ({...}) en lugar de un array ([{...}]). Envolvé los registros en un array JSON o usá formato .jsonl (un objeto por línea).`
        : "El archivo JSON comienza con un objeto ({...}) en lugar de un array ([{...}]). Envolvé los registros en un array JSON o usá formato .jsonl.";
    }

    case "json_expected_array_of_objects": {
      const file = typeof params.file === "string" ? params.file : undefined;
      return file
        ? `El archivo JSON '${file}' debe contener un array de objetos (por ejemplo: [{"campo": "valor"}]).`
        : 'El archivo JSON debe contener un array de objetos (por ejemplo: [{"campo": "valor"}]).';
    }

    case "json_parse_error": {
      const file = typeof params.file === "string" ? params.file : undefined;
      const path = typeof params.path === "string" && params.path !== "." ? params.path : undefined;
      const line = typeof params.line === "number" && params.line > 0 ? params.line : undefined;
      const column =
        typeof params.column === "number" && params.column > 0 ? params.column : undefined;
      const filePart = file ? ` '${file}'` : "";
      const pathPart = path ? ` en '${path}'` : "";
      const locPart = line ? ` (línea ${line}${column ? `, columna ${column}` : ""})` : "";
      return `Error de sintaxis en el archivo JSON${filePart}${pathPart}${locPart}: revisá que el JSON esté bien formado.`;
    }

    case "jsonl_parse_error": {
      const file = typeof params.file === "string" ? params.file : undefined;
      const line = typeof params.line === "number" && params.line > 0 ? params.line : undefined;
      const path = typeof params.path === "string" && params.path !== "." ? params.path : undefined;
      const column =
        typeof params.column === "number" && params.column > 0 ? params.column : undefined;
      const filePart = file ? ` '${file}'` : "";
      const linePart = line ? ` en la línea ${line}` : "";
      const pathPart = path ? ` en '${path}'` : "";
      const colPart = column ? ` (columna ${column})` : "";
      return `Error de sintaxis en el JSONL${filePart}${linePart}${pathPart}${colPart}: revisá que cada línea sea un objeto JSON válido.`;
    }

    case "jsonl_expected_object": {
      const file = typeof params.file === "string" ? params.file : undefined;
      const line = typeof params.line === "number" && params.line > 0 ? params.line : undefined;
      const linePart = line ? `La línea ${line}` : "Cada línea";
      const filePart = file ? ` del archivo JSONL '${file}'` : " del archivo JSONL";
      return `${linePart}${filePart} debe ser un objeto JSON (por ejemplo: {"campo": "valor"}).`;
    }

    case "invalid_json": {
      const path = typeof params.path === "string" && params.path !== "." ? params.path : undefined;
      const pathPart = path ? ` (campo '${path}')` : "";
      return `${prefix}Los datos enviados no tienen un formato JSON válido${pathPart}.`;
    }

    case "rate_limited":
      return "Demasiadas solicitudes. Esperá unos segundos e intentalo de nuevo.";

    case "request_timeout":
      return `${prefix}La solicitud tardó demasiado (tiempo de espera agotado).`;

    case "payload_too_large":
      return `${prefix}El archivo o solicitud supera el tamaño máximo permitido.`;

    case "service_unavailable":
      return fallback === "ingest_dataset"
        ? "Hay otra carga en curso. Esperá a que termine e intentalo de nuevo."
        : `${prefix}El servicio no está disponible en este momento. Intentalo más tarde.`;

    case "embedding_error":
      return "No se pudieron generar los embeddings. Revisá la configuración del proveedor en Configuración.";

    case "auth_error":
      return "Error de autenticación.";

    case "duplicate_favorite": {
      const name = (params.raw_name ?? params.nombre) as string | undefined;
      return name
        ? `Ya existe un favorito llamado '${name}' en este dataset. Elegí otro nombre.`
        : "Ya existe un favorito con ese nombre en este dataset. Elegí otro nombre.";
    }

    case "invalid_input":
      return (
        (raw && tryTranslateRawDetail(raw)) ||
        (status ? formatHttpStatusError(status, fallback) : FALLBACK_ES[fallback])
      );

    case "internal_error":
      return `${prefix}Error interno del servidor. Intentalo más tarde.`;

    default:
      return (
        (raw && tryTranslateRawDetail(raw)) ||
        (status ? formatHttpStatusError(status, fallback) : FALLBACK_ES[fallback])
      );
  }
}
