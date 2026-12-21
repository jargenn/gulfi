# Localized Error Formatting

This chapter specifies how the web UI translates backend HTTP, CSV, and browser
network errors into user-friendly Spanish messages.

## Structured & Protocol Errors

ui[errors.es.invalid-fields]
The Spanish error formatter MUST format structured `invalid_fields` validation
payloads into localized Spanish messages.

ui[errors.es.csv-utf8-location]
The Spanish error formatter MUST translate CSV UTF-8 location errors while
preserving the filename, line number, and column number.

ui[errors.es.http-json-body]
When formatting `HttpError` instances containing `{ code, err }` JSON payloads,
the formatter MUST extract and translate the error message without leaking raw
JSON to the user.

ui[errors.es.network-type-error]
Browser network `TypeError` failures MUST be translated into a localized
Spanish connectivity error message.
