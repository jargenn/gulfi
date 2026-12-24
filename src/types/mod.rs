pub mod embedding_events;

use eyre::Report;
use rusqlite::{
    ToSql,
    types::{Assign, FromSql, FromSqlError, ValueRef},
};
use thiserror::Error;

#[derive(
    serde::Serialize,
    serde::Deserialize,
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    utoipa::ToSchema,
)]
pub enum SearchStrategy {
    #[default]
    Fts,
    ReciprocalRankFusion,
}

impl SearchStrategy {
    /// Returns `true` when this strategy requires generating a query embedding vector.
    #[must_use]
    pub const fn requires_embedding(self) -> bool {
        match self {
            Self::Fts => false,
            Self::ReciprocalRankFusion => true,
        }
    }
}

impl std::fmt::Display for SearchStrategy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SearchStrategy::Fts => write!(f, "Fts"),
            SearchStrategy::ReciprocalRankFusion => write!(f, "ReciprocalRankFusion"),
        }
    }
}

impl TryFrom<String> for SearchStrategy {
    type Error = Report;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.to_lowercase().as_str() {
            "fts" => Ok(Self::Fts),
            "rrf" => Ok(Self::ReciprocalRankFusion),
            other => Err(SearchStrategyError::UnsupportedSearchStrategy(other.to_owned()).into()),
        }
    }
}

impl ToSql for SearchStrategy {
    fn to_sql(&self, a: Assign<'_>) -> rusqlite::Result<()> {
        let value = match self {
            SearchStrategy::Fts => "Fts",
            SearchStrategy::ReciprocalRankFusion => "ReciprocalRankFusion",
        };
        value.to_sql(a)
    }
}

impl FromSql for SearchStrategy {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        match value {
            ValueRef::Text(text) => match text {
                b"Fts" => Ok(SearchStrategy::Fts),
                b"ReciprocalRankFusion" => Ok(SearchStrategy::ReciprocalRankFusion),
                _ => Err(FromSqlError::InvalidType),
            },
            _ => Err(FromSqlError::InvalidType),
        }
    }
}

#[derive(Debug, Error)]
enum SearchStrategyError {
    #[error("'{0}' No es una estrategia de búsqueda soportada, usa 'fts' o 'rrf'")]
    UnsupportedSearchStrategy(String),
}
