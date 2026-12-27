import { describe, expect, it } from "vite-plus/test";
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
});
