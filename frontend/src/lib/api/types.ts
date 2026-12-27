import type { components, paths } from "./schema";

type Schemas = components["schemas"];

export type ApiErrorResponse = Schemas["ApiErrorResponse"];
export type AuthStatus = Schemas["AuthStatusResponse"];
export type LoginRequest = Schemas["LoginRequest"];

export type SearchStrategy = Schemas["SearchStrategy"];
export type SearchResult = Schemas["SearchResult"];
export type SearchQueryParams = paths["/api/search"]["get"]["parameters"]["query"];

export type Field = Schemas["Field"];
export type Document = Schemas["Document"];
export type DocumentSummary = Schemas["DocumentSummary"];

export type History = Schemas["HistorialFullView"];
export type HistorySummaryItem = Schemas["HistorialView"];

export type FavoriteItem = Schemas["Resultados"];
export type FavoriteSearchDetail = Schemas["FavoriteSearchDetail"];
export type SearchSource = Schemas["Busquedas"];

export type RuntimeConfig = Schemas["RuntimeConfig"];
export type UpdateConfigPayload = Schemas["UpdateConfigRequest"];
export type UpdateConfigResponse = Schemas["UpdateConfigResponse"];

export type ColumnType = Schemas["ColumnType"];
export type ColumnProfile = Schemas["ColumnProfile"];
export type SchemaProfile = Schemas["SchemaProfile"];
export type FileSchemaPreview = Schemas["FileSchemaPreview"];
export type IngestPreview = Schemas["IngestPreview"];
export type IngestStrategy = Schemas["IngestStrategy"];
export type SyncStatistics = Schemas["SyncStatistics"];
export type IngestReport = Schemas["IngestReport"];
export type IngestStreamEvent = Schemas["IngestStreamEvent"];
