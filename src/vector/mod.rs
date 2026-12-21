use std::cmp::Ordering;
use std::collections::BinaryHeap;

use eyre::{Result, WrapErr, bail};
use rusqlite::{Connection, ToSql, types::ValueRef};

use crate::ingest::validate_sql_identifier;

/// A single vector similarity match returned by [`search_top_k`].
#[derive(Debug, Clone, PartialEq)]
pub struct VecMatch {
    pub row_id: i64,
    pub rank_number: i64,
    pub distance: f64,
}

/// Encodes an `f32` slice into contiguous little-endian bytes for SQLite `BLOB` storage.
pub fn encode_f32_le(values: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(std::mem::size_of_val(values));
    for &v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Computes the L2 norm (`sqrt(sum(v_i^2))`) of a vector.
#[inline]
pub fn l2_norm(values: &[f32]) -> f32 {
    let mut s0 = 0.0_f32;
    let mut s1 = 0.0_f32;
    let mut s2 = 0.0_f32;
    let mut s3 = 0.0_f32;

    let (chunks, rem) = values.as_chunks::<4>();
    for c in chunks {
        s0 += c[0] * c[0];
        s1 += c[1] * c[1];
        s2 += c[2] * c[2];
        s3 += c[3] * c[3];
    }
    for &v in rem {
        s0 += v * v;
    }

    ((s0 + s1) + (s2 + s3)).sqrt()
}

/// Computes exact cosine distance `1.0 - cos(a, b)` in `[0.0, 2.0]` between two `f32` slices.
///
/// Matches `sqlite-vec`'s `distance_metric=cosine` convention:
/// - `0.0` for identical direction
/// - `1.0` for orthogonal (or zero-norm) vectors
/// - `2.0` for opposite direction
pub fn cosine_distance(a: &[f32], b: &[f32]) -> f32 {
    debug_assert_eq!(a.len(), b.len(), "vector dimensions must match");
    let len = a.len().min(b.len());
    let a = &a[..len];
    let b = &b[..len];

    let mut dot0 = 0.0_f32;
    let mut dot1 = 0.0_f32;
    let mut dot2 = 0.0_f32;
    let mut dot3 = 0.0_f32;

    let mut na0 = 0.0_f32;
    let mut na1 = 0.0_f32;
    let mut na2 = 0.0_f32;
    let mut na3 = 0.0_f32;

    let mut nb0 = 0.0_f32;
    let mut nb1 = 0.0_f32;
    let mut nb2 = 0.0_f32;
    let mut nb3 = 0.0_f32;

    let mut i = 0;
    while i + 4 <= len {
        let (a0, a1, a2, a3) = (a[i], a[i + 1], a[i + 2], a[i + 3]);
        let (b0, b1, b2, b3) = (b[i], b[i + 1], b[i + 2], b[i + 3]);

        dot0 += a0 * b0;
        dot1 += a1 * b1;
        dot2 += a2 * b2;
        dot3 += a3 * b3;

        na0 += a0 * a0;
        na1 += a1 * a1;
        na2 += a2 * a2;
        na3 += a3 * a3;

        nb0 += b0 * b0;
        nb1 += b1 * b1;
        nb2 += b2 * b2;
        nb3 += b3 * b3;

        i += 4;
    }

    while i < len {
        dot0 += a[i] * b[i];
        na0 += a[i] * a[i];
        nb0 += b[i] * b[i];
        i += 1;
    }

    let dot = (dot0 + dot1) + (dot2 + dot3);
    let denom = ((na0 + na1) + (na2 + na3)).sqrt() * ((nb0 + nb1) + (nb2 + nb3)).sqrt();
    if denom == 0.0 || !denom.is_finite() {
        return 1.0;
    }
    (1.0 - (dot / denom)).clamp(0.0, 2.0)
}

/// Computes exact cosine distance between a pre-measured `query` vector (with precomputed
/// `query_norm`) and a little-endian `f32` SQLite `BLOB` without heap allocation or alignment
/// assumptions.
///
/// Returns `None` if `blob.len() != query.len() * 4`.
pub fn cosine_distance_bytes(query: &[f32], query_norm: f32, blob: &[u8]) -> Option<f32> {
    if blob.len() != std::mem::size_of_val(query) {
        return None;
    }
    if query_norm == 0.0 || !query_norm.is_finite() {
        return Some(1.0);
    }

    let mut dot0 = 0.0_f32;
    let mut dot1 = 0.0_f32;
    let mut dot2 = 0.0_f32;
    let mut dot3 = 0.0_f32;

    let mut nb0 = 0.0_f32;
    let mut nb1 = 0.0_f32;
    let mut nb2 = 0.0_f32;
    let mut nb3 = 0.0_f32;

    let len = query.len();
    let mut i = 0;
    while i + 4 <= len {
        let base = i * 4;
        let b0 = f32::from_le_bytes([blob[base], blob[base + 1], blob[base + 2], blob[base + 3]]);
        let b1 =
            f32::from_le_bytes([blob[base + 4], blob[base + 5], blob[base + 6], blob[base + 7]]);
        let b2 =
            f32::from_le_bytes([blob[base + 8], blob[base + 9], blob[base + 10], blob[base + 11]]);
        let b3 = f32::from_le_bytes([
            blob[base + 12],
            blob[base + 13],
            blob[base + 14],
            blob[base + 15],
        ]);

        dot0 += query[i] * b0;
        dot1 += query[i + 1] * b1;
        dot2 += query[i + 2] * b2;
        dot3 += query[i + 3] * b3;

        nb0 += b0 * b0;
        nb1 += b1 * b1;
        nb2 += b2 * b2;
        nb3 += b3 * b3;

        i += 4;
    }

    while i < len {
        let base = i * 4;
        let b = f32::from_le_bytes([blob[base], blob[base + 1], blob[base + 2], blob[base + 3]]);
        dot0 += query[i] * b;
        nb0 += b * b;
        i += 1;
    }

    let dot = (dot0 + dot1) + (dot2 + dot3);
    let b_norm = ((nb0 + nb1) + (nb2 + nb3)).sqrt();
    let denom = query_norm * b_norm;
    if denom == 0.0 || !denom.is_finite() {
        return Some(1.0);
    }
    Some((1.0 - (dot / denom)).clamp(0.0, 2.0))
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
        self.distance
            .total_cmp(&other.distance)
            .then_with(|| self.row_id.cmp(&other.row_id))
    }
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
    validate_sql_identifier(doc_name)
        .wrap_err_with(|| format!("Invalid document identifier '{doc_name}' for vector search"))?;

    if k == 0 || query.is_empty() {
        return Ok(Vec::new());
    }

    let sql = match filter_where {
        Some(where_clause) if !where_clause.trim().is_empty() => format!(
            "SELECT v.row_id, v.vec_input_embedding
             FROM vec_{doc_name} v
             WHERE v.row_id IN (SELECT _gulfi_id FROM {doc_name} WHERE {where_clause})"
        ),
        _ => format!("SELECT row_id, vec_input_embedding FROM vec_{doc_name}"),
    };

    let query_norm = l2_norm(query);
    let mut stmt = conn
        .prepare_cached(&sql)
        .wrap_err_with(|| format!("Failed to prepare vector search query for 'vec_{doc_name}'"))?;
    let mut rows = stmt
        .query(filter_params)
        .wrap_err_with(|| format!("Failed to execute vector search query for 'vec_{doc_name}'"))?;

    let mut heap: BinaryHeap<HeapItem> = BinaryHeap::with_capacity(k + 1);

    while let Some(row) = rows
        .next()
        .wrap_err_with(|| format!("Failed to read next row from 'vec_{doc_name}'"))?
    {
        let row_id: i64 = row
            .get(0)
            .wrap_err_with(|| format!("Failed to read row_id from 'vec_{doc_name}'"))?;
        let blob = match row.get_ref(1).wrap_err_with(|| {
            format!("Failed to read embedding blob for row {row_id} in 'vec_{doc_name}'")
        })? {
            ValueRef::Blob(bytes) => bytes,
            other => {
                bail!("Expected BLOB embedding for row {row_id} in vec_{doc_name}, got {other:?}")
            }
        };

        let Some(dist) = cosine_distance_bytes(query, query_norm, blob) else {
            bail!(
                "Embedding byte length mismatch for row {row_id} in vec_{doc_name}: expected {} bytes, got {}",
                std::mem::size_of_val(query),
                blob.len()
            );
        };

        let item = HeapItem { distance: f64::from(dist), row_id };
        if heap.len() < k {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingest::{MEMORY_DB_PATH, open_connection};

    #[test]
    // gulfi[verify search.vector.cosine-similarity]
    fn cosine_distance_basic_cases() {
        let a = [1.0_f32, 0.0, 0.0, 0.0, 0.0];
        let b = [1.0_f32, 0.0, 0.0, 0.0, 0.0];
        let orth = [0.0_f32, 1.0, 0.0, 0.0, 0.0];
        let opp = [-1.0_f32, 0.0, 0.0, 0.0, 0.0];
        let scaled = [3.0_f32, 0.0, 0.0, 0.0, 0.0];
        let zero = [0.0_f32; 5];

        assert!(cosine_distance(&a, &b).abs() < 1e-6);
        assert!((cosine_distance(&a, &orth) - 1.0).abs() < 1e-6);
        assert!((cosine_distance(&a, &opp) - 2.0).abs() < 1e-6);
        assert!(cosine_distance(&a, &scaled).abs() < 1e-6);
        assert!((cosine_distance(&a, &zero) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn encode_and_cosine_distance_bytes_roundtrip() {
        let q = [1.0_f32, 2.0, 3.0, 4.0, 5.0];
        let v = [5.0_f32, 4.0, 3.0, 2.0, 1.0];
        let blob = encode_f32_le(&v);

        let expected = cosine_distance(&q, &v);
        let actual = cosine_distance_bytes(&q, l2_norm(&q), &blob).expect("matching length");
        assert!((expected - actual).abs() < 1e-6);

        assert!(cosine_distance_bytes(&q, l2_norm(&q), &[0u8; 4]).is_none());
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
        let filtered =
            search_top_k(&conn, "docs", &v1, 1, Some("docs.city = :city"), &params)
                .expect("filtered");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].row_id, 3);
        assert_eq!(filtered[0].rank_number, 1);

        // Edge case: k = 0
        assert!(search_top_k(&conn, "docs", &v1, 0, None, &[]).expect("k=0").is_empty());
    }
}
