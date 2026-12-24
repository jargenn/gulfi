use crate::types::SearchStrategy;
use serde::Serialize;
use time::{
    Date, Month, PrimitiveDateTime, Time, format_description::FormatItem,
    macros::format_description,
};

const SQLITE_TS_FORMAT: &[FormatItem<'_>] =
    format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");
const DISPLAY_TS_FORMAT: &[FormatItem<'_>] =
    format_description!("[month repr:short] [day], [year] [hour]:[minute]");

#[must_use]
pub fn parse_sqlite_timestamp(raw: &str) -> PrimitiveDateTime {
    PrimitiveDateTime::parse(raw, SQLITE_TS_FORMAT).unwrap_or_else(|_| {
        PrimitiveDateTime::new(
            Date::from_calendar_date(1970, Month::January, 1).expect("valid epoch date"),
            Time::MIDNIGHT,
        )
    })
}

#[must_use]
pub fn format_display_timestamp(dt: PrimitiveDateTime) -> String {
    dt.format(DISPLAY_TS_FORMAT).unwrap_or_default()
}

#[derive(Serialize, Debug, Clone, utoipa::ToSchema)]
pub struct HistorialParams {
    filters: Option<String>,
    strategy: SearchStrategy,
    peso_fts: f32,
    peso_semantic: f32,
    neighbors: u64,
    fecha: String,
}

impl HistorialParams {
    #[must_use]
    pub fn new(
        filters: Option<String>,
        strategy: SearchStrategy,
        peso_fts: f32,
        peso_semantic: f32,
        neighbors: u64,
        fecha: PrimitiveDateTime,
    ) -> Self {
        Self {
            filters,
            strategy,
            peso_fts,
            peso_semantic,
            neighbors,
            fecha: format_display_timestamp(fecha),
        }
    }
}

#[derive(Serialize, Debug, Clone, utoipa::ToSchema)]
pub struct HistorialFullView {
    id: u64,
    query: String,
    doc: String,
    #[serde(flatten)]
    params: HistorialParams,
}

impl HistorialFullView {
    #[must_use]
    pub fn new(id: u64, query: String, doc: String, params: HistorialParams) -> Self {
        Self { id, query, doc, params }
    }
}

#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct HistorialView {
    pub id: u64,
    pub query: String,
}

impl HistorialView {
    #[must_use]
    pub fn new(id: u64, query: String) -> Self {
        Self { id, query }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_valid_sqlite_timestamp() {
        let dt = parse_sqlite_timestamp("2026-12-20 20:43:15");
        assert_eq!(format_display_timestamp(dt), "Dec 20, 2026 20:43");
    }

    #[test]
    fn invalid_sqlite_timestamp_falls_back_to_epoch() {
        let dt = parse_sqlite_timestamp("not-a-date");
        assert_eq!(format_display_timestamp(dt), "Jan 01, 1970 00:00");
    }
}
