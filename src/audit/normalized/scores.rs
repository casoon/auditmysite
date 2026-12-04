//! Module score entries, the per-category Security scores, the legacy
//! viewport score breakdown and the weighted site-quality score.

use serde::{Deserialize, Serialize};

/// Weighted average of the modules that contribute to the site-quality score, rounded to
/// the nearest point.
pub(super) fn weighted_site_quality_score(module_scores: &[ModuleScoreEntry]) -> u32 {
    let (weighted_sum, total_weight) = module_scores
        .iter()
        .filter(|module| module.contributes_to_site_quality_score)
        .fold((0u64, 0u64), |(sum, total), module| {
            (
                sum + module.score as u64 * module.weight_pct as u64,
                total + module.weight_pct as u64,
            )
        });
    (weighted_sum as f64 / total_weight as f64).round() as u32
}

/// Score-Eintrag pro Modul
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ModuleScoreEntry {
    pub name: String,
    pub score: u32,
    /// Letter grade — **only** for modules that carry weight in the site-quality
    /// score. A zero-weight indicator feeds nothing, so grading
    /// it on the same A–F scale as Accessibility gave it the same visual
    /// authority as a result that does count: "Dark Mode: F" sat next to an F
    /// for excluding screen-reader users. Those modules carry `band` instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grade: Option<String>,
    /// Canonical English qualitative band for `score` (`registry::FIVE_BAND`),
    /// present on every entry. This is the only qualitative label a zero-weight
    /// module gets. Canonical English per the localisation contract (#406); the
    /// PDF re-derives the localised label from `score`.
    pub band: String,
    pub weight_pct: u32,
    /// True when this module's score feeds directly into site_quality_score.
    /// False for supplemental dimensions (UX, Journey) that are displayed
    /// but not part of the core weighted average.
    pub contributes_to_site_quality_score: bool,
    /// Modules this one re-reads instead of measuring anything new. Empty for a module that measures its own subject. A reader who
    /// sees Source Quality agree with SEO and Accessibility is not looking at
    /// converging independent evidence — this field says so. Canonical module
    /// keys, lowercase.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub derived_from: Vec<String>,
    /// Whether this module uses direct measurement or heuristic inference.
    /// One of `"measured"`, `"composite"`, `"heuristic"`,
    /// `"not_measured"`. See
    /// `output::report_model::ModuleTaxonomyClass` for the coarse
    /// classification derived from this value (#577).
    pub measurement_type: String,
}

impl ModuleScoreEntry {
    /// The weight decides the qualitative label: a module that
    /// carries weight in the site-quality score gets a letter grade, an indicator
    /// that feeds nothing gets the band word only. The weight is looked up
    /// from the single table rather than passed in, so the two can never
    /// disagree.
    pub(crate) fn new(
        name: &str,
        score: u32,
        measurement_type: &str,
        contributes_to_site_quality_score: bool,
    ) -> Self {
        let weight_pct = if contributes_to_site_quality_score {
            crate::taxonomy::module_weight(name)
        } else {
            0
        };
        Self {
            name: name.to_string(),
            score,
            grade: (weight_pct > 0).then(|| {
                crate::registry::LETTER_GRADE
                    .label(score as f32, false)
                    .to_string()
            }),
            band: crate::registry::FIVE_BAND
                .label(score as f32, true)
                .to_string(),
            derived_from: crate::taxonomy::module_derived_from(name)
                .iter()
                .map(|m| m.to_string())
                .collect(),
            weight_pct,
            contributes_to_site_quality_score,
            measurement_type: measurement_type.to_string(),
        }
    }
}

/// Per-category Security score for `security::SecurityCategory`: explains *why* the Security
/// score is what it is at a finer grain than the single module number.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SecurityCategoryScoreEntry {
    pub name: String,
    #[serde(skip)]
    pub category_kind: crate::security::SecurityCategory,
    pub score: u32,
}

/// Transparent breakdown of how `site_quality_score` was computed in viewport_weighted mode.
/// Allows consumers to reproduce the exact score from its inputs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ScoreBreakdown {
    /// Human-readable note clarifying that `viewport_scores.weighted_site_quality`
    /// is pre-security while `site_quality_score` is the canonical final score.
    pub calculation_note: String,
    /// Blending weights for the two viewport passes
    pub desktop_weight_pct: u32,
    pub mobile_weight_pct: u32,
    /// Raw accessibility scores displayed for the two viewport passes.
    pub desktop_accessibility: u32,
    pub mobile_accessibility: u32,
    /// Canonical accessibility score (mobile 70% + desktop 30%).
    pub viewport_blended_accessibility: u32,
    /// Raw site-quality scores from each viewport pass
    pub desktop_site_quality: u32,
    pub mobile_site_quality: u32,
    /// Blended result before security is mixed in (mobile*70% + desktop*30%)
    pub viewport_blended_site_quality: u32,
    /// Weight given to the viewport blend in the final formula (always 90 when security present)
    pub viewport_blend_weight_pct: u32,
    /// Security score after vulnerable-library penalty
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_score: Option<u32>,
    /// Weight given to security in the final formula (always 10 when security present)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_weight_pct: Option<u32>,
}
