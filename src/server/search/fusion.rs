use std::collections::HashMap;

use crate::vector::VecMatch;

/// A single full-text search candidate returned by FTS5.
#[derive(Debug, Clone, PartialEq)]
pub struct FtsMatch {
    pub row_id: i64,
    pub rank_number: i64,
    pub score: f64,
}

/// A fused hybrid search candidate combining FTS and vector signals.
#[derive(Debug, Clone, PartialEq)]
pub struct FusedMatch {
    pub row_id: i64,
    pub score: f64,
    pub vec_rank: Option<i64>,
    pub vec_distance: Option<f64>,
    pub fts_rank: Option<i64>,
    pub fts_score: Option<f64>,
}

/// Parameters controlling how candidate lists are weighted and truncated during fusion.
#[derive(Debug, Clone, Copy)]
pub struct FusionParams {
    pub weight_fts: f64,
    pub weight_vec: f64,
    pub limit: usize,
}

/// Combines FTS and vector candidate lists into a single ranked result list.
pub trait HybridFusion: Send + Sync {
    /// Human-readable fusion algorithm identifier (e.g., `"rrf"`).
    fn name(&self) -> &'static str;

    /// Fuses `fts_matches` and `vec_matches` into a ranked list ordered by descending score.
    fn fuse(
        &self,
        fts_matches: &[FtsMatch],
        vec_matches: &[VecMatch],
        params: FusionParams,
    ) -> Vec<FusedMatch>;
}

/// Reciprocal Rank Fusion (`RRF`): `sum(weight / (k + rank))`.
#[derive(Debug, Clone, Copy)]
pub struct ReciprocalRankFusion {
    pub k: f64,
}

impl Default for ReciprocalRankFusion {
    fn default() -> Self {
        Self { k: 60.0 }
    }
}

#[derive(Default)]
struct CandidateEntry {
    vec_rank: Option<i64>,
    vec_distance: Option<f64>,
    fts_rank: Option<i64>,
    fts_score: Option<f64>,
}

impl HybridFusion for ReciprocalRankFusion {
    fn name(&self) -> &'static str {
        "rrf"
    }

    fn fuse(
        &self,
        fts_matches: &[FtsMatch],
        vec_matches: &[VecMatch],
        params: FusionParams,
    ) -> Vec<FusedMatch> {
        let mut fused: HashMap<i64, CandidateEntry> =
            HashMap::with_capacity(vec_matches.len() + fts_matches.len());

        for vm in vec_matches {
            let entry = fused.entry(vm.row_id).or_default();
            entry.vec_rank = Some(vm.rank_number);
            entry.vec_distance = Some(vm.distance);
        }

        for fm in fts_matches {
            let entry = fused.entry(fm.row_id).or_default();
            entry.fts_rank = Some(fm.rank_number);
            entry.fts_score = Some(fm.score);
        }

        if fused.is_empty() {
            return Vec::new();
        }

        let mut ranked: Vec<FusedMatch> = fused
            .into_iter()
            .map(|(row_id, entry)| {
                let fts_term =
                    entry.fts_rank.map_or(0.0, |r| 1.0 / (self.k + r as f64)) * params.weight_fts;
                let vec_term =
                    entry.vec_rank.map_or(0.0, |r| 1.0 / (self.k + r as f64)) * params.weight_vec;
                FusedMatch {
                    row_id,
                    score: fts_term + vec_term,
                    vec_rank: entry.vec_rank,
                    vec_distance: entry.vec_distance,
                    fts_rank: entry.fts_rank,
                    fts_score: entry.fts_score,
                }
            })
            .collect();

        ranked.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.row_id.cmp(&b.row_id)));
        if params.limit > 0 {
            ranked.truncate(params.limit);
        }

        ranked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rrf_empty_inputs_returns_empty() {
        let rrf = ReciprocalRankFusion::default();
        assert_eq!(rrf.name(), "rrf");
        let out = rrf.fuse(&[], &[], FusionParams { weight_fts: 0.5, weight_vec: 0.5, limit: 10 });
        assert_eq!(out, Vec::new());
    }

    #[test]
    fn rrf_merges_overlapping_and_disjoint_candidates_with_weights() {
        let rrf = ReciprocalRankFusion::default();
        let fts = vec![
            FtsMatch { row_id: 1, rank_number: 1, score: 5.0 },
            FtsMatch { row_id: 2, rank_number: 2, score: 3.0 },
        ];
        let vec_hits = vec![
            VecMatch { row_id: 2, rank_number: 1, distance: 0.1 },
            VecMatch { row_id: 3, rank_number: 2, distance: 0.4 },
        ];

        let out =
            rrf.fuse(&fts, &vec_hits, FusionParams { weight_fts: 0.4, weight_vec: 0.6, limit: 10 });

        assert_eq!(out.len(), 3);
        // Row 2 appears in both lists and has rank 1 in the higher-weighted vector list
        assert_eq!(out[0].row_id, 2);
        assert_eq!(out[0].fts_rank, Some(2));
        assert_eq!(out[0].vec_rank, Some(1));
        assert_eq!(out[0].fts_score, Some(3.0));
        assert_eq!(out[0].vec_distance, Some(0.1));

        // Row 3 (vec rank 2, weight 0.6) beats Row 1 (fts rank 1, weight 0.4)
        assert_eq!(out[1].row_id, 3);
        assert_eq!(out[1].fts_rank, None);
        assert_eq!(out[2].row_id, 1);
        assert_eq!(out[2].vec_rank, None);
    }

    #[test]
    fn rrf_breaks_ties_by_row_id_and_respects_limit() {
        let rrf = ReciprocalRankFusion::default();
        let fts = vec![FtsMatch { row_id: 10, rank_number: 1, score: 1.0 }];
        let vec_hits = vec![VecMatch { row_id: 5, rank_number: 1, distance: 0.2 }];

        let out =
            rrf.fuse(&fts, &vec_hits, FusionParams { weight_fts: 0.5, weight_vec: 0.5, limit: 1 });

        assert_eq!(out.len(), 1);
        assert_eq!(out[0].row_id, 5);
    }
}
