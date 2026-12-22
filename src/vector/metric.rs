/// Computes a distance between a query vector and candidate little-endian `f32` BLOBs.
///
/// Lower distance means a closer match. Implementations can precompute query-dependent state
/// (such as L2 norm) in [`DistanceMetric::prepare`] so the per-row inner loop stays allocation-free.
pub trait DistanceMetric: Send + Sync {
    /// Precomputed query state reused across every candidate row.
    type Prepared<'a>: Copy + Send + Sync;

    /// Human-readable metric identifier (e.g., `"cosine"`).
    fn name(&self) -> &'static str;

    /// Precomputes any query-dependent state once before scanning candidate rows.
    fn prepare<'a>(&self, query: &'a [f32]) -> Self::Prepared<'a>;

    /// Computes distance between the prepared query and a little-endian `f32` BLOB.
    ///
    /// Returns `None` if `blob.len()` does not match the query dimension.
    fn distance_bytes(&self, prepared: Self::Prepared<'_>, blob: &[u8]) -> Option<f32>;
}

/// Precomputed query state for [`CosineDistance`].
#[derive(Debug, Clone, Copy)]
pub struct CosinePrepared<'a> {
    query: &'a [f32],
    query_norm: f32,
}

/// Exact cosine distance `1.0 - cos(a, b)` in `[0.0, 2.0]`.
#[derive(Debug, Clone, Copy, Default)]
pub struct CosineDistance;

// gulfi[impl search.vector.cosine-similarity]
impl DistanceMetric for CosineDistance {
    type Prepared<'a> = CosinePrepared<'a>;

    fn name(&self) -> &'static str {
        "cosine"
    }

    fn prepare<'a>(&self, query: &'a [f32]) -> Self::Prepared<'a> {
        CosinePrepared { query, query_norm: l2_norm(query) }
    }

    fn distance_bytes(&self, prepared: Self::Prepared<'_>, blob: &[u8]) -> Option<f32> {
        cosine_distance_bytes(prepared.query, prepared.query_norm, blob)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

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

        let prepared = CosineDistance.prepare(&q);
        let via_trait = CosineDistance.distance_bytes(prepared, &blob).expect("matching length");
        assert!((expected - via_trait).abs() < 1e-6);

        assert!(cosine_distance_bytes(&q, l2_norm(&q), &[0u8; 4]).is_none());
    }
}
