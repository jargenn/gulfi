use std::cmp::Ordering;
use std::collections::BinaryHeap;

use eyre::{Result, WrapErr, bail};
use rusqlite::{Connection, ToSql, types::ValueRef};

use crate::ingest::validate_sql_identifier;

use super::metric::{CosineDistance, DistanceMetric};

/// A single vector similarity match returned by a [`VectorRetriever`].
#[derive(Debug, Clone, PartialEq)]
pub struct VecMatch {
    pub row_id: i64,
    pub rank_number: i64,
    pub distance: f64,
}

/// Parameters for a vector similarity search against a document's embedding table.
pub struct VectorQuery<'a> {
    pub doc_name: &'a str,
    pub embedding: &'a [f32],
    pub k: usize,
    pub filter_where: Option<&'a str>,
    pub filter_params: &'a [(&'a str, &'a dyn ToSql)],
}

/// Retrieves the top-k nearest vector matches for a query.
pub trait VectorRetriever: Send + Sync {
    fn search(&self, conn: &Connection, query: &VectorQuery<'_>) -> Result<Vec<VecMatch>>;
}

/// Brute-force exact scan over `vec_{doc_name}` using any [`DistanceMetric`].
#[derive(Debug, Clone, Copy)]
pub struct ExactScanRetriever<M> {
    metric: M,
}

impl<M> ExactScanRetriever<M> {
    pub const fn new(metric: M) -> Self {
        Self { metric }
    }

    pub const fn metric(&self) -> &M {
        &self.metric
    }
}

impl ExactScanRetriever<CosineDistance> {
    pub const fn cosine() -> Self {
        Self { metric: CosineDistance }
    }
}

impl<M: DistanceMetric> VectorRetriever for ExactScanRetriever<M> {
    fn search(&self, conn: &Connection, query: &VectorQuery<'_>) -> Result<Vec<VecMatch>> {
        search_top_k_with(&self.metric, conn, query)
    }
}

/// Max-heap entry so a `BinaryHeap` of size `k` retains the `k` smallest distances.
#[derive(Debug, Clone, Copy)]
struct HeapItem {
    distance: f64,
    row_id: i64,
}

impl PartialEq for HeapItem {
    fn eq(&self, other: &Self) -> bool {
        self.distance.to_bits() == other.distance.to_bits() && self.row_id == other.row_id
    }
}

impl Eq for HeapItem {}

impl PartialOrd for HeapItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for HeapItem {
    fn cmp(&self, other: &Self) -> Ordering {
        self.distance.total_cmp(&other.distance).then_with(|| self.row_id.cmp(&other.row_id))
    }
}

/// Streams candidate vectors from `vec_{doc_name}` (applying exact SQL pre-filtering when
/// `filter_where` is provided) and returns the top `k` nearest neighbors ordered by ascending
/// distance according to `metric`, with 1-based `rank_number`.
pub fn search_top_k_with<M: DistanceMetric>(
    metric: &M,
    conn: &Connection,
    query: &VectorQuery<'_>,
) -> Result<Vec<VecMatch>> {
    let doc_name = query.doc_name;
    validate_sql_identifier(doc_name)
        .wrap_err_with(|| format!("Invalid document identifier '{doc_name}' for vector search"))?;

    if query.k == 0 || query.embedding.is_empty() {
        return Ok(Vec::new());
    }

    let sql = match query.filter_where {
        Some(where_clause) if !where_clause.trim().is_empty() => format!(
            "SELECT v.row_id, v.vec_input_embedding
             FROM vec_{doc_name} v
             WHERE v.row_id IN (SELECT _gulfi_id FROM {doc_name} WHERE {where_clause})"
        ),
        _ => format!("SELECT row_id, vec_input_embedding FROM vec_{doc_name}"),
    };

    let prepared = metric.prepare(query.embedding);
    let mut stmt = conn
        .prepare_cached(&sql)
        .wrap_err_with(|| format!("Failed to prepare vector search query for 'vec_{doc_name}'"))?;
    let mut rows = stmt
        .query(query.filter_params)
        .wrap_err_with(|| format!("Failed to execute vector search query for 'vec_{doc_name}'"))?;

    let mut heap: BinaryHeap<HeapItem> = BinaryHeap::with_capacity(query.k + 1);

    while let Some(row) =
        rows.next().wrap_err_with(|| format!("Failed to read next row from 'vec_{doc_name}'"))?
    {
        let row_id: i64 =
            row.get(0).wrap_err_with(|| format!("Failed to read row_id from 'vec_{doc_name}'"))?;
        let blob = match row.get_ref(1).wrap_err_with(|| {
            format!("Failed to read embedding blob for row {row_id} in 'vec_{doc_name}'")
        })? {
            ValueRef::Blob(bytes) => bytes,
            other => {
                bail!("Expected BLOB embedding for row {row_id} in vec_{doc_name}, got {other:?}")
            }
        };

        let Some(dist) = metric.distance_bytes(prepared, blob) else {
            bail!(
                "Embedding byte length mismatch for row {row_id} in vec_{doc_name}: expected {} bytes, got {}",
                std::mem::size_of_val(query.embedding),
                blob.len()
            );
        };

        let item = HeapItem { distance: f64::from(dist), row_id };
        if heap.len() < query.k {
            heap.push(item);
        } else if let Some(&worst) = heap.peek()
            && item < worst
        {
            heap.pop();
            heap.push(item);
        }
    }

    let mut sorted = heap.into_vec();
    sorted.sort();

    Ok(sorted
        .into_iter()
        .enumerate()
        .map(|(idx, item)| VecMatch {
            row_id: item.row_id,
            rank_number: (idx + 1) as i64,
            distance: item.distance,
        })
        .collect())
}

/// Streams candidate vectors from `vec_{doc_name}` (applying exact SQL pre-filtering when
/// `filter_where` is provided) and returns the top `k` nearest neighbors ordered by ascending
/// cosine distance with 1-based `rank_number`.
// gulfi[impl search.vector.cosine-similarity]
pub fn search_top_k(
    conn: &Connection,
    doc_name: &str,
    query: &[f32],
    k: usize,
    filter_where: Option<&str>,
    filter_params: &[(&str, &dyn ToSql)],
) -> Result<Vec<VecMatch>> {
    ExactScanRetriever::cosine()
        .search(conn, &VectorQuery { doc_name, embedding: query, k, filter_where, filter_params })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingest::{MEMORY_DB_PATH, open_connection};
    use crate::vector::metric::encode_f32_le;

    /// Minimal custom metric (absolute difference on component 0) to verify `DistanceMetric`
    /// plugs into `ExactScanRetriever` without touching SQLite scan logic.
    struct FirstComponentAbsMetric;

    impl DistanceMetric for FirstComponentAbsMetric {
        type Prepared<'a> = (f32, usize);

        fn name(&self) -> &'static str {
            "first_component_abs"
        }

        fn prepare<'a>(&self, query: &'a [f32]) -> Self::Prepared<'a> {
            (query[0], std::mem::size_of_val(query))
        }

        fn distance_bytes(&self, prepared: Self::Prepared<'_>, blob: &[u8]) -> Option<f32> {
            let (q0, expected_bytes) = prepared;
            if blob.len() != expected_bytes || blob.len() < 4 {
                return None;
            }
            let b0 = f32::from_le_bytes([blob[0], blob[1], blob[2], blob[3]]);
            Some((q0 - b0).abs())
        }
    }

    #[test]
    // gulfi[verify search.vector.cosine-similarity]
    fn search_top_k_ordering_and_prefiltering() {
        let conn = open_connection(MEMORY_DB_PATH).expect("open memory db");
        conn.execute_batch(
            "CREATE TABLE docs (_gulfi_id INTEGER PRIMARY KEY, city TEXT);
             CREATE TABLE vec_docs (row_id INTEGER PRIMARY KEY, vec_input_embedding BLOB NOT NULL);
             INSERT INTO docs (_gulfi_id, city) VALUES (1, 'Mendoza'), (2, 'Cordoba'), (3, 'Cordoba');",
        )
        .expect("setup tables");

        let v1 = [1.0_f32, 0.0, 0.0, 0.0];
        let v2 = [0.0_f32, 1.0, 0.0, 0.0];
        let v3 = [0.8_f32, 0.6, 0.0, 0.0];

        conn.execute(
            "INSERT INTO vec_docs (row_id, vec_input_embedding) VALUES (1, ?1), (2, ?2), (3, ?3)",
            rusqlite::params![encode_f32_le(&v1), encode_f32_le(&v2), encode_f32_le(&v3)],
        )
        .expect("insert vecs");

        // Unfiltered top-2: row 1 (dist 0.0) then row 3 (dist 0.2)
        let unfiltered = search_top_k(&conn, "docs", &v1, 2, None, &[]).expect("unfiltered");
        assert_eq!(unfiltered.len(), 2);
        assert_eq!(unfiltered[0].row_id, 1);
        assert_eq!(unfiltered[0].rank_number, 1);
        assert!(unfiltered[0].distance.abs() < 1e-6);
        assert_eq!(unfiltered[1].row_id, 3);
        assert_eq!(unfiltered[1].rank_number, 2);
        assert!((unfiltered[1].distance - 0.2).abs() < 1e-5);

        // Pre-filtered top-1 for city = 'Cordoba': must skip row 1 and return row 3
        let city = "Cordoba".to_owned();
        let params: [(&str, &dyn ToSql); 1] = [(":city", &city)];
        let filtered = search_top_k(&conn, "docs", &v1, 1, Some("docs.city = :city"), &params)
            .expect("filtered");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].row_id, 3);
        assert_eq!(filtered[0].rank_number, 1);

        // Edge case: k = 0
        assert_eq!(search_top_k(&conn, "docs", &v1, 0, None, &[]).expect("k=0"), Vec::new());
    }

    #[test]
    fn exact_scan_retriever_supports_custom_distance_metric() {
        let conn = open_connection(MEMORY_DB_PATH).expect("open memory db");
        conn.execute_batch(
            "CREATE TABLE items (_gulfi_id INTEGER PRIMARY KEY);
             CREATE TABLE vec_items (row_id INTEGER PRIMARY KEY, vec_input_embedding BLOB NOT NULL);
             INSERT INTO items (_gulfi_id) VALUES (1), (2), (3);",
        )
        .expect("setup tables");

        conn.execute(
            "INSERT INTO vec_items (row_id, vec_input_embedding) VALUES (1, ?1), (2, ?2), (3, ?3)",
            rusqlite::params![
                encode_f32_le(&[10.0, 0.0]),
                encode_f32_le(&[3.5, 99.0]),
                encode_f32_le(&[4.0, -50.0]),
            ],
        )
        .expect("insert vecs");

        let retriever = ExactScanRetriever::new(FirstComponentAbsMetric);
        assert_eq!(retriever.metric().name(), "first_component_abs");

        let query = VectorQuery {
            doc_name: "items",
            embedding: &[3.6, 0.0],
            k: 2,
            filter_where: None,
            filter_params: &[],
        };
        let matches = retriever.search(&conn, &query).expect("custom metric search");
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].row_id, 2);
        assert_eq!(matches[0].rank_number, 1);
        assert!((matches[0].distance - 0.1).abs() < 1e-5);
        assert_eq!(matches[1].row_id, 3);
        assert_eq!(matches[1].rank_number, 2);
        assert!((matches[1].distance - 0.4).abs() < 1e-5);
    }
}
