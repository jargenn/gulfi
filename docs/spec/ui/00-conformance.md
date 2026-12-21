# The Gulfi Web UI Specification

## Foreword

This specification defines the normative behavior of the **Gulfi Web UI**
(`frontend/`), structured around pure The Elm Architecture (TEA) state
machines, declarative effects, and Spanish user-facing error formatting.
The backend engine and HTTP API are specified separately in the **Gulfi Core
Specification** (`docs/spec/gulfi/`).

## Conventions

The key words **MUST**, **MUST NOT**, **REQUIRED**, **SHALL**, **SHALL NOT**,
**SHOULD**, **SHOULD NOT**, **RECOMMENDED**, **MAY**, and **OPTIONAL** in this
specification are to be interpreted as described in RFC 2119.

Requirements are identified by `ui[...]` markers.

## TEA Runtime

ui[tea.runtime.lifecycle]
The TEA runtime MUST execute initial commands returned by `init`, apply pure
state updates and subsequent commands on `dispatch`, and invoke cleanup
callbacks when `destroy` is called.
