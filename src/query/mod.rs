use std::{collections::BTreeMap, fmt::Display};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FilterOp {
    Contains,
    Eq,
    Neq,
    Gt,
    Gte,
    Lt,
    Lte,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Filter {
    pub field: String,
    pub op: FilterOp,
    pub value: String,
}

impl From<Filter> for (String, Constraint) {
    fn from(filter: Filter) -> Self {
        let constraint = match filter.op {
            FilterOp::Contains => Constraint::Contains(filter.value),
            FilterOp::Eq => Constraint::Exact(filter.value),
            FilterOp::Neq => Constraint::NotEqual(filter.value),
            FilterOp::Gt => Constraint::GreaterThan(filter.value),
            FilterOp::Gte => Constraint::GreaterThanOrEqual(filter.value),
            FilterOp::Lt => Constraint::LesserThan(filter.value),
            FilterOp::Lte => Constraint::LesserThanOrEqual(filter.value),
        };
        (filter.field, constraint)
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Constraint {
    Contains(String),
    Exact(String),
    NotEqual(String),
    GreaterThan(String),
    GreaterThanOrEqual(String),
    LesserThan(String),
    LesserThanOrEqual(String),
}

impl Constraint {
    pub fn value(&self) -> &str {
        match self {
            Constraint::Contains(v)
            | Constraint::Exact(v)
            | Constraint::NotEqual(v)
            | Constraint::GreaterThan(v)
            | Constraint::GreaterThanOrEqual(v)
            | Constraint::LesserThan(v)
            | Constraint::LesserThanOrEqual(v) => v,
        }
    }
}

impl Display for Constraint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Constraint::Contains(str) => write!(f, ": {str}"),
            Constraint::Exact(str) => write!(f, "= {str}"),
            Constraint::NotEqual(str) => write!(f, "!= {str}"),
            Constraint::GreaterThan(str) => write!(f, "> {str}"),
            Constraint::GreaterThanOrEqual(str) => write!(f, ">= {str}"),
            Constraint::LesserThan(str) => write!(f, "< {str}"),
            Constraint::LesserThanOrEqual(str) => write!(f, "<= {str}"),
        }
    }
}

#[derive(Error, Debug)]
pub enum ParsingError {
    #[error("Search doesn't have 'query' key.")]
    MissingQuery,
    #[error("Search is empty.")]
    EmptyInput,
    #[error("No value after '{0}'")]
    MissingValue(char),
    #[error("No value before '{0}'")]
    MissingKey(char),
    #[error("Invalid token: '{0}'")]
    InvalidToken(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub query: String,
    pub constraints: Option<BTreeMap<String, Vec<Constraint>>>,
}

impl Query {
    // gulfi[impl query.dsl.parse-operators]
    // gulfi[impl query.dsl.reject-malformed]
    pub fn parse(input: &str) -> Result<Self, ParsingError> {
        let input_clean = clean_html(input.to_owned());

        if input_clean.trim().is_empty() {
            return Err(ParsingError::EmptyInput);
        }

        if input_clean.chars().any(char::is_control) {
            return Err(ParsingError::InvalidToken(input_clean));
        }

        let input = input_clean.trim();

        let (query_part, constraints_part) = Self::split_query_and_constraints(input)?;

        let constraints = if let Some(constraints_str) = constraints_part {
            let parsed_constraints = Self::parse_constraints(constraints_str)?;
            if parsed_constraints.is_empty() { None } else { Some(parsed_constraints) }
        } else {
            None
        };

        Ok(Self { query: query_part, constraints })
    }

    // gulfi[impl query.dsl.structured-filters]
    pub fn from_raw(query: impl Into<String>, filters: Vec<Filter>) -> Result<Self, ParsingError> {
        let cleaned = clean_html(query.into());
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            return Err(ParsingError::EmptyInput);
        }
        if trimmed.chars().any(char::is_control) {
            return Err(ParsingError::InvalidToken(trimmed.to_owned()));
        }

        let mut map: BTreeMap<String, Vec<Constraint>> = BTreeMap::new();
        for filter in filters {
            let field = filter.field.trim().to_owned();
            let value = filter.value.trim().to_owned();
            if field.is_empty() {
                return Err(ParsingError::MissingKey(':'));
            }
            if value.is_empty() {
                return Err(ParsingError::MissingValue(':'));
            }
            let (k, c) = (Filter { field, op: filter.op, value }).into();
            map.entry(k).or_default().push(c);
        }

        Ok(Self {
            query: trimmed.to_owned(),
            constraints: if map.is_empty() { None } else { Some(map) },
        })
    }

    pub fn merge_filters(&mut self, filters: Vec<Filter>) -> Result<(), ParsingError> {
        if filters.is_empty() {
            return Ok(());
        }
        let map = self.constraints.get_or_insert_with(BTreeMap::new);
        for filter in filters {
            let field = filter.field.trim().to_owned();
            let value = filter.value.trim().to_owned();
            if field.is_empty() {
                return Err(ParsingError::MissingKey(':'));
            }
            if value.is_empty() {
                return Err(ParsingError::MissingValue(':'));
            }
            let (k, c) = (Filter { field, op: filter.op, value }).into();
            map.entry(k).or_default().push(c);
        }
        Ok(())
    }

    pub fn merge_constraint_exprs(&mut self, exprs: &[String]) -> Result<(), ParsingError> {
        for expr in exprs {
            let cleaned = clean_html(expr.clone());
            if cleaned.trim().is_empty() {
                continue;
            }
            if cleaned.chars().any(char::is_control) {
                return Err(ParsingError::InvalidToken(cleaned));
            }
            let parsed = Self::parse_constraints(cleaned.trim())?;
            let map = self.constraints.get_or_insert_with(BTreeMap::new);
            for (k, vals) in parsed {
                map.entry(k).or_default().extend(vals);
            }
        }
        Ok(())
    }

    fn split_query_and_constraints(input: &str) -> Result<(String, Option<&str>), ParsingError> {
        if let Some(comma_idx) = find_unquoted_comma(input) {
            let left = &input[..comma_idx];
            let right = &input[comma_idx + 1..];
            let query = Self::extract_query_value(left)?;
            Ok((query, Some(right)))
        } else {
            let query = Self::extract_query_value(input)
                .unwrap_or_else(|_| strip_outer_quotes(input).to_owned());
            Ok((query, None))
        }
    }

    fn extract_query_value(input: &str) -> Result<String, ParsingError> {
        match input.trim().split_once(':') {
            Some(("query", value)) => {
                let trimmed = strip_outer_quotes(value.trim());
                if trimmed.is_empty() {
                    Err(ParsingError::MissingQuery)
                } else {
                    Ok(trimmed.to_owned())
                }
            }
            _ => Err(ParsingError::MissingQuery),
        }
    }

    fn parse_constraints(
        constraints_str: &str,
    ) -> Result<BTreeMap<String, Vec<Constraint>>, ParsingError> {
        let mut constraints = BTreeMap::new();

        for token in split_unquoted_commas(constraints_str)
            .into_iter()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            let constraint = Self::parse_single_constraint(token)?;
            Self::add_constraint(&mut constraints, constraint);
        }

        Ok(constraints)
    }

    fn parse_single_constraint(token: &str) -> Result<(String, Constraint), ParsingError> {
        // Check two-character operators before single-character operators
        if let Some((key, value)) = token.split_once("!=") {
            return build_pair(key, value, '!', Constraint::NotEqual);
        }
        if let Some((key, value)) = token.split_once(">=") {
            return build_pair(key, value, '>', Constraint::GreaterThanOrEqual);
        }
        if let Some((key, value)) = token.split_once("<=") {
            return build_pair(key, value, '<', Constraint::LesserThanOrEqual);
        }
        if let Some((key, value)) = token.split_once(':') {
            return build_pair(key, value, ':', Constraint::Contains);
        }
        if let Some((key, value)) = token.split_once('=') {
            return build_pair(key, value, '=', Constraint::Exact);
        }
        if let Some((key, value)) = token.split_once('<') {
            return build_pair(key, value, '<', Constraint::LesserThan);
        }
        if let Some((key, value)) = token.split_once('>') {
            return build_pair(key, value, '>', Constraint::GreaterThan);
        }

        Err(ParsingError::InvalidToken(token.to_string()))
    }

    fn add_constraint(
        constraints: &mut BTreeMap<String, Vec<Constraint>>,
        (key, constraint): (String, Constraint),
    ) {
        constraints.entry(key).or_default().push(constraint);
    }
}

fn build_pair(
    raw_key: &str,
    raw_value: &str,
    op_char: char,
    ctor: fn(String) -> Constraint,
) -> Result<(String, Constraint), ParsingError> {
    let key = raw_key.trim();
    let value = strip_outer_quotes(raw_value.trim());

    if key.is_empty() {
        return Err(ParsingError::MissingKey(op_char));
    }
    if value.is_empty() {
        return Err(ParsingError::MissingValue(op_char));
    }

    Ok((key.to_owned(), ctor(value.to_owned())))
}

fn find_unquoted_comma(s: &str) -> Option<usize> {
    let mut in_quotes = false;
    for (idx, ch) in s.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => return Some(idx),
            _ => {}
        }
    }
    None
}

fn split_unquoted_commas(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut in_quotes = false;
    let mut start = 0;

    for (idx, ch) in s.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                parts.push(&s[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

fn strip_outer_quotes(s: &str) -> &str {
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s[1..s.len() - 1].trim()
    } else {
        s
    }
}

#[cfg(test)]
mod tests;

#[inline]
pub fn clean_html(str: String) -> String {
    if ammonia::is_html(&str) { ammonia::clean(&str) } else { str }
}
