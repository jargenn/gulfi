import { describe, expect, it } from "vite-plus/test";
import { formatFetchError } from "../api/client";
import { formatApiError, formatThrownError, readResponseError } from "./format";

describe("Spanish error formatter", () => {
  // ui[verify errors.es.invalid-fields]
  it("formats structured invalid_fields errors in Spanish", () => {
    const msg = formatApiError({
      code: "invalid_fields",
      params: {
        invalid_fields: ["foo"],
        valid_fields: ["city", "bio"],
      },
      err: "You are looking for fields that don't exist in the document.",
    });
    expect(msg).toBe("Campos inválidos: [foo]. Campos válidos: [city, bio].");
  });

  // ui[verify errors.es.csv-utf8-location]
  it("translates CSV UTF-8 location errors with filename, line, and column", () => {
    const msg = formatApiError({
      code: "invalid_input",
      err: "CSV error in 'latin1.csv' (delimiter ',') at line 2, record 1 (byte 10): invalid UTF-8 in column 2 (byte offset 3): the file may be encoded in Latin-1/Windows-1252 instead of UTF-8",
    });
    expect(msg).toContain("Error de CSV en 'latin1.csv'");
    expect(msg).toContain("línea 2");
    expect(msg).toContain("columna 2");
    expect(msg).toContain("Latin-1/Windows-1252");
  });

  // ui[verify errors.es.http-json-body]
  it("reads HttpError JSON responses ({ code, err }) instead of leaking raw JSON", async () => {
    const response = new Response(
      JSON.stringify({
        code: "invalid_input",
        err: "At least one column must be specified in 'search_fields'",
      }),
      { status: 400, headers: { "Content-Type": "application/json" } },
    );
    const msg = await readResponseError(response, "ingest_dataset");
    expect(msg).toBe("Debés elegir al menos una columna para embeber.");
  });

  // ui[verify errors.es.network-type-error]
  it("translates browser network TypeErrors into Spanish", () => {
    expect(formatThrownError(new TypeError("Failed to fetch"), "fetch_config")).toBe(
      "No se pudo conectar con el servidor.",
    );
  });

  it("formats duplicate_favorite 409 errors into user-friendly Spanish", () => {
    const msg = formatApiError(
      {
        code: "duplicate_favorite",
        params: {
          doc: "tnea",
          nombre: "Lautaro_FTS",
          raw_name: "Lautaro FTS",
        },
        err: "A favorite named 'Lautaro_FTS' already exists in dataset 'tnea'.",
      },
      "save_favorite",
    );
    expect(msg).toBe(
      "Ya existe un favorito llamado 'Lautaro FTS' en este dataset. Elegí otro nombre.",
    );
  });

  it("never leaks raw SyntaxError / JSON.parse messages and includes operation context", () => {
    const firefoxErr = new SyntaxError(
      "JSON.parse: unexpected character at line 1 column 1 of the JSON data",
    );
    const msg = formatThrownError(firefoxErr, "fetch_documents");
    expect(msg).toBe(
      "No se pudieron cargar los datasets. El servidor devolvió una respuesta inválida (no se pudo leer el JSON).",
    );
    expect(msg).not.toContain("JSON.parse");

    const chromeErr = new SyntaxError("Unexpected end of JSON input");
    expect(formatThrownError(chromeErr, "search")).toBe(
      "Ocurrió un error al realizar la búsqueda. El servidor devolvió una respuesta inválida (no se pudo leer el JSON).",
    );
  });

  it("falls back to contextual operation message for unrecognized thrown Errors", () => {
    const msg = formatThrownError(new Error("obscure internal browser error"), "save_config");
    expect(msg).toBe("No se pudo guardar la configuración.");
    expect(msg).not.toContain("obscure");
  });

  it("handles already-consumed responses in formatFetchError (e.g. 408 timeout or plain-text proxy error)", async () => {
    const timeoutResp = new Response("", { status: 408, statusText: "Request Timeout" });
    await timeoutResp.text(); // simulate openapi-fetch consuming body
    const timeoutMsg = await formatFetchError(undefined, timeoutResp, "fetch_documents");
    expect(timeoutMsg).toBe(
      "No se pudieron cargar los datasets. La solicitud tardó demasiado (tiempo de espera agotado).",
    );

    const htmlResp = new Response("<html>502 Bad Gateway</html>", { status: 502 });
    const rawBody = await htmlResp.text();
    const proxyMsg = await formatFetchError(rawBody, htmlResp, "search");
    expect(proxyMsg).toBe(
      "Ocurrió un error al realizar la búsqueda. El servidor no está disponible en este momento. Intentalo más tarde.",
    );
    expect(proxyMsg).not.toContain("<html>");
  });

  it("formats structured server JSON/JSONL ingest error codes with params", () => {
    expect(
      formatApiError(
        {
          code: "json_object_instead_of_array",
          params: { file: "datos.json" },
        },
        "preview_files",
      ),
    ).toContain("El archivo JSON 'datos.json' comienza con un objeto");

    expect(
      formatApiError(
        {
          code: "json_parse_error",
          params: { file: "datos.json", path: "[2].title", line: 12, column: 5 },
        },
        "preview_files",
      ),
    ).toBe(
      "Error de sintaxis en el archivo JSON 'datos.json' en '[2].title' (línea 12, columna 5): revisá que el JSON esté bien formado.",
    );

    expect(
      formatApiError(
        {
          code: "jsonl_parse_error",
          params: { file: "notas.jsonl", line: 4, column: 9 },
        },
        "ingest_dataset",
      ),
    ).toBe(
      "Error de sintaxis en el JSONL 'notas.jsonl' en la línea 4 (columna 9): revisá que cada línea sea un objeto JSON válido.",
    );

    expect(
      formatApiError(
        {
          code: "invalid_json",
          params: { path: "application.port" },
        },
        "save_config",
      ),
    ).toBe(
      "No se pudo guardar la configuración. Los datos enviados no tienen un formato JSON válido (campo 'application.port').",
    );
  });

  it("formats internal_error, rate_limited, request_timeout, and embedding_error with context", () => {
    expect(
      formatApiError({ code: "internal_error", err: "Internal server error" }, "save_favorite"),
    ).toBe("No se pudo guardar el favorito. Error interno del servidor. Intentalo más tarde.");

    expect(formatApiError({ code: "rate_limited", err: "Too many requests." }, "search")).toBe(
      "Demasiadas solicitudes. Esperá unos segundos e intentalo de nuevo.",
    );

    expect(formatApiError({ code: "request_timeout" }, "fetch_documents")).toBe(
      "No se pudieron cargar los datasets. La solicitud tardó demasiado (tiempo de espera agotado).",
    );

    expect(formatApiError({ code: "embedding_error" }, "search")).toBe(
      "No se pudieron generar los embeddings. Revisá la configuración del proveedor en Configuración.",
    );
  });
});
