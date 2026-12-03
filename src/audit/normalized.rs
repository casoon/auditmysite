//! Normalized Audit Model — Single Source of Truth für alle Outputs
//!
//! Transformiert den rohen AuditReport in ein normalisiertes Modell mit:
//! - Korrigiertem Score (nach Suppressions)
//! - Taxonomie-angereichertem Findings
//! - Einheitlicher Severity-Terminologie
//! - Konsistente Grade-Berechnung

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::audit::interpretation::Interpretation;
use crate::audit::module_scores::build_module_scores;
use crate::audit::report::{AuditReport, PerformanceResults, ViewportScores};
use crate::audit::risk_assessment::compute_risk_assessment;
use crate::audit::scoring::{AccessibilityScorer, PrincipleCoverage};
use crate::mobile::MobileFriendliness;
use crate::model::{FindingOrigin, WcagLevel};
use crate::security::SecurityAnalysis;
use crate::seo::SeoAnalysis;
use crate::taxonomy::{ReportVisibility, RuleLookup, Scaling, Severity};
use crate::wcag::WcagResults;

use crate::audit::finding_derive::{
    calculate_priority_score, derive_assurance, derive_bfsg_relevance, derive_complexity,
    derive_expected_impact, derive_remediation_priority, evidence_quality, wcag_detection_method,
    OccurrenceAnchor,
};
pub use crate::audit::finding_derive::{
    complexity_text, expected_impact_text, AssuranceBasis, ComplexityKind, DetectionMethod,
    EvidenceQuality, ExpectedImpactKind, ScoreEffect,
};
pub use crate::audit::interactive_finding::{
    finding_uncertainty_text, interactive_finding_text, AccessibilityJourney, FindingUncertainty,
    InteractiveFinding, InteractiveFindingKind, InteractiveFindingValues, JourneyExecution,
    JourneyRun, JourneyStep, JourneyTrace,
};
use crate::audit::scoring::{ScoreGain, ScoreGainBasis};

/// Normalisiertes Audit-Modell — einzige Score-Quelle für alle Output-Formate
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct NormalizedReport {
    pub url: String,
    pub wcag_level: WcagLevel,
    pub timestamp: DateTime<Utc>,
    pub duration_ms: u64,
    pub nodes_analyzed: usize,

    /// Korrigierter Score (nach Suppressions, gerundet)
    pub score: u32,
    /// Grade aus `score` (Barrierefreiheit) — dem Gegenstand des Berichts.
    pub grade: String,

    /// Every collected problem of every domain, grouped per rule or check,
    /// with the shared finding contract (#780).
    pub findings: Vec<NormalizedFinding>,
    /// How each collected non-WCAG problem is represented: a finding id or an
    /// explicit exclusion. WCAG rule runs are accounted in `rule_outcomes`.
    pub finding_inventory: Vec<crate::audit::finding_contract::InventoryEntry>,
    /// The decision under the stored profile (#781): the one PASS/WARN/FAIL
    /// every output projects.
    pub decision: crate::audit::verdict::VerdictResult,
    /// Known, new and fixed findings against the findings baseline and the
    /// verdict inputs left after the known ones (#930). Absent without
    /// `--baseline`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<crate::audit::baseline::BaselineStatus>,
    /// Severity-Zähler — zählt **Findings** (eine Zeile pro Regel + Severity).
    pub severity_counts: SeverityCounts,
    /// Severity-Zähler — zählt **Element-Occurrences** (alle betroffenen Elemente).
    #[serde(default)]
    pub occurrence_counts: SeverityCounts,

    /// Non-violation accessibility signals that remain actionable: heuristic
    /// warnings, manual review items and detected positive patterns.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accessibility_assessments: Vec<AccessibilityAssessment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule_outcomes: Vec<crate::wcag::RuleRun>,

    /// Requested scope, execution provenance and completeness qualification.
    #[serde(default)]
    pub execution: crate::audit::AuditExecution,

    /// Modul-Scores
    pub module_scores: Vec<ModuleScoreEntry>,
    /// Gewichteter Gesamtscore über alle aktiven Module
    pub site_quality_score: u32,

    /// Per-category Security score breakdown — explains what specifically
    /// drives the Security module score. Empty when the Security module
    /// didn't run. (The Accessibility score has no per-subcategory score
    /// set: its components are the lost points of
    /// `summary.accessibility_score_breakdown`, #902.)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub security_category_scores: Vec<SecurityCategoryScoreEntry>,

    /// Risk assessment — independent from score
    pub risk: RiskAssessment,
    /// WCAG principle coverage — informative secondary indicator, does not
    /// affect the numeric score.
    #[serde(default)]
    pub principle_coverage: PrincipleCoverage,
    /// Audit flags for noteworthy signal conflicts or caveats
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audit_flags: Vec<AuditFlag>,
    /// Cookie metadata snapshot before/after consent interaction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent_privacy: Option<crate::audit::ConsentPrivacySnapshot>,
    /// Whether desktop/mobile cover screenshots were captured for this audit.
    #[serde(default)]
    pub has_screenshots: bool,
    /// Per-viewport scores from dual-pass audit (70 % mobile / 30 % desktop).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport_scores: Option<ViewportScores>,
    /// How `site_quality_score` was computed: `"module_weighted"`, including
    /// dual-pass audits. Viewport scores are diagnostic inputs, not a second
    /// weighting model. Older reports may contain `"viewport_weighted"`.
    pub score_calculation_method: String,
    /// Exact inputs used to produce `site_quality_score`.
    /// Legacy viewport breakdown, retained for reading older reports. Current
    /// reports expose exact inputs through contributing `module_scores`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score_breakdown: Option<ScoreBreakdown>,

    /// Findings produced by the Accessibility-Journey-Layer (Phase 1+).
    /// Kept separate from `findings[]` so WCAG severity counts remain
    /// rechtsrelevant.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interactive_findings: Vec<InteractiveFinding>,
    /// Reproducible journey traces (tab walks, modal opens, …) produced by
    /// the Accessibility-Journey-Layer. `None` when `--interactive=off`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessibility_journey: Option<AccessibilityJourney>,
    /// Compact screen-reader audit (reading-order quality scores, issues, BFSG
    /// verdict). Kept separate from `findings[]` so WCAG severity counts stay
    /// rechtsrelevant; the full reading sequence stays in the sidecar JSON.
    /// Contributes to the risk score (#411).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_reader: Option<crate::screen_reader::ScreenReaderSummary>,

    /// Pre-computed interpretation (evaluation texts, score bands). Always
    /// present after `normalize()`. Skipped in the `#[serde(skip)]` raw fields
    /// below so it IS serialized — consumers can read it without recomputing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interpretation: Option<Interpretation>,
}

/// In-memory wrapper for a live audit run.
///
/// Holds the serializable `NormalizedReport` plus the raw module results needed
/// by output builders. Distinct from `NormalizedReport`: a deserialized
/// `NormalizedReport` is a complete, valid snapshot without raw data, whereas
/// `AuditContext` always carries live module results alongside it.
#[derive(Clone)]
#[non_exhaustive]
pub struct AuditContext<'a> {
    pub normalized: NormalizedReport,
    pub raw_dual_viewport: Option<&'a crate::audit::report::DualViewportResults>,
    pub raw_performance: Option<&'a PerformanceResults>,
    pub raw_performance_desktop: Option<&'a PerformanceResults>,
    pub raw_seo: Option<&'a SeoAnalysis>,
    pub raw_security: Option<&'a SecurityAnalysis>,
    pub raw_html_conform: Option<&'a crate::html_conform::HtmlConformAnalysis>,
    pub raw_mobile: Option<&'a MobileFriendliness>,
    #[cfg(feature = "experimental")]
    pub raw_ux: Option<&'a crate::ux::UxAnalysis>,
    #[cfg(feature = "experimental")]
    pub raw_journey: Option<&'a crate::page_flow::JourneyAnalysis>,
    pub raw_privacy: Option<&'a crate::privacy::PrivacyAnalysis>,
    pub raw_visual: Option<&'a crate::visual::VisualAudit>,
    #[cfg(feature = "experimental")]
    pub raw_source_quality: Option<&'a crate::source_quality::SourceQualityAnalysis>,
    #[cfg(feature = "experimental")]
    pub raw_ai_visibility: Option<&'a crate::ai_visibility::AiVisibilityAnalysis>,
    pub raw_tech_stack: Option<&'a crate::tech_stack::TechStackAnalysis>,
    #[cfg(feature = "experimental")]
    pub raw_content_visibility: Option<&'a crate::content_visibility::ContentVisibilityAnalysis>,
    pub raw_wcag: &'a WcagResults,
    pub raw_patterns: Option<&'a crate::patterns::PatternAnalysis>,
    pub raw_throttled_performance: &'a [crate::audit::report::ThrottledPerfResult],
    pub raw_best_practices: Option<&'a crate::best_practices::BestPracticesAnalysis>,
    #[cfg(feature = "experimental")]
    pub raw_commerce: Option<&'a crate::commerce::CommerceAnalysis>,
    /// The experimental indicators that ran (`--experimental`, #916); the
    /// `raw_ux` ... `raw_commerce` fields above stay empty for a finished audit.
    #[cfg(feature = "experimental")]
    pub raw_experimental: &'a crate::audit::ExperimentalIndicators,
}

/// Einheitliche Severity-Zähler
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SeverityCounts {
    pub critical: usize,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AccessibilityAssessment {
    pub kind: String,
    pub rule_id: String,
    pub wcag_criterion: String,
    pub severity: Severity,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix_suggestion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selector: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<crate::wcag::Evidence>,
}

pub(crate) fn normalize_assessments(results: &WcagResults) -> Vec<AccessibilityAssessment> {
    let sources = [
        ("warning", results.warnings.as_slice()),
        ("manual_review", results.not_testables.as_slice()),
        ("positive", results.positives.as_slice()),
    ];
    sources
        .into_iter()
        .flat_map(|(kind, findings)| {
            findings.iter().map(move |finding| AccessibilityAssessment {
                kind: kind.to_string(),
                rule_id: finding
                    .rule_id
                    .clone()
                    .unwrap_or_else(|| finding.rule.clone()),
                wcag_criterion: wcag_criterion_of(&finding.rule),
                severity: finding.severity,
                message: finding.message.clone(),
                fix_suggestion: finding.fix_suggestion.clone(),
                selector: finding.selector.clone(),
                viewport: finding
                    .tags
                    .iter()
                    .find(|tag| {
                        matches!(
                            tag.as_str(),
                            "desktop-only" | "mobile-only" | "both-viewports"
                        )
                    })
                    .cloned(),
                evidence: finding.evidence.clone(),
            })
        })
        .collect()
}

/// Weighted average of the modules that contribute to the site-quality score, rounded to
/// the nearest point.
fn weighted_site_quality_score(module_scores: &[ModuleScoreEntry]) -> u32 {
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

/// One element pattern of a finding: the rule at elements whose selectors
/// normalize to the same form (`a11y_report::normalize_selector`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FindingPattern {
    /// `RC-` + 8 hex, `a11y_report::RootCauseId` over rule and pattern.
    pub id: String,
    /// Shortest raw selector seen for this pattern.
    pub selector: String,
    pub occurrence_count: usize,
}

/// Patterns stored per finding; `pattern_count` keeps the full number.
pub const MAX_PATTERNS: usize = 20;

/// Group selectors into patterns: one entry per normalized selector, with
/// the shortest raw selector as representative, most occurrences first.
pub(super) fn finding_patterns<'a>(
    rule_id: &str,
    selectors: impl IntoIterator<Item = &'a str>,
) -> (Vec<FindingPattern>, usize) {
    let mut by_pattern: std::collections::BTreeMap<String, (String, usize)> =
        std::collections::BTreeMap::new();
    for selector in selectors {
        let entry = by_pattern
            .entry(a11y_report::normalize_selector(selector))
            .or_insert_with(|| (selector.to_string(), 0));
        if selector.len() < entry.0.len() {
            entry.0 = selector.to_string();
        }
        entry.1 += 1;
    }
    let pattern_count = by_pattern.len();
    let mut patterns: Vec<FindingPattern> = by_pattern
        .into_values()
        .map(|(selector, occurrence_count)| FindingPattern {
            id: a11y_report::RootCauseId::new(rule_id, &selector).to_string(),
            selector,
            occurrence_count,
        })
        .collect();
    // Stable order: occurrences, then selector.
    patterns.sort_by(|a, b| {
        b.occurrence_count
            .cmp(&a.occurrence_count)
            .then_with(|| a.selector.cmp(&b.selector))
    });
    patterns.truncate(MAX_PATTERNS);
    (patterns, pattern_count)
}

/// Ein normalisiertes Finding — gruppiert nach Regel, mit Taxonomie-Feldern
///
/// The JSON shape is the private `NormalizedFindingWire`: it adds `category`, which is
/// derived from `contract.domain` ([`NormalizedFinding::category`]), at its
/// place in the object, and rejects a `category` that names another domain,
/// a `rule_id` the contract's source and check do not name, and an
/// `aggregation_key` other than the `rule_id`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(into = "NormalizedFindingWire", try_from = "NormalizedFindingWire")]
#[non_exhaustive]
pub struct NormalizedFinding {
    /// Stable finding id (`F-` + 8 hex) from the rule alone: a finding is one
    /// rule on one page, so the id stays the same on every page and in every
    /// run, also when an element is added (2.0 finding model).
    pub id: String,
    /// The finding's id is in the findings baseline (`--baseline`, #930): it
    /// does not affect the decision. Present only when `true`.
    pub known: bool,
    /// The element patterns of this finding, most occurrences first, at most
    /// [`MAX_PATTERNS`]. A pattern id equals the root-cause id of that rule
    /// and pattern, so the same template on several pages shares it.
    pub patterns: Vec<FindingPattern>,
    /// Number of distinct patterns, also those beyond [`MAX_PATTERNS`].
    pub pattern_count: usize,
    /// Regel-ID der Engine, zugleich Schlüssel der Taxonomie (z.B. "images/alt-missing")
    pub rule_id: String,
    /// WCAG-Kriterium (z.B. "1.1.1")
    pub wcag_criterion: String,
    /// Primary axe-core rule ID, if applicable
    pub axe_id: Option<String>,
    /// WCAG-Level (z.B. "A", "AA")
    pub wcag_level: String,

    /// Audit-Dimension (kanonisch englischer Label-String, für JSON)
    pub dimension: String,
    /// Subkategorie (kanonisch englischer Label-String, für JSON)
    pub subcategory: String,
    /// Issue-Klasse (kanonisch englischer Label-String, für JSON)
    pub issue_class: String,
    /// Canonical taxonomy key for the dimension — kept internal for PDF
    /// re-derivation in the runtime locale. Not serialized (JSON uses the
    /// English `dimension` label above).
    pub dimension_kind: crate::taxonomy::Dimension,
    /// Canonical taxonomy key for the subcategory (see `dimension_kind`).
    pub subcategory_kind: crate::taxonomy::Subcategory,
    /// Canonical taxonomy key for the issue class (see `dimension_kind`).
    pub issue_class_kind: crate::taxonomy::IssueClass,
    /// Schweregrad
    pub severity: Severity,
    /// Auswirkung auf den Nutzer
    pub user_impact: String,
    /// Technische Auswirkung
    pub technical_impact: String,
    /// Strukturierter Score-Impact
    pub score_impact: ScoreImpactData,
    /// Report-Sichtbarkeit (not serialized)
    pub report_visibility: ReportVisibilityData,
    /// Aggregation key; always equal to `rule_id`.
    pub aggregation_key: String,

    /// Titel der Regel
    pub title: String,
    /// Beschreibung
    pub description: String,
    /// Documentation page of the rule on the project site
    /// (`taxonomy::rule_doc_url`); absent for findings without a rule page.
    pub help_url: Option<String>,
    /// Official reference for the criterion (the WCAG Understanding page),
    /// absent when the rule names none.
    pub understanding_url: Option<String>,
    /// Anzahl Vorkommen
    pub occurrence_count: usize,
    /// Prioritätswert für Maßnahmenplanung (impact × reach / effort)
    pub priority_score: f32,
    /// Detection confidence for the automated finding. Does not affect severity.
    pub confidence: String,
    /// Estimated false-positive risk for this automated finding.
    pub false_positive_risk: String,
    /// Verification wording: confirmed automatically or manual review recommended.
    pub verification: String,
    /// Detection method and evidence quality `confidence`,
    /// `false_positive_risk` and `verification` were derived from (#784).
    pub assurance: AssuranceBasis,
    /// Implementation complexity class, independent from severity.
    pub complexity: String,
    /// Short explanation of the complexity classification.
    pub complexity_reason: String,
    /// Stable identifier for `complexity_reason`'s sentence shape (for localized
    /// re-derivation by [`complexity_text`], #406).
    pub complexity_kind: ComplexityKind,
    /// Expected effect of fixing this finding group.
    pub expected_impact: String,
    /// Stable identifier for `expected_impact`'s sentence shape (for localized
    /// re-derivation by [`expected_impact_text`], #406).
    pub expected_impact_kind: ExpectedImpactKind,
    /// Cautious BFSG/EAA relevance classification.
    pub bfsg_relevance: String,
    /// Execution priority label, separate from severity/risk.
    pub remediation_priority: String,
    /// Einzelne Vorkommen
    pub occurrences: Vec<OccurrenceDetail>,
    /// Where the markup of the finding comes from, over all its occurrences
    /// (not only the listed sample): the main document, a same-site frame, a
    /// cross-origin frame, or `Mixed` (#1109). A label; no score, grade or
    /// verdict reads it.
    pub origin: crate::model::FindingOrigin,
    /// Known third-party providers (canonical English names, sorted) of the
    /// cross-origin frames the occurrences sit in.
    pub providers: Vec<String>,
    /// How many of the finding's elements have each AX role (`link`, `button`,
    /// `textbox`, ...), over all of them and not only the listed sample, for
    /// the rules whose display title names the element kind (#1170,
    /// `finding_titles::tallies_roles`); empty for every other finding and
    /// where the role is unknown.
    pub observed_roles: std::collections::BTreeMap<String, usize>,
    /// Domain, source, outcome, applicability, cause and scoring
    /// responsibility — the contract every domain shares (#780).
    pub contract: crate::audit::finding_contract::FindingContract,
}

/// The JSON form of [`NormalizedFinding`], field for field in JSON order.
/// `category` is written from `contract.domain`; on reading it may be absent,
/// and if present it must name `contract.domain`.
#[derive(Serialize, Deserialize)]
struct NormalizedFindingWire {
    #[serde(default)]
    id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    known: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    patterns: Vec<FindingPattern>,
    #[serde(default)]
    pattern_count: usize,
    /// "wcag" for WCAG accessibility findings, the domain name otherwise
    /// (`FindingDomain::category`).
    #[serde(default)]
    category: Option<String>,
    rule_id: String,
    wcag_criterion: String,
    axe_id: Option<String>,
    wcag_level: String,
    dimension: String,
    subcategory: String,
    issue_class: String,
    severity: Severity,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    user_impact: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    technical_impact: String,
    score_impact: ScoreImpactData,
    aggregation_key: String,
    title: String,
    description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    help_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    understanding_url: Option<String>,
    occurrence_count: usize,
    priority_score: f32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    confidence: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    false_positive_risk: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    verification: String,
    #[serde(default)]
    assurance: AssuranceBasis,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    complexity: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    complexity_reason: String,
    #[serde(default)]
    complexity_kind: ComplexityKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    expected_impact: String,
    #[serde(default)]
    expected_impact_kind: ExpectedImpactKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    bfsg_relevance: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    remediation_priority: String,
    occurrences: Vec<OccurrenceDetail>,
    #[serde(default)]
    origin: crate::model::FindingOrigin,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    providers: Vec<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    observed_roles: std::collections::BTreeMap<String, usize>,
    contract: crate::audit::finding_contract::FindingContract,
}

impl From<NormalizedFinding> for NormalizedFindingWire {
    fn from(f: NormalizedFinding) -> Self {
        let category = Some(f.category().to_string());
        let NormalizedFinding {
            id,
            known,
            patterns,
            pattern_count,
            rule_id,
            wcag_criterion,
            axe_id,
            wcag_level,
            dimension,
            subcategory,
            issue_class,
            dimension_kind: _,
            subcategory_kind: _,
            issue_class_kind: _,
            severity,
            user_impact,
            technical_impact,
            score_impact,
            report_visibility: _,
            aggregation_key,
            title,
            description,
            help_url,
            understanding_url,
            occurrence_count,
            priority_score,
            confidence,
            false_positive_risk,
            verification,
            assurance,
            complexity,
            complexity_reason,
            complexity_kind,
            expected_impact,
            expected_impact_kind,
            bfsg_relevance,
            remediation_priority,
            occurrences,
            origin,
            providers,
            observed_roles,
            contract,
        } = f;
        Self {
            id,
            known,
            patterns,
            pattern_count,
            category,
            rule_id,
            wcag_criterion,
            axe_id,
            wcag_level,
            dimension,
            subcategory,
            issue_class,
            severity,
            user_impact,
            technical_impact,
            score_impact,
            aggregation_key,
            title,
            description,
            help_url,
            understanding_url,
            occurrence_count,
            priority_score,
            confidence,
            false_positive_risk,
            verification,
            assurance,
            complexity,
            complexity_reason,
            complexity_kind,
            expected_impact,
            expected_impact_kind,
            bfsg_relevance,
            remediation_priority,
            occurrences,
            origin,
            providers,
            observed_roles,
            contract,
        }
    }
}

impl TryFrom<NormalizedFindingWire> for NormalizedFinding {
    type Error = String;

    fn try_from(w: NormalizedFindingWire) -> Result<Self, Self::Error> {
        let expected = w.contract.domain.category();
        if let Some(category) = w.category.as_deref().filter(|c| *c != expected) {
            return Err(format!(
                "finding {}: category \"{category}\" does not name contract.domain \"{}\" \
                 (expected category \"{expected}\")",
                w.rule_id,
                w.contract.domain.as_str()
            ));
        }
        let expected = w.contract.rule_id();
        if w.rule_id != expected {
            return Err(format!(
                "finding {}: rule_id does not name contract source \"{}\" and check \"{}\" \
                 (expected rule_id \"{expected}\")",
                w.rule_id, w.contract.source, w.contract.check
            ));
        }
        if w.aggregation_key != w.rule_id {
            return Err(format!(
                "finding {}: aggregation_key \"{}\" differs from rule_id",
                w.rule_id, w.aggregation_key
            ));
        }
        Ok(Self {
            id: w.id,
            known: w.known,
            patterns: w.patterns,
            pattern_count: w.pattern_count,
            rule_id: w.rule_id,
            wcag_criterion: w.wcag_criterion,
            axe_id: w.axe_id,
            wcag_level: w.wcag_level,
            dimension: w.dimension,
            subcategory: w.subcategory,
            issue_class: w.issue_class,
            dimension_kind: Default::default(),
            subcategory_kind: Default::default(),
            issue_class_kind: Default::default(),
            severity: w.severity,
            user_impact: w.user_impact,
            technical_impact: w.technical_impact,
            score_impact: w.score_impact,
            report_visibility: Default::default(),
            aggregation_key: w.aggregation_key,
            title: w.title,
            description: w.description,
            help_url: w.help_url,
            understanding_url: w.understanding_url,
            occurrence_count: w.occurrence_count,
            priority_score: w.priority_score,
            confidence: w.confidence,
            false_positive_risk: w.false_positive_risk,
            verification: w.verification,
            assurance: w.assurance,
            complexity: w.complexity,
            complexity_reason: w.complexity_reason,
            complexity_kind: w.complexity_kind,
            expected_impact: w.expected_impact,
            expected_impact_kind: w.expected_impact_kind,
            bfsg_relevance: w.bfsg_relevance,
            remediation_priority: w.remediation_priority,
            occurrences: w.occurrences,
            origin: w.origin,
            providers: w.providers,
            observed_roles: w.observed_roles,
            contract: w.contract,
        })
    }
}

impl NormalizedFinding {
    /// `wcag` for accessibility rule findings, the domain name otherwise;
    /// derived from `contract.domain` (`FindingDomain::category`).
    pub fn category(&self) -> &'static str {
        self.contract.domain.category()
    }

    /// See [`is_bfsg_relevant_open`]: the one test for a legal flag.
    pub fn is_bfsg_relevant(&self) -> bool {
        is_bfsg_relevant_open(
            &self.bfsg_relevance,
            self.occurrence_count,
            &self.verification,
        )
    }

    /// A legal flag that reaches the consequences (verdict `fail_on_legal_flags`,
    /// risk score, risk level, Legal card tier): the one predicate
    /// ([`is_bfsg_relevant_open`]) plus a severity bar, High or Critical.
    /// Medium and Low findings are legally relevant and shown, counted in
    /// `legal_flags`, but do not by themselves fail a verdict or raise the risk
    /// (#952-2).
    pub fn is_severe_legal_flag(&self) -> bool {
        self.is_bfsg_relevant() && matches!(self.severity, Severity::Critical | Severity::High)
    }
}

/// The one definition of a "legally relevant finding" (#952-2): an occurring
/// finding whose BFSG/EAA relevance is high or medium and that is no longer
/// waiting on a manual check. Every count of legally relevant findings reads
/// it: `RiskAssessment.legal_flags` (JSON), the batch `summary.legal_flags`,
/// the baseline gate's `legal_flags`, the verdict reason, the management card,
/// the screen-reader BFSG callout and the "BFSG-/EAA-Relevanz" row of a
/// finding. What a flag *causes* (verdict, risk score and level, card tier)
/// reads the subset with severity High or Critical,
/// [`NormalizedFinding::is_severe_legal_flag`]. `bfsg_relevance` is derived from the rule (`derive_bfsg_relevance`):
/// high for a Level A criterion of High/Critical severity, medium for any other
/// Level A/AA criterion with a clause in EN 301 549, low otherwise (AAA,
/// convention rules, the retired 4.1.1). "Open" in the baseline sense (not
/// `known`) is the only further filter, applied by the baseline gate.
pub fn is_bfsg_relevant_open(
    bfsg_relevance: &str,
    occurrence_count: usize,
    verification: &str,
) -> bool {
    occurrence_count > 0
        && matches!(bfsg_relevance, "high" | "medium")
        && verification != "manual_review_recommended"
}

/// Strukturierte Darstellung des Score-Impacts für JSON/API-Verbraucher
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ScoreImpactData {
    pub base_penalty: f32,
    pub max_penalty: f32,
    pub scaling: String,
}

/// Kopie der ReportVisibility für Serialize-Kontext
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ReportVisibilityData {
    pub executive: bool,
    pub standard: bool,
    pub technical: bool,
}

impl From<&ReportVisibility> for ReportVisibilityData {
    fn from(rv: &ReportVisibility) -> Self {
        Self {
            executive: rv.executive,
            standard: rv.standard,
            technical: rv.technical,
        }
    }
}

impl Default for ReportVisibilityData {
    fn default() -> Self {
        Self {
            executive: true,
            standard: true,
            technical: true,
        }
    }
}

/// Detail eines einzelnen Vorkommens
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OccurrenceDetail {
    pub node_id: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selector: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix_suggestion: Option<String>,
    /// Raw outer HTML of the affected element
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub html_snippet: Option<String>,
    /// Concrete code fix — the corrected HTML
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_code: Option<String>,
    /// Viewport tags, e.g. "mobile-only", "desktop-only", "both-viewports"
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Machine-readable provenance for this occurrence (DOM path, computed
    /// measurements like contrast ratio, …) — mirrors `Violation::evidence`.
    /// Canonical English, JSON-safe (#406); additive JSON field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<crate::wcag::Evidence>,
    /// Cropped element screenshot (evidence-grade findings). In-memory only —
    /// never part of the JSON report or cache.
    #[serde(skip)]
    pub evidence_screenshot: Option<Vec<u8>>,
    /// Which viewport pass produced `evidence_screenshot`. In-memory only.
    #[serde(skip)]
    pub evidence_viewport: Option<&'static str>,
    /// The message as a function of the language, for findings outside the
    /// WCAG engine: the PDF re-derives `message` in the run language from it
    /// (#898, #406). In-memory only.
    #[serde(skip)]
    pub text: Option<crate::audit::finding_text::MessageText>,
    /// Where the element sits (#1109); present only for an element in a
    /// frame, absent (= `first_party`) for the main document.
    #[serde(
        default,
        skip_serializing_if = "crate::model::FindingOrigin::is_first_party"
    )]
    pub origin: crate::model::FindingOrigin,
    /// Known third-party provider of the cross-origin frame the element sits in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Host of the frame's source (its `src` attribute, else its document
    /// URL), for an element inside a frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_host: Option<String>,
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

/// Risk level — independent from score.
/// Score = quality level, Risk = operational/legal relevance.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum RiskLevel {
    #[default]
    Low,
    Medium,
    High,
    Critical,
}

impl std::fmt::Display for RiskLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RiskLevel::Low => write!(f, "Gering"),
            RiskLevel::Medium => write!(f, "Mittel"),
            RiskLevel::High => write!(f, "Hoch"),
            RiskLevel::Critical => write!(f, "Kritisch"),
        }
    }
}

impl RiskLevel {
    /// Localized label via the report I18n bundle.
    pub fn label_localized(&self, i18n: &crate::i18n::I18n) -> String {
        let key = match self {
            RiskLevel::Low => "risk-level-low",
            RiskLevel::Medium => "risk-level-medium",
            RiskLevel::High => "risk-level-high",
            RiskLevel::Critical => "risk-level-critical",
        };
        i18n.t(key)
    }
}

/// Risk assessment — computed separately from score.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RiskAssessment {
    /// Overall risk level
    pub level: RiskLevel,
    /// Numeric risk score 0–100 (higher = more risk)
    pub score: u32,
    /// Minimum score at which the current level is triggered
    pub threshold: u32,
    /// Module or factor primarily driving the risk level
    pub driven_by: String,
    /// Number of critical accessibility issues
    pub critical_issues: usize,
    /// Number of high-severity issues
    pub high_issues: usize,
    /// Number of distinct confirmed findings with BFSG/EAA relevance high or
    /// medium (`is_bfsg_relevant_open`), plus one when the screen-reader audit
    /// confirms a BFSG-violating high-severity blocker. The count every
    /// report surface shows.
    pub legal_flags: usize,
    /// The subset of `legal_flags` with severity High or Critical (and the
    /// screen-reader signal): the only part that feeds the verdict, the risk
    /// score and the risk level.
    #[serde(default)]
    pub severe_legal_flags: usize,
    /// Number of blocking interaction issues (buttons/forms without names)
    pub blocking_issues: usize,
    /// Subset of `blocking_issues` not operable by keyboard (WCAG 2.1.1).
    /// The rest lack an accessible name or role and stay operable.
    #[serde(default)]
    pub keyboard_blocking_issues: usize,
    /// Number of critical findings from the interactive journey layer.
    pub interactive_critical_issues: usize,
    /// Number of high-severity findings from the interactive journey layer.
    #[serde(default)]
    pub interactive_high_issues: usize,
    /// Human-readable risk summary
    pub summary: String,
}

impl RiskAssessment {
    /// Locale-aware risk summary. Falls back to the stored `summary` (German)
    /// for unknown locales.
    pub fn summary_for(&self, locale: &str) -> String {
        if locale != "en" {
            return self.summary.clone();
        }
        match self.level {
            // Breadth-driven vs. volume-driven Critical (#457).
            RiskLevel::Critical if self.severe_legal_flags >= 3 => format!(
                "Critical risk: {} WCAG Level A/AA violations with legal relevance (BFSG). {} blocking issues on interactive controls.",
                self.severe_legal_flags, self.blocking_issues
            ),
            RiskLevel::Critical => format!(
                "Critical risk: {} critical violations on interactive controls and content.",
                self.critical_issues
            ),
            RiskLevel::High => format!(
                "High risk: {} critical and {} severe issues. Users are actively excluded.",
                self.critical_issues, self.high_issues
            ),
            RiskLevel::Medium => {
                if self.interactive_critical_issues > 0 {
                    format!(
                        "Medium risk: {} critical interactive findings detected.",
                        self.interactive_critical_issues
                    )
                } else if self.interactive_high_issues > 0 {
                    format!(
                        "Medium risk: {} severe interactive findings detected.",
                        self.interactive_high_issues
                    )
                } else {
                    format!(
                        "Medium risk: {} severe issues detected. Limitations for certain user groups.",
                        self.high_issues + self.critical_issues
                    )
                }
            }
            RiskLevel::Low => {
                let notable = self.interactive_high_issues + self.interactive_critical_issues;
                if notable > 0 {
                    format!(
                        "Low risk: no critical violations — keyboard journey has {} requiring manual review.",
                        if notable == 1 { "1 notable finding".to_string() } else { format!("{notable} notable findings") }
                    )
                } else {
                    "Low risk: no critical violations — improvement potential remains.".to_string()
                }
            }
        }
    }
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

/// Explicit audit caveat or conflicting signal surfaced to downstream outputs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AuditFlag {
    pub kind: String,
    pub related_rule: Option<String>,
    pub source: String,
    pub message: String,
}

// Maximum selector-deduplicated occurrences stored per finding.
// occurrence_count always reflects the true total; this only caps what is
// serialized to keep JSON payloads compact.
const MAX_OCCURRENCES: usize = 5;

/// Evidence anchor of one WCAG violation: a selector, HTML snippet or
/// recorded evidence locates it; a page-level placeholder node id
/// (`"page"`, `"document"`) marks a document-wide check (#784).
fn wcag_anchor(v: &crate::wcag::Violation) -> OccurrenceAnchor {
    if v.selector.is_some() || v.html_snippet.is_some() || !v.evidence.is_empty() {
        OccurrenceAnchor::Element
    } else if crate::accessibility::is_page_level_placeholder_node_id(&v.node_id) {
        OccurrenceAnchor::Document
    } else {
        OccurrenceAnchor::Missing
    }
}

fn build_wcag_findings(violations: &[crate::wcag::Violation]) -> Vec<NormalizedFinding> {
    // One finding per rule: a violation's group is the id of the engine rule
    // that reported it, which is also the id of its taxonomy entry.
    let mut groups: HashMap<&str, Vec<&crate::wcag::Violation>> = HashMap::new();
    for v in violations {
        groups.entry(wcag_group_key(v)).or_default().push(v);
    }

    // Build normalized findings
    let findings: Vec<NormalizedFinding> = groups
        .into_iter()
        .map(|(rule_id, violations)| {
            let first = violations[0];
            let taxonomy_rule = RuleLookup::by_id(rule_id);

            use crate::taxonomy::{Dimension, IssueClass, Subcategory};
            let (
                tax_id,
                dimension_kind,
                subcategory_kind,
                issue_class_kind,
                dimension,
                subcategory,
                issue_class,
                user_impact,
                technical_impact,
                score_impact,
                visibility,
            ) = if let Some(rule) = taxonomy_rule {
                (
                    rule.id.to_string(),
                    rule.dimension,
                    rule.subcategory,
                    rule.issue_class,
                    // JSON carries the canonical English label; PDF re-derives
                    // the runtime-locale label from the *_kind fields.
                    rule.dimension.label(true).to_string(),
                    rule.subcategory.label(true).to_string(),
                    rule.issue_class.label(true).to_string(),
                    rule.user_impact(true),
                    rule.technical_impact(true),
                    ScoreImpactData {
                        base_penalty: rule.score_impact.base_penalty,
                        max_penalty: rule.score_impact.max_penalty,
                        scaling: match rule.score_impact.occurrence_scaling {
                            Scaling::Logarithmic => "logarithmic".to_string(),
                            Scaling::Linear => "linear".to_string(),
                            Scaling::Fixed => "fixed".to_string(),
                        },
                    },
                    ReportVisibilityData::from(&rule.report_visibility),
                )
            } else {
                (
                    format!("unknown.{}", rule_id),
                    Dimension::Accessibility,
                    Subcategory::ContentAlternatives,
                    IssueClass::Missing,
                    "Accessibility".to_string(),
                    "Unknown".to_string(),
                    "Unknown".to_string(),
                    String::new(),
                    String::new(),
                    ScoreImpactData {
                        base_penalty: 0.0,
                        max_penalty: 0.0,
                        scaling: "unknown".to_string(),
                    },
                    ReportVisibilityData::default(),
                )
            };

            // Deduplicate by selector: multiple DOM nodes that share an identical
            // CSS selector string collapse into a single representative occurrence,
            // unless the selector is shared by several elements and the excerpts
            // of the nodes differ (#1211).
            // occurrence_count still reflects the actual number of affected elements.
            // Capped at MAX_OCCURRENCES to keep JSON output compact; the true total
            // is always available via occurrence_count.
            let occurrence_count = violations.len();
            let mut seen_selectors = std::collections::HashSet::new();
            let mut occurrences: Vec<OccurrenceDetail> = violations
                .iter()
                .filter(|v| {
                    let key = v.selector.as_deref().unwrap_or(&v.node_id);
                    seen_selectors.insert((
                        key.to_string(),
                        v.is_dark_color_scheme(),
                        crate::wcag::types::locator_hint(&v.evidence, v.html_snippet.as_deref()),
                    ))
                })
                .take(MAX_OCCURRENCES)
                .map(|v| OccurrenceDetail {
                    node_id: v.node_id.clone(),
                    message: v.message.clone(),
                    selector: v.selector.clone(),
                    fix_suggestion: v.fix_suggestion.clone(),
                    html_snippet: v.html_snippet.clone(),
                    suggested_code: v.suggested_code.clone(),
                    tags: v.tags.clone(),
                    evidence: v.evidence.clone(),
                    evidence_screenshot: v.evidence_screenshot.clone(),
                    evidence_viewport: v.evidence_viewport,
                    text: None,
                    origin: v.origin,
                    provider: v.provider.clone(),
                    frame_host: v.frame_host.clone(),
                })
                .collect();
            // Deduplicate fix_suggestion: if all stored occurrences share the same
            // fix, suppress it from occurrences[1..] — it's readable from [0].
            if let Some(shared_fix) = occurrences.first().and_then(|o| o.fix_suggestion.clone()) {
                if occurrences[1..]
                    .iter()
                    .all(|o| o.fix_suggestion.as_deref() == Some(shared_fix.as_str()))
                {
                    for occ in &mut occurrences[1..] {
                        occ.fix_suggestion = None;
                    }
                }
            }
            // Prefer the violation's own axe/rule id over the taxonomy rule's
            // axe_id: a merged group can still contain violations from
            // several rule files sharing one taxonomy entry by design (see
            // `wcag_group_key`), and the taxonomy's axe_id is only ever
            // representative of ONE of them — reporting it regardless of
            // which check actually fired misattributes the finding for any
            // axe-parity consumer (SARIF, Studio) (#QA-011).
            let axe_id = first
                .rule_id
                .clone()
                .or_else(|| taxonomy_rule.and_then(|r| r.axe_id).map(String::from));
            // Use the max severity across all violation instances for this rule.
            // Rules deliberately use Low for minor sub-cases (e.g. empty lists, multiple h1);
            // the taxonomy severity is a classification label, not a floor override (#288).
            let severity = violations
                .iter()
                .map(|v| v.severity)
                .max()
                .unwrap_or(first.severity);
            let priority_score = calculate_priority_score(severity, occurrence_count, &tax_id);
            // Assurance from the rule's detection method and what the
            // occurrences of this page carry as evidence (#784).
            let assurance = AssuranceBasis {
                method: wcag_detection_method(&tax_id),
                evidence: evidence_quality(violations.iter().map(|&v| wcag_anchor(v))),
            };
            let derived = derive_assurance(assurance.method, assurance.evidence);
            let confidence = derived.confidence.to_string();
            let false_positive_risk = derived.false_positive_risk.to_string();
            let verification = derived.verification.to_string();
            // The complexity heuristic matches lowercased tokens that
            // historically saw the German labels; keep passing them so the
            // classification stays byte-for-byte identical.
            let issue_class_de = issue_class_kind.label(false);
            let (complexity, complexity_kind) =
                derive_complexity(occurrence_count, &tax_id, &issue_class_de);
            let complexity_reason = complexity_text(complexity_kind, true);
            let expected_impact_kind = derive_expected_impact(
                severity,
                occurrence_count,
                "wcag",
                first.level.to_string().as_str(),
            );
            let expected_impact = expected_impact_text(&expected_impact_kind, true);
            let bfsg_relevance = derive_bfsg_relevance(
                &tax_id,
                "wcag",
                &wcag_criterion_of(&first.rule),
                first.level.to_string().as_str(),
                severity,
            );
            let remediation_priority =
                derive_remediation_priority(severity, occurrence_count, &complexity);

            // Prefer the taxonomy title (canonical English) over the raw
            // rule_name from the WCAG engine — ensures JSON `title` and PDF
            // narrative refer to the same name (see issue #252). JSON stays
            // canonical English (#406); the PDF re-derives the localized title
            // from the taxonomy at render time.
            let display_title = taxonomy_rule
                .map(|r| r.title(true))
                .unwrap_or_else(|| first.rule_name.clone());

            let id = a11y_report::FindingId::new(&tax_id, std::iter::empty()).to_string();
            let contract = crate::audit::finding_contract::FindingContract::wcag(&tax_id, &id);
            // All occurrences, not the capped `occurrences` sample.
            let (patterns, pattern_count) = finding_patterns(
                &tax_id,
                violations
                    .iter()
                    .map(|v| v.selector.as_deref().unwrap_or("document")),
            );

            NormalizedFinding {
                known: false,
                id,
                patterns,
                pattern_count,
                rule_id: tax_id.clone(),
                wcag_criterion: wcag_criterion_of(&first.rule),
                axe_id,
                wcag_level: first.level.to_string(),
                dimension,
                subcategory,
                issue_class,
                dimension_kind,
                subcategory_kind,
                issue_class_kind,
                severity,
                user_impact,
                technical_impact,
                score_impact,
                report_visibility: visibility,
                aggregation_key: tax_id,
                title: display_title,
                description: first.message.clone(),
                help_url: taxonomy_rule.map(|r| crate::taxonomy::rule_doc_url(r.id)),
                understanding_url: first.help_url.clone(),
                occurrence_count,
                priority_score,
                confidence,
                false_positive_risk,
                verification,
                assurance,
                complexity,
                complexity_reason,
                complexity_kind,
                expected_impact,
                expected_impact_kind,
                bfsg_relevance,
                remediation_priority,
                occurrences,
                origin: FindingOrigin::of_occurrences(violations.iter().map(|v| v.origin)),
                providers: providers_of(violations.iter().map(|v| v.provider.as_deref())),
                observed_roles: if crate::audit::finding_titles::tallies_roles(rule_id) {
                    roles_of(violations.iter().map(|v| v.role.as_deref()))
                } else {
                    Default::default()
                },
                contract,
            }
        })
        .collect();

    findings
}

/// How many occurrences have each role; occurrences without a role are not
/// counted, so a tally that does not add up to the occurrence count is partial.
fn roles_of<'a>(
    roles: impl Iterator<Item = Option<&'a str>>,
) -> std::collections::BTreeMap<String, usize> {
    let mut tally = std::collections::BTreeMap::new();
    for role in roles.flatten() {
        *tally.entry(role.to_string()).or_insert(0) += 1;
    }
    tally
}

/// The distinct provider names of a finding's occurrences, sorted.
fn providers_of<'a>(providers: impl Iterator<Item = Option<&'a str>>) -> Vec<String> {
    providers
        .flatten()
        .map(str::to_string)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// How many of the aggregated batch findings are the batch's top actions:
/// `summary.top_actions` in the JSON, the PDF's top-actions table and its
/// action plan list the same ones (#1039).
pub const BATCH_TOP_ACTION_COUNT: usize = 8;

/// The findings of one page that count as actions of a batch: primary
/// findings. References and derived indicator findings stay on the page, not
/// in the batch action list (#780). A reference whose cause no primary finding
/// of the page carries is the page's only record of that cause and is listed:
/// the Mobile 44 px touch-target measurement when WCAG 2.5.8 (24 px) did not
/// fire (#1039).
pub(crate) fn batch_listed_findings(report: &NormalizedReport) -> Vec<&NormalizedFinding> {
    let charged: HashSet<&str> = report
        .findings
        .iter()
        .filter(|f| f.contract.is_primary())
        .map(|f| f.contract.cause.as_str())
        .collect();
    report
        .findings
        .iter()
        .filter(|f| {
            f.contract.is_primary()
                || (f.contract.scoring.effect
                    == crate::audit::finding_contract::ScoringEffect::Reference
                    && !charged.contains(f.contract.cause.as_str()))
        })
        .collect()
}

/// Aggregates the findings of a batch per rule, in `action_order` — the one
/// source for `top_actions` in the batch JSON and the top actions, finding
/// list and action plan in the batch PDF.
///
/// Each entry is the rule's finding with batch-wide `occurrence_count`,
/// `severity` and everything derived from them (priority, complexity,
/// expected impact), and the pages the rule occurs on, in batch order.
///
/// Severity is the highest any page reported, as within a page (#288). The
/// count-dependent fields are re-derived from the batch-wide count, so the
/// expected impact no longer quotes one page's count next to the batch reach.
/// A WCAG rule and an SEO check reporting the same defect under one title
/// appear once, as the WCAG finding, as in the single report.
pub fn aggregate_batch_findings(
    reports: &[NormalizedReport],
) -> Vec<(NormalizedFinding, Vec<String>)> {
    let mut aggregated: Vec<(NormalizedFinding, Vec<String>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for report in reports {
        for finding in batch_listed_findings(report) {
            match index.get(&finding.aggregation_key) {
                Some(&i) => {
                    let (entry, urls) = &mut aggregated[i];
                    entry.occurrence_count += finding.occurrence_count;
                    entry.severity = entry.severity.max(finding.severity);
                    entry.origin = FindingOrigin::of_occurrences([entry.origin, finding.origin]);
                    for provider in &finding.providers {
                        if !entry.providers.contains(provider) {
                            entry.providers.push(provider.clone());
                        }
                    }
                    entry.providers.sort();
                    for (role, count) in &finding.observed_roles {
                        *entry.observed_roles.entry(role.clone()).or_insert(0) += count;
                    }
                    if !urls.contains(&report.url) {
                        urls.push(report.url.clone());
                    }
                }
                None => {
                    index.insert(finding.aggregation_key.clone(), aggregated.len());
                    aggregated.push((finding.clone(), vec![report.url.clone()]));
                }
            }
        }
    }

    let wcag_titles: HashSet<String> = aggregated
        .iter()
        .filter(|(f, _)| f.category() == "wcag")
        .map(|(f, _)| f.title.trim().to_lowercase())
        .collect();
    aggregated.retain(|(f, _)| {
        f.category() == "wcag" || !wcag_titles.contains(&f.title.trim().to_lowercase())
    });

    for (finding, _) in &mut aggregated {
        rederive_count_dependent_fields(finding);
        let gain = batch_score_gain(reports, &finding.aggregation_key);
        set_score_gain(finding, gain);
    }
    aggregated.sort_by(|(a, _), (b, _)| crate::audit::prioritization::action_order(a, b));
    aggregated
}

/// The simulated gain of fixing a rule on every page of `reports` (#1169):
/// each page's score with its simulated gain for the rule (0 where the rule
/// does not occur), averaged and rounded the way the batch average is,
/// against the batch average. One page keeps its own gain. `None` when a
/// page carrying the rule has no simulated gain.
fn batch_score_gain(reports: &[NormalizedReport], aggregation_key: &str) -> Option<ScoreGain> {
    let mut page_gains = Vec::with_capacity(reports.len());
    for report in reports {
        let gain = match report
            .findings
            .iter()
            .find(|f| f.aggregation_key == aggregation_key)
        {
            None => None,
            Some(finding) => Some(*finding.expected_impact_kind.score_gain()?),
        };
        page_gains.push((report.score, gain));
    }
    if let [(_, gain)] = page_gains.as_slice() {
        return *gain;
    }
    let pages = page_gains.len() as f64;
    let mean = |with_gain: bool| -> u32 {
        let sum: f64 = page_gains
            .iter()
            .map(|(score, gain)| {
                let points = gain.filter(|_| with_gain).map_or(0, |g| g.accessibility);
                f64::from(score + points)
            })
            .sum();
        (sum / pages).round() as u32
    };
    Some(ScoreGain {
        accessibility: mean(true).saturating_sub(mean(false)),
        basis: ScoreGainBasis::SimulatedMean,
        capped_at: None,
    })
}

/// Puts the simulated score gain into a WCAG finding's expected impact and
/// re-bakes the canonical English sentence (#1169).
fn set_score_gain(finding: &mut NormalizedFinding, gain: Option<ScoreGain>) {
    if let ExpectedImpactKind::Wcag { score_gain, .. } = &mut finding.expected_impact_kind {
        *score_gain = gain;
        finding.expected_impact = expected_impact_text(&finding.expected_impact_kind, true);
    }
}

/// Re-derives what `build_wcag_findings`/`aggregate_seo_findings` compute
/// from severity and occurrence count, after both changed in aggregation.
fn rederive_count_dependent_fields(f: &mut NormalizedFinding) {
    let count = f.occurrence_count;
    let issue_class_de = if f.category() == "wcag" {
        f.issue_class_kind.label(false)
    } else {
        "issue".to_string()
    };
    f.priority_score = calculate_priority_score(f.severity, count, &f.rule_id);
    let (complexity, complexity_kind) = derive_complexity(count, &f.rule_id, &issue_class_de);
    f.complexity_reason = complexity_text(complexity_kind, true);
    f.complexity = complexity;
    f.complexity_kind = complexity_kind;
    f.expected_impact_kind = derive_expected_impact(f.severity, count, f.category(), &f.wcag_level);
    f.expected_impact = expected_impact_text(&f.expected_impact_kind, true);
    f.remediation_priority = derive_remediation_priority(f.severity, count, &f.complexity);
    f.bfsg_relevance = derive_bfsg_relevance(
        &f.rule_id,
        f.category(),
        &f.wcag_criterion,
        &f.wcag_level,
        f.severity,
    );
}

/// The taxonomy rule id a violation is grouped under: the id behind
/// `findings[].rule_id` and, hashed, `findings[].id`.
pub(crate) fn violation_rule_id(violation: &crate::wcag::Violation) -> String {
    let key = wcag_group_key(violation);
    RuleLookup::by_id(key)
        .map(|rule| rule.id.to_string())
        .unwrap_or_else(|| format!("unknown.{key}"))
}

pub(crate) fn wcag_group_key(violation: &crate::wcag::Violation) -> &str {
    // The engine rule's id keys the taxonomy. A violation without one (a
    // hand-built test fixture) keys by its raw WCAG criterion and has no
    // taxonomy entry.
    violation
        .rule_id
        .as_deref()
        .unwrap_or(violation.rule.as_str())
}

/// (title, technical_impact) for an SEO heading-issue type, in the requested
/// language. Single source of truth: the analysis bakes English (canonical JSON),
/// the PDF presentation re-derives German at render time (#406). The title is
/// the one of the issue type's `explanation-seo-headings-*` message, the
/// technical impact an `audit-heading-impact-*` message.
pub fn seo_heading_finding_text(
    issue_type: &str,
    en: bool,
    fallback_message: &str,
) -> (String, String) {
    let keys = match issue_type {
        "long_heading" => Some((
            "explanation-seo-headings-long-heading",
            "audit-heading-impact-long-heading",
        )),
        "missing_h1" => Some((
            "explanation-seo-headings-missing-h1",
            "audit-heading-impact-missing-h1",
        )),
        "multiple_h1" => Some((
            "explanation-seo-headings-multiple-h1",
            "audit-heading-impact-multiple-h1",
        )),
        "skipped_level" => Some((
            "explanation-seo-headings-skipped-level",
            "audit-heading-impact-skipped-level",
        )),
        "empty_heading" => Some((
            "explanation-seo-headings-empty-heading",
            "audit-heading-impact-empty-heading",
        )),
        "heading_aria_label_only" => Some((
            "audit-heading-title-heading-aria-label-only",
            "audit-heading-impact-heading-aria-label-only",
        )),
        "heading_accessible_name_mismatch" => Some((
            "audit-heading-title-heading-accessible-name-mismatch",
            "audit-heading-impact-heading-accessible-name-mismatch",
        )),
        "heading_single_char_spans" => Some((
            "audit-heading-title-heading-single-char-spans",
            "audit-heading-impact-heading-single-char-spans",
        )),
        "h1_no_title_overlap" => Some((
            "audit-heading-title-h1-no-title-overlap",
            "audit-heading-impact-h1-no-title-overlap",
        )),
        _ => None,
    };
    match keys {
        Some((title, technical_impact)) => (
            crate::i18n::text(title, en),
            crate::i18n::text(technical_impact, en),
        ),
        None => (issue_type.replace('_', " "), fallback_message.to_string()),
    }
}

fn filter_aria_hidden_interactive(
    interactive_findings: &mut Vec<InteractiveFinding>,
    findings: &[NormalizedFinding],
    wcag_violations: &[crate::wcag::Violation],
) {
    let mut aria_hidden_selectors: std::collections::HashSet<String> = wcag_violations
        .iter()
        .filter(|v| v.rule_id.as_deref() == Some("keyboard/hidden-focusable"))
        .filter_map(|v| v.selector.clone())
        .collect();

    aria_hidden_selectors.extend(
        findings
            .iter()
            .filter(|f| f.rule_id == "keyboard/hidden-focusable")
            .flat_map(|f| f.occurrences.iter().filter_map(|o| o.selector.clone())),
    );

    if aria_hidden_selectors.is_empty() {
        return;
    }

    fn normalize_selector(sel: &str) -> String {
        let mut normalized = String::new();
        let mut chars = sel.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '.' {
                while let Some(&next_c) = chars.peek() {
                    if next_c.is_alphanumeric() || next_c == '-' || next_c == '_' {
                        chars.next();
                    } else {
                        break;
                    }
                }
            } else if c.is_alphabetic() {
                let mut tag = String::new();
                tag.push(c);
                while let Some(&next_c) = chars.peek() {
                    if next_c.is_alphanumeric() || next_c == '-' || next_c == '_' {
                        tag.push(chars.next().unwrap());
                    } else {
                        break;
                    }
                }
                if chars.peek() == Some(&'#') {
                    // discard tag prefix before ID
                } else {
                    normalized.push_str(&tag);
                }
            } else if c == ' ' {
                let is_around_gt = normalized.ends_with('>') || chars.peek() == Some(&'>');
                if !is_around_gt {
                    normalized.push(' ');
                }
            } else {
                normalized.push(c);
            }
        }
        normalized.trim().replace(" >", ">").replace("> ", ">")
    }

    fn extract_selector_from_message(message: &str) -> Option<String> {
        let start_idx = message.find('(')?;
        let mut depth = 0;
        let mut end_idx = None;
        for (i, c) in message[start_idx..].char_indices() {
            if c == '(' {
                depth += 1;
            } else if c == ')' {
                depth -= 1;
                if depth == 0 {
                    end_idx = Some(start_idx + i);
                    break;
                }
            }
        }
        let mut sel = &message[start_idx + 1..end_idx?];
        if let Some(colon_idx) = sel.find(": display:") {
            sel = &sel[..colon_idx];
        } else if let Some(colon_idx) = sel.find(": visibility:") {
            sel = &sel[..colon_idx];
        } else if let Some(colon_idx) = sel.find(": opacity:") {
            sel = &sel[..colon_idx];
        }
        Some(sel.trim().to_string())
    }

    let normalized_aria_hidden_selectors: std::collections::HashSet<String> = aria_hidden_selectors
        .iter()
        .map(|s| normalize_selector(s))
        .collect();

    interactive_findings.retain(|inf| {
        if inf.category == "HiddenFocusable" {
            if let Some(sel) = extract_selector_from_message(&inf.message) {
                let norm_sel = normalize_selector(&sel);
                !normalized_aria_hidden_selectors.iter().any(|s| {
                    norm_sel == *s
                        || norm_sel.ends_with(&format!(">{}", s))
                        || s.ends_with(&format!(">{}", norm_sel))
                })
            } else {
                true
            }
        } else {
            true
        }
    });
}

/// Normalisiert einen rohen AuditReport.
///
/// - Gruppert Violations nach Regel-ID
/// - Reichert mit Taxonomie-Feldern an (via RuleLookup)
/// - Berechnet Grade aus korrigiertem Score
pub(crate) fn normalize<'a>(report: &'a AuditReport) -> AuditContext<'a> {
    let violations = &report.accessibility.wcag_results.violations;

    let seo_reports_lang = report
        .discoverability
        .seo
        .as_ref()
        .is_some_and(|s| s.technical.has_lang);
    let had_311 = violations.iter().any(|v| v.rule == "3.1.1");

    let mut findings = build_wcag_findings(violations);

    let mut interactive_findings = report.interactive_findings.clone();
    filter_aria_hidden_interactive(&mut interactive_findings, &findings, violations);
    let removed_interactive = report.interactive_findings.len() - interactive_findings.len();

    let screen_reader = report
        .screen_reader_audit
        .as_ref()
        .map(crate::screen_reader::ScreenReaderSummary::from_report);

    // Every other domain joins the same finding set under the shared
    // contract; the inventory accounts for each collected problem (#780).
    let (domain_findings, finding_inventory) =
        crate::audit::finding_contract::build_domain_findings(
            report,
            &interactive_findings,
            removed_interactive,
            screen_reader.as_ref(),
            MAX_OCCURRENCES,
        );
    findings.extend(domain_findings);

    findings.sort_by(crate::audit::prioritization::action_order);

    // A dual-viewport score is the blend of the viewport scores, capped once
    // over the union of both viewports' findings (a barrier in one viewport
    // bounds the page, #1242). A single-viewport score is final already
    // (`calculate_score` applied the cap); it is only held to the caps again.
    let score = match report.viewport_scores.as_ref() {
        Some(viewports) => AccessibilityScorer::cap_aggregated_score(
            viewports.weighted_accessibility(),
            violations,
        ),
        None => AccessibilityScorer::bound_score(
            AccessibilityScorer::displayed_score(report.accessibility.score),
            violations,
        ),
    };

    // What each WCAG rule is worth: the score re-run without its violations
    // (#1169). Only the persisted violations go in, so a replay of the
    // snapshot states the same gains as the fresh run.
    let dual_viewport = report.viewport_scores.is_some();
    for finding in findings.iter_mut().filter(|f| f.category() == "wcag") {
        let gain = AccessibilityScorer::simulate_gain(violations, dual_viewport, score, |v| {
            wcag_group_key(v) == finding.rule_id
        });
        set_score_gain(finding, gain);
    }

    // Severity counts — only WCAG findings count (not SEO findings).
    // `severity_counts` zählt Findings (eine Zeile pro Regel/Severity),
    // `occurrence_counts` zählt Element-Occurrences (Summe aller betroffenen Elemente).
    let wcag_findings: Vec<_> = findings.iter().filter(|f| f.category() == "wcag").collect();
    let severity_counts = SeverityCounts {
        critical: wcag_findings
            .iter()
            .filter(|f| f.severity == Severity::Critical)
            .count(),
        high: wcag_findings
            .iter()
            .filter(|f| f.severity == Severity::High)
            .count(),
        medium: wcag_findings
            .iter()
            .filter(|f| f.severity == Severity::Medium)
            .count(),
        low: wcag_findings
            .iter()
            .filter(|f| f.severity == Severity::Low)
            .count(),
        total: wcag_findings.len(),
    };
    let occurrence_counts = SeverityCounts {
        critical: wcag_findings
            .iter()
            .filter(|f| f.severity == Severity::Critical)
            .map(|f| f.occurrence_count)
            .sum(),
        high: wcag_findings
            .iter()
            .filter(|f| f.severity == Severity::High)
            .map(|f| f.occurrence_count)
            .sum(),
        medium: wcag_findings
            .iter()
            .filter(|f| f.severity == Severity::Medium)
            .map(|f| f.occurrence_count)
            .sum(),
        low: wcag_findings
            .iter()
            .filter(|f| f.severity == Severity::Low)
            .map(|f| f.occurrence_count)
            .sum(),
        total: wcag_findings.iter().map(|f| f.occurrence_count).sum(),
    };

    // Vulnerable JS libraries (Best Practices) count as security findings.
    // The penalty is applied to the Security module score so that XSS/RCE-level
    // library issues move the security signal — not just an informational entry.
    let vuln_security_penalty: u32 = report
        .best_practices
        .as_ref()
        .map(|bp| {
            bp.vulnerable_libraries
                .vulnerable
                .iter()
                .map(|v| match v.severity.as_str() {
                    "high" => 15,
                    "medium" => 8,
                    _ => 3,
                })
                .sum::<u32>()
                .min(30)
        })
        .unwrap_or(0);

    let module_scores =
        build_module_scores(report, score, &occurrence_counts, vuln_security_penalty);

    // Viewport blending belongs inside Accessibility. Each independent module
    // then contributes exactly once at the published product weight. Nesting
    // separately normalized viewport averages changed those effective weights.
    let site_quality_score = weighted_site_quality_score(&module_scores);
    let score_calculation_method = "module_weighted".to_string();
    let score_breakdown = None;

    // The grade describes the subject of the report: accessibility.
    //
    // It used to hang off `site_quality_score` (#233). That moved the headline away
    // from what the tool is for: an accessibility score of 20 appeared on the
    // cover as a site-quality 39, because Performance 45, Mobile 80 and SEO 65
    // pulled it up. It now reads the accessibility score, the number the
    // report is about.
    //
    // The weighted `site_quality_score` remains in the report as a labelled
    // secondary value, with the weight basis it was computed over.
    let grade = AccessibilityScorer::calculate_grade(score as f32).to_string();

    let mut audit_flags = Vec::new();
    if report.accessibility.execution.quality.qualified_results {
        audit_flags.push(AuditFlag {
            kind: "incomplete_audit".to_string(),
            related_rule: None,
            source: "audit.execution".to_string(),
            message: format!(
                "Audit coverage is {:?}: {} rule checks failed and {} modules were partial or failed. Scores only describe the successfully measured scope.",
                report.accessibility.execution.quality.status,
                report.accessibility.execution.quality.failed_rule_checks,
                report.accessibility.execution.quality.partial_or_failed_modules,
            ),
        });
    }
    // Side checks that got no answer qualify neither the audit nor its
    // module; they are named here so the report says exactly which check is
    // missing and why (#895).
    let mut unanswered_side_checks: Vec<(&str, &str)> = Vec::new();
    for run in &report.accessibility.execution.module_runs {
        for sub in &run.subchecks {
            if crate::audit::collection::is_side_check(&sub.subcheck)
                && sub.state.is_some_and(|state| state.is_gap())
                && !unanswered_side_checks
                    .iter()
                    .any(|(id, _)| *id == sub.subcheck)
            {
                unanswered_side_checks.push((
                    sub.subcheck.as_str(),
                    sub.reason_code.as_deref().unwrap_or("no_reason"),
                ));
            }
        }
    }
    if !unanswered_side_checks.is_empty() {
        audit_flags.push(AuditFlag {
            kind: "side_check_unanswered".to_string(),
            related_rule: None,
            source: unanswered_side_checks
                .iter()
                .map(|(id, _)| *id)
                .collect::<Vec<_>>()
                .join(","),
            message: format!(
                "Side checks without an answer: {}. The audited page itself was measured in full; only these checks have no result.",
                unanswered_side_checks
                    .iter()
                    .map(|(id, reason)| format!("{id} ({reason})"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        });
    }
    if seo_reports_lang && had_311 {
        audit_flags.push(AuditFlag {
            kind: "conflicting_signal".to_string(),
            related_rule: Some("3.1.1".to_string()),
            source: "seo.technical.has_lang".to_string(),
            message: "SEO detected a language declaration while WCAG still reported 3.1.1. The finding remains in the report and should be verified against the rendered DOM.".to_string(),
        });
    }
    if let Some(ref vs) = report.viewport_scores {
        let desktop_a11y = vs.desktop.accessibility as i32;
        let mobile_a11y = vs.mobile.accessibility as i32;
        let gap = (desktop_a11y - mobile_a11y).abs();
        if gap >= 20 {
            let (higher, lower, higher_score, lower_score) = if desktop_a11y >= mobile_a11y {
                ("Desktop", "Mobile", desktop_a11y, mobile_a11y)
            } else {
                ("Mobile", "Desktop", mobile_a11y, desktop_a11y)
            };
            audit_flags.push(AuditFlag {
                kind: "viewport_gap".to_string(),
                related_rule: None,
                source: "viewport_scores.accessibility".to_string(),
                message: format!(
                    "{higher} scored {higher_score}, {lower} scored {lower_score} — a {gap}-point gap suggests {lower}-specific rendering differences (e.g. lazy-loaded components, injected markup, or different DOM paths) rather than a site-wide failure.",
                ),
            });
        }
    }

    // Consent banner flag
    if report.consent_banner_detected {
        let msg = if report.consent_banner_dismissed {
            format!(
                "Consent banner detected and automatically dismissed{}. Audit results reflect the page content after consent.",
                report.consent_banner_cmp.as_ref().map(|c| format!(" ({})", c)).unwrap_or_default()
            )
        } else {
            format!(
                "Consent banner detected{} — audit performed without consent. Accessibility and SEO results may be incomplete. Recommendation: use --dismiss-consent.",
                report.consent_banner_cmp.as_ref().map(|c| format!(" ({})", c)).unwrap_or_default()
            )
        };
        audit_flags.push(AuditFlag {
            kind: "consent_banner".to_string(),
            related_rule: None,
            source: "browser.consent".to_string(),
            message: msg,
        });

        // Consent-wall artifact heuristic: more violations than analyzed nodes is a
        // strong signal that the AXTree captured the consent dialog DOM rather than
        // actual page content.
        if !report.consent_banner_dismissed {
            let violation_count: usize = report.accessibility.wcag_results.violations.len();
            if report.accessibility.nodes_analyzed > 0
                && violation_count > report.accessibility.nodes_analyzed
            {
                audit_flags.push(AuditFlag {
                    kind: "consent_wall_artifact".to_string(),
                    related_rule: None,
                    source: "browser.consent".to_string(),
                    message: format!(
                        "Possible consent wall artifact: {} violations with only {} analyzed nodes. \
                         Scores may be measuring the consent dialog rather than the actual page content. \
                         Recommendation: re-run the audit with --dismiss-consent.",
                        violation_count, report.accessibility.nodes_analyzed
                    ),
                });
            }
        }
    }

    // Skip-link functional failure: static bypass_blocks check passes when a skip link
    // exists, but the journey may find that it does not actually move focus. If the
    // journey detected a broken skip link and no static bypass_blocks violation was
    // raised, emit an audit_flag to surface the discrepancy explicitly.
    let has_broken_skip_link = interactive_findings
        .iter()
        .any(|f| f.category == "SkipLink");
    let has_bypass_blocks_violation = findings.iter().any(|f| f.rule_id == "headings/none");
    if has_broken_skip_link && !has_bypass_blocks_violation {
        audit_flags.push(AuditFlag {
            kind: "bypass_blocks_untested".to_string(),
            related_rule: Some("headings/none".to_string()),
            source: "a11y_journey.skip_link".to_string(),
            message: "A skip link is present (WCAG 2.4.1 static check passed) but the \
                journey found it does not move keyboard focus to the target. The page \
                effectively fails WCAG 2.4.1 — verify and fix the skip-link target."
                .to_string(),
        });
    }

    // ── Risk Assessment (independent from score) ──────────────────
    let risk = compute_risk_assessment(
        &findings,
        &occurrence_counts,
        &interactive_findings,
        screen_reader.as_ref(),
        score,
        site_quality_score,
    );

    // The findings baseline (#930) marks the known findings; the verdict
    // reads the inputs that remain without them.
    let baseline = report.run_context.baseline.as_ref().map(|page| {
        crate::audit::baseline::classify(
            page,
            report
                .run_context
                .decision_profile
                .baseline_digest
                .as_deref()
                .unwrap_or_default(),
            &mut findings,
            |open| {
                let open_risk = compute_risk_assessment(
                    open,
                    &occurrence_counts,
                    &interactive_findings,
                    screen_reader.as_ref(),
                    score,
                    site_quality_score,
                );
                (
                    open_risk.legal_flags,
                    open_risk.severe_legal_flags,
                    open_risk.blocking_issues,
                    open_risk.keyboard_blocking_issues,
                )
            },
        )
    });

    let security_category_scores = report
        .security
        .as_ref()
        .map(|s| {
            crate::security::calculate_security_category_scores(&s.issues)
                .into_iter()
                .map(|(category, score)| SecurityCategoryScoreEntry {
                    name: category.label(true).to_string(),
                    category_kind: category,
                    score,
                })
                .collect()
        })
        .unwrap_or_default();

    let normalized_data = NormalizedReport {
        url: report.url.clone(),
        wcag_level: report.wcag_level,
        timestamp: report.timestamp,
        duration_ms: report.duration_ms,
        nodes_analyzed: report.accessibility.nodes_analyzed,
        score,
        grade,
        findings,
        finding_inventory,
        decision: crate::audit::verdict::VerdictResult::undecided(),
        baseline,
        severity_counts,
        occurrence_counts,
        accessibility_assessments: normalize_assessments(&report.accessibility.wcag_results),
        rule_outcomes: report.accessibility.wcag_results.rule_outcomes.clone(),
        execution: report.accessibility.execution.clone(),
        module_scores,
        site_quality_score,
        security_category_scores,
        risk,
        principle_coverage: AccessibilityScorer::calculate_execution_coverage(
            &report.accessibility.wcag_results,
        ),
        audit_flags,
        consent_privacy: report.consent_privacy.clone(),
        has_screenshots: report.page_screenshots.is_some(),
        viewport_scores: report.viewport_scores.clone(),
        score_calculation_method,
        score_breakdown,
        interactive_findings,
        accessibility_journey: report.accessibility_journey.clone(),
        screen_reader,
        interpretation: None,
    };
    let mut ctx = AuditContext {
        normalized: normalized_data,
        raw_dual_viewport: report.dual_viewport.as_ref(),
        raw_performance: report.performance.as_ref(),
        raw_performance_desktop: report
            .dual_viewport
            .as_ref()
            .and_then(|d| d.desktop.performance.as_ref()),
        raw_seo: report.discoverability.seo.as_ref(),
        raw_security: report.security.as_ref(),
        raw_html_conform: report.html_conform.as_ref(),
        raw_mobile: report.experience.mobile.as_ref(),
        #[cfg(feature = "experimental")]
        raw_ux: report.ux.as_ref(),
        #[cfg(feature = "experimental")]
        raw_journey: report.journey.as_ref(),
        raw_privacy: report.experience.privacy.as_ref(),
        raw_visual: report.experience.visual.as_ref(),
        #[cfg(feature = "experimental")]
        raw_source_quality: report.discoverability.source_quality.as_ref(),
        #[cfg(feature = "experimental")]
        raw_ai_visibility: report.discoverability.ai_visibility.as_ref(),
        raw_tech_stack: report.discoverability.tech_stack.as_ref(),
        #[cfg(feature = "experimental")]
        raw_content_visibility: report.discoverability.content_visibility.as_ref(),
        raw_wcag: &report.accessibility.wcag_results,
        raw_patterns: report.patterns.as_ref(),
        raw_throttled_performance: &report.throttled_performance,
        raw_best_practices: report.best_practices.as_ref(),
        #[cfg(feature = "experimental")]
        raw_commerce: report.commerce.as_ref(),
        #[cfg(feature = "experimental")]
        raw_experimental: &report.experimental,
    };
    ctx.normalized.interpretation = Some(Interpretation::from_context(&ctx));
    // Last: the decision reads the finished report, under the profile the
    // run declared (#781).
    ctx.normalized.decision = crate::audit::verdict::compute_verdict(
        &ctx.normalized,
        &report.run_context.decision_profile,
    );
    ctx
}

/// The WCAG criterion a violation belongs to. A few page rules (e.g.
/// `aria/attribute-prohibited`) carry their own slug in `Violation::rule` instead of
/// a criterion; the taxonomy maps those, so `wcag_criterion` never holds a
/// rule slug.
pub(crate) fn wcag_criterion_of(rule: &str) -> String {
    crate::taxonomy::criterion_for_rule(rule).unwrap_or_else(|| rule.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wcag::{Violation, WcagResults};

    #[test]
    fn site_quality_score_is_the_weighted_average_rounded_to_the_nearest_point() {
        let entry =
            |name, score, contributes| ModuleScoreEntry::new(name, score, "measured", contributes);
        // Accessibility 40 and Performance 20: (100*40 + 91*20) / 60 = 97.0
        assert_eq!(
            weighted_site_quality_score(&[
                entry("Accessibility", 100, true),
                entry("Performance", 91, true)
            ]),
            97
        );
        // (100*40 + 90*20) / 60 = 96.67, rounds up
        assert_eq!(
            weighted_site_quality_score(&[
                entry("Accessibility", 100, true),
                entry("Performance", 90, true)
            ]),
            97
        );
        // (100*40 + 93*20) / 60 = 97.67 would truncate to 97 and round to 98
        assert_eq!(
            weighted_site_quality_score(&[
                entry("Accessibility", 100, true),
                entry("Performance", 93, true)
            ]),
            98
        );
        // An indicator without weight does not move the average.
        assert_eq!(
            weighted_site_quality_score(&[entry("Accessibility", 80, true), entry("UX", 0, false)]),
            80
        );
    }

    /// Occurrences of one rule form one finding with one id; two rules are
    /// two findings, even when they report the same criterion (#780, #918).
    #[test]
    fn checks_of_one_rule_form_one_finding() {
        let mut results = WcagResults::new();
        for (axe, selector) in [
            ("buttons/name-missing", "button.x"),
            ("buttons/name-missing", "button.y"),
            ("links/name-missing", "a.icon"),
        ] {
            results.add_violation(
                Violation::new(
                    "4.1.2",
                    "Name, Role, Value",
                    crate::model::WcagLevel::A,
                    Severity::High,
                    "control has no accessible name",
                    selector,
                )
                .with_rule_id(axe)
                .with_selector(selector),
            );
        }
        let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
        let n = normalize(&report).normalized;
        let rows: Vec<_> = n
            .findings
            .iter()
            .filter(|f| f.rule_id == "buttons/name-missing")
            .collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].occurrence_count, 2);
        assert_eq!(rows[0].pattern_count, 2);
        assert_eq!(
            n.findings
                .iter()
                .filter(|f| f.rule_id == "links/name-missing")
                .count(),
            1
        );
        n.validate().unwrap();
    }

    /// #1169: an action's score gain is the score of the report without the
    /// rule's violations, computed by the same normalization, minus the
    /// report's score; the batch states the gain of the average score.
    #[test]
    fn score_gain_is_the_score_of_the_report_without_the_rule() {
        let violation = |criterion: &str, rule: &str, severity: Severity, selector: &str| {
            Violation::new(
                criterion,
                criterion,
                crate::model::WcagLevel::A,
                severity,
                "m",
                selector,
            )
            .with_rule_id(rule)
            .with_selector(selector)
        };
        let all = [
            violation("1.1.1", "images/alt-missing", Severity::Critical, "img.a"),
            violation("4.1.2", "buttons/name-missing", Severity::High, "button.x"),
            violation("4.1.2", "buttons/name-missing", Severity::High, "button.y"),
            violation("2.4.4", "links/generic-name", Severity::Medium, "a.more"),
        ];
        let normalized = |keep: &dyn Fn(&Violation) -> bool| {
            let mut results = WcagResults::new();
            for v in all.iter().filter(|v| keep(v)) {
                results.add_violation(v.clone());
            }
            let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
            normalize(&report).normalized
        };
        let page = normalized(&|_| true);
        for rule in [
            "images/alt-missing",
            "buttons/name-missing",
            "links/generic-name",
        ] {
            let finding = page.findings.iter().find(|f| f.rule_id == rule).unwrap();
            let gain = finding.expected_impact_kind.score_gain().unwrap();
            let without = normalized(&|v| v.rule_id.as_deref() != Some(rule));
            assert_eq!(gain.accessibility, without.score - page.score, "{rule}");
            assert!(
                finding
                    .expected_impact
                    .contains("If only this action is done"),
                "{}",
                finding.expected_impact
            );
        }
        // The critical finding bounds the page below 49 (on a gradient, #1226);
        // removing another rule leaves the bound.
        assert!(page.score < 49, "{}", page.score);
        let buttons = page
            .findings
            .iter()
            .find(|f| f.rule_id == "buttons/name-missing")
            .unwrap();
        assert_eq!(
            buttons.expected_impact_kind.score_gain().unwrap().capped_at,
            Some(49)
        );

        // Batch: the page above and a clean one. The gain of the average
        // score is the average with each page's gain, against the average.
        let clean = normalized(&|_| false);
        let batch = [page.clone(), clean.clone()];
        let aggregated = aggregate_batch_findings(&batch);
        let (finding, _) = aggregated
            .iter()
            .find(|(f, _)| f.rule_id == "images/alt-missing")
            .unwrap();
        let gain = finding.expected_impact_kind.score_gain().unwrap();
        let page_gain = page
            .findings
            .iter()
            .find(|f| f.rule_id == "images/alt-missing")
            .unwrap()
            .expected_impact_kind
            .score_gain()
            .unwrap()
            .accessibility;
        let mean = |a: u32, b: u32| (f64::from(a + b) / 2.0).round() as u32;
        assert_eq!(
            gain.accessibility,
            mean(page.score + page_gain, clean.score) - mean(page.score, clean.score)
        );
        assert_eq!(gain.basis, crate::audit::ScoreGainBasis::SimulatedMean);
        assert!(finding.expected_impact.contains("on every page"));
    }

    /// #937: `category` is derived from `contract.domain`. The JSON keeps it
    /// between `pattern_count` and `rule_id`; reading accepts it absent and
    /// rejects one that names another domain.
    #[test]
    fn category_follows_the_contract_domain_in_json() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "1.1.1",
                "Non-text Content",
                crate::model::WcagLevel::A,
                Severity::High,
                "image has no alt",
                "img.hero",
            )
            .with_rule_id("images/alt-missing")
            .with_selector("img.hero"),
        );
        let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
        let finding = normalize(&report)
            .normalized
            .findings
            .into_iter()
            .find(|f| f.rule_id == "images/alt-missing")
            .unwrap();
        assert_eq!(finding.category(), "wcag");

        let json = serde_json::to_string(&finding).unwrap();
        assert!(
            json.contains(r#""pattern_count":1,"category":"wcag","rule_id":"images/alt-missing""#),
            "{json}"
        );
        let back: NormalizedFinding = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), json);

        let absent = json.replace(r#""category":"wcag","#, "");
        let back: NormalizedFinding = serde_json::from_str(&absent).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), json);

        let foreign = json.replace(r#""category":"wcag""#, r#""category":"seo""#);
        let err = serde_json::from_str::<NormalizedFinding>(&foreign)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains(
                r#"category "seo" does not name contract.domain "accessibility" (expected category "wcag")"#
            ),
            "{err}"
        );
    }

    /// #929: `help_url` is the rule's page on the project site whatever the
    /// rule itself names; the rule's own reference (the W3C Understanding
    /// page, or nothing) moves to `understanding_url`.
    #[test]
    fn help_url_is_the_rule_page_and_the_reference_is_kept_apart() {
        let mut results = WcagResults::new();
        for (axe, understanding) in [
            (
                "images/alt-missing",
                Some("https://www.w3.org/WAI/WCAG22/Understanding/non-text-content.html"),
            ),
            ("buttons/name-missing", None),
        ] {
            let mut v = Violation::new(
                "4.1.2",
                "Name, Role, Value",
                crate::model::WcagLevel::A,
                Severity::High,
                "x",
                "n1",
            )
            .with_rule_id(axe)
            .with_selector("x");
            v.help_url = understanding.map(str::to_string);
            results.add_violation(v);
        }
        let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
        let n = normalize(&report).normalized;
        let find = |id: &str| n.findings.iter().find(|f| f.rule_id == id).unwrap();
        assert_eq!(
            find("images/alt-missing").help_url.as_deref(),
            Some("https://casoon.github.io/auditmysite/rules/images/alt-missing/")
        );
        assert_eq!(
            find("images/alt-missing").understanding_url.as_deref(),
            Some("https://www.w3.org/WAI/WCAG22/Understanding/non-text-content.html")
        );
        assert_eq!(
            find("buttons/name-missing").help_url.as_deref(),
            Some("https://casoon.github.io/auditmysite/rules/buttons/name-missing/")
        );
        assert_eq!(find("buttons/name-missing").understanding_url, None);
    }

    /// #784 counter-case: the same rule id with different evidence. A
    /// located missing alt is confirmed and a legal flag; one whose element
    /// could not be located (real AX node id, no selector, no evidence) asks
    /// for review and raises no flag. The old derivation looked only at the
    /// rule id and confirmed both.
    #[test]
    fn same_wcag_rule_with_different_evidence_differs_in_assurance() {
        let finding = |selector: Option<&str>| {
            let mut v = Violation::new(
                "1.1.1",
                "Non-text Content",
                WcagLevel::A,
                Severity::High,
                "no alt",
                "42",
            )
            .with_rule_id("images/alt-missing");
            if let Some(s) = selector {
                v = v.with_selector(s);
            }
            let mut results = WcagResults::new();
            results.add_violation(v);
            let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
            let n = normalize(&report).normalized;
            n.validate().unwrap();
            n.findings.into_iter().next().unwrap()
        };
        let located = finding(Some("img.hero"));
        let unlocated = finding(None);
        assert_eq!(located.rule_id, unlocated.rule_id);
        assert_eq!(located.assurance.evidence, EvidenceQuality::Located);
        assert_eq!(located.confidence, "very_high");
        assert_eq!(located.verification, "automatically_confirmed");
        assert!(located.is_bfsg_relevant());
        assert_eq!(unlocated.assurance.evidence, EvidenceQuality::Unlocated);
        assert_eq!(unlocated.confidence, "medium");
        assert_eq!(unlocated.verification, "manual_review_recommended");
        assert!(!unlocated.is_bfsg_relevant());
    }

    /// A page-level check (placeholder node id) is a document observation:
    /// confirmed, at `high` rather than `very_high` confidence.
    #[test]
    fn document_wide_wcag_finding_is_confirmed_at_high_confidence() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "3.1.1",
                "Language of Page",
                WcagLevel::A,
                Severity::High,
                "no lang",
                "page",
            )
            .with_rule_id("document/lang-missing"),
        );
        let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
        let f = normalize(&report)
            .normalized
            .findings
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(f.assurance.evidence, EvidenceQuality::Document);
        assert_eq!(f.confidence, "high");
        assert_eq!(f.verification, "automatically_confirmed");
    }

    /// The page rules that emit their own slug as `Violation::rule` still land
    /// on their WCAG criterion (a report once showed
    /// `wcag_criterion: "aria-prohibited-attr"`).
    #[test]
    fn slug_page_rules_normalize_to_their_criterion() {
        for slug in ["aria/attribute-prohibited", "keyboard/hidden-focusable"] {
            assert_eq!(wcag_criterion_of(slug), "4.1.2", "{slug}");
        }
    }

    /// #922, #952-2: the legal flag covers Level A and Level AA (BFSG and
    /// EN 301 549 require AA) at any severity, automatically confirmed, within
    /// EN 301 549.
    #[test]
    fn legal_flag_covers_level_a_and_aa_high_confirmed() {
        let flag =
            |criterion: &str, level: WcagLevel, severity: Severity, selector: Option<&str>| {
                let mut v = Violation::new(criterion, "x", level, severity, "x", "42");
                if let Some(sel) = selector {
                    v = v.with_selector(sel);
                }
                let mut results = WcagResults::new();
                results.add_violation(v);
                let report =
                    AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
                let n = normalize(&report).normalized;
                let f = n.findings.into_iter().next().unwrap();
                (f.is_bfsg_relevant(), n.risk.legal_flags)
            };
        // Positive: AA High contrast, AA Critical, A High.
        assert_eq!(
            flag("1.4.3", WcagLevel::AA, Severity::High, Some("p.x")),
            (true, 1)
        );
        assert_eq!(
            flag("1.4.3", WcagLevel::AA, Severity::Critical, Some("p.x")),
            (true, 1)
        );
        assert_eq!(
            flag("1.1.1", WcagLevel::A, Severity::High, Some("img.x")),
            (true, 1)
        );
        // A WCAG-2.2 AA criterion (2.5.8) has clause 9.2.5.8 in EN 301 549
        // V4.1.1, so it flags like any other AA criterion (#923).
        assert_eq!(
            flag("2.5.8", WcagLevel::AA, Severity::High, Some("a.x")),
            (true, 1)
        );
        // Severity does not matter: a confirmed Level A/AA finding of any
        // severity has relevance medium or high (#952-2).
        assert_eq!(
            flag("1.4.3", WcagLevel::AA, Severity::Medium, Some("p.x")),
            (true, 1)
        );
        assert_eq!(
            flag("1.1.1", WcagLevel::A, Severity::Low, Some("img.x")),
            (true, 1)
        );
        // Negative: AA High that still needs a manual check (no located
        // element), AAA High, and the retired 4.1.1 Parsing, which is void
        // (9.4.1.1) in EN 301 549 V4.1.1.
        assert_eq!(
            flag("1.4.3", WcagLevel::AA, Severity::High, None),
            (false, 0)
        );
        assert_eq!(
            flag("2.3.3", WcagLevel::AAA, Severity::High, Some("div.x")),
            (false, 0)
        );
        assert_eq!(
            flag("4.1.1", WcagLevel::A, Severity::High, Some("div.x")),
            (false, 0)
        );
    }

    /// #952-2: the severity bar sits on top of the one predicate. A confirmed
    /// Level A/AA finding of any severity is counted in `legal_flags`; only
    /// High/Critical ones are `severe_legal_flags`, which feed the verdict and
    /// the risk score and level.
    #[test]
    fn severity_bar_splits_the_shown_count_from_its_consequences() {
        let counts = |severity: Severity| {
            let mut results = WcagResults::new();
            results.add_violation(
                Violation::new("1.4.3", "x", WcagLevel::AA, severity, "x", "42")
                    .with_selector("p.x"),
            );
            let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
            let n = normalize(&report).normalized;
            (n.risk.legal_flags, n.risk.severe_legal_flags)
        };
        assert_eq!(counts(Severity::Critical), (1, 1));
        assert_eq!(counts(Severity::High), (1, 1));
        assert_eq!(counts(Severity::Medium), (1, 0));
        assert_eq!(counts(Severity::Low), (1, 0));
    }

    /// #704: a display-convention rule is only anchored to 1.1.1; it must
    /// not raise a legal flag or count as highly BFSG-relevant, while a real
    /// 1.1.1 finding of the same severity still does.
    #[test]
    fn display_convention_rules_are_not_legal_flags() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "1.1.1",
                "Display modes: text layer reachable",
                WcagLevel::A,
                Severity::High,
                "hidden",
                "div#desc",
            )
            .with_rule_id("display/text-hidden")
            .with_tags(vec!["best-practice".into()]),
        );
        let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
        let norm = normalize(&report).normalized;
        let finding = &norm.findings[0];
        assert_eq!(finding.rule_id, "display/text-hidden");
        assert_eq!(finding.bfsg_relevance, "low");
        assert!(!finding.is_bfsg_relevant());
        assert_eq!(norm.risk.legal_flags, 0);

        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "1.1.1",
                "Non-text Content",
                WcagLevel::A,
                Severity::High,
                "Missing alt",
                "n1",
            )
            .with_rule_id("images/alt-missing"),
        );
        let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
        let norm = normalize(&report).normalized;
        assert_eq!(norm.findings[0].bfsg_relevance, "high");
        assert_eq!(norm.risk.legal_flags, 1);
    }

    /// #712: `reduced_motion` (2.3.3) ist AAA — ausserhalb von EN 301 549,
    /// also weder rechtliches Signal noch hohe BFSG-Relevanz, auch bei
    /// hoher Schwere.
    #[test]
    fn aaa_reduced_motion_is_not_a_legal_flag() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "2.3.3",
                "Animation from Interactions",
                WcagLevel::AAA,
                Severity::High,
                "motion",
                "stylesheet",
            )
            .with_rule_id("motion/reduced-motion-ignored"),
        );
        let report = AuditReport::new("https://example.com".into(), WcagLevel::AAA, results, 1);
        let norm = normalize(&report).normalized;
        let finding = &norm.findings[0];
        assert_eq!(finding.rule_id, "motion/reduced-motion-ignored");
        assert_eq!(finding.wcag_level, "AAA");
        assert_eq!(finding.bfsg_relevance, "low");
        assert!(!finding.is_bfsg_relevant());
        assert_eq!(norm.risk.legal_flags, 0);
    }

    /// #711, #713: `title`-only description and a description that repeats
    /// the name land in their own taxonomy rules, not in 1.4.13 or
    /// `interactive_name.missing`, and as best practice they raise no legal
    /// flag even at High severity.
    #[test]
    fn best_practice_name_rules_have_own_taxonomy_and_no_legal_flag() {
        for (axe_id, taxonomy_id) in [
            ("names/title-only", "names/title-only"),
            (
                "names/description-duplicates-name",
                "names/description-duplicates-name",
            ),
        ] {
            let mut results = WcagResults::new();
            results.add_violation(
                Violation::new("4.1.2", "x", WcagLevel::A, Severity::High, "x", "n1")
                    .with_rule_id(axe_id)
                    .with_tags(vec!["best-practice".into()]),
            );
            let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
            let norm = normalize(&report).normalized;
            let finding = &norm.findings[0];
            assert_eq!(finding.rule_id, taxonomy_id, "{axe_id}");
            assert_eq!(finding.wcag_criterion, "4.1.2", "{axe_id}");
            assert_eq!(finding.bfsg_relevance, "low", "{axe_id}");
            assert!(!finding.is_bfsg_relevant(), "{axe_id}");
            assert_eq!(norm.risk.legal_flags, 0, "{axe_id}");
        }
    }

    /// a11y-rules 0.24.1: a zoom limit between 200 % and 500 % meets 1.4.4
    /// and is a best practice — it may raise neither a legal flag nor more
    /// than low BFSG relevance (a corporate site, `maximum-scale=2`).
    #[test]
    fn viewport_scale_limit_is_a_best_practice() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new("1.4.4", "x", WcagLevel::AA, Severity::High, "x", "n1")
                .with_rule_id("zoom/viewport-scale-limited")
                .with_tags(vec!["best-practice".into()]),
        );
        let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
        let norm = normalize(&report).normalized;
        let finding = &norm.findings[0];
        assert_eq!(finding.rule_id, "zoom/viewport-scale-limited");
        assert_eq!(finding.bfsg_relevance, "low");
        assert!(!finding.is_bfsg_relevant());
    }

    /// 2.0 finding model: a finding is one rule on one page; its id comes
    /// from the rule alone. Its patterns carry ids that are the same for the
    /// same rule and pattern on any page, whatever the order.
    #[test]
    fn finding_and_pattern_ids_are_stable() {
        let page = |selectors: &[&str]| {
            let mut results = WcagResults::new();
            for selector in selectors {
                results.add_violation(
                    Violation::new("4.1.2", "x", WcagLevel::A, Severity::High, "x", "n")
                        .with_rule_id("buttons/name-missing")
                        .with_selector(selector.to_string()),
                );
            }
            let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
            normalize(&report).normalized.findings[0].clone()
        };
        let a = page(&["nav > a.toggle-1", "footer a.icon", "footer a.icon"]);
        let b = page(&["nav > a.toggle-7", "footer a.icon"]);
        assert!(a.id.starts_with("F-") && a.id.len() == 10, "{}", a.id);
        assert_eq!(a.id, b.id, "finding id depends on the rule only");
        assert_eq!(a.pattern_count, 2);
        assert_eq!(a.patterns[0].selector, "footer a.icon");
        assert_eq!(a.patterns[0].occurrence_count, 2);
        let toggle = |f: &NormalizedFinding| {
            f.patterns
                .iter()
                .find(|p| p.selector.starts_with("nav"))
                .map(|p| p.id.clone())
                .expect("toggle pattern")
        };
        assert!(toggle(&a).starts_with("RC-"));
        assert_eq!(toggle(&a), toggle(&b), "same pattern on two pages");
        assert_eq!(
            toggle(&a),
            a11y_report::RootCauseId::new(&a.rule_id, "nav > a.toggle-3").to_string()
        );
    }

    #[test]
    fn test_normalize_empty() {
        let report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        );
        let norm = normalize(&report);

        assert_eq!(norm.normalized.score, 100);
        assert_eq!(norm.normalized.grade, "A");
        assert!(norm.normalized.findings.is_empty());
        assert_eq!(norm.normalized.severity_counts.total, 0);
    }

    #[test]
    fn test_normalize_groups_by_rule() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "1.1.1",
                "Non-text Content",
                WcagLevel::A,
                Severity::High,
                "Missing alt 1",
                "n1",
            )
            .with_rule_id("images/alt-missing"),
        );
        results.add_violation(
            Violation::new(
                "1.1.1",
                "Non-text Content",
                WcagLevel::A,
                Severity::High,
                "Missing alt 2",
                "n2",
            )
            .with_rule_id("images/alt-missing"),
        );
        results.add_violation(
            Violation::new(
                "2.4.4",
                "Link Purpose",
                WcagLevel::A,
                Severity::Medium,
                "Unclear link",
                "n3",
            )
            .with_rule_id("links/generic-name"),
        );

        let report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            results,
            100,
        );
        let norm = normalize(&report);

        assert_eq!(norm.normalized.findings.len(), 2);
        let alt = norm
            .normalized
            .findings
            .iter()
            .find(|f| f.wcag_criterion == "1.1.1")
            .unwrap();
        assert_eq!(alt.occurrence_count, 2);
        assert!(alt.priority_score > 0.0);
        assert_eq!(alt.occurrences.len(), 2);
        assert_eq!(alt.dimension, "Accessibility");
        assert!(!alt.rule_id.is_empty());
    }

    #[test]
    fn test_normalize_taxonomy_fields() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "1.1.1",
                "Non-text Content",
                WcagLevel::A,
                Severity::High,
                "Missing alt",
                "n1",
            )
            .with_rule_id("images/alt-missing"),
        );

        let report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            results,
            100,
        );
        let norm = normalize(&report);

        let finding = &norm.normalized.findings[0];
        assert_eq!(finding.rule_id, "images/alt-missing");
        assert_eq!(finding.dimension, "Accessibility");
        assert_eq!(finding.subcategory, "Content & Alternatives");
        assert_eq!(finding.issue_class, "Missing");
        assert!(finding.score_impact.base_penalty > 0.0);
        assert!(finding.score_impact.max_penalty >= finding.score_impact.base_penalty);
        assert!(!finding.score_impact.scaling.is_empty());
        assert!(!finding.user_impact.is_empty());
        // JSON-stored finding text must be canonical English (#406).
        assert_eq!(finding.title, "Missing alternative text on images");
        assert_eq!(
            finding.user_impact,
            "Screen reader users receive no image information."
        );
        assert!(
            finding.technical_impact.contains("no alt attribute"),
            "{}",
            finding.technical_impact
        );
        // Guard: no German diacritics leak into the canonical-English JSON.
        for field in [
            &finding.title,
            &finding.user_impact,
            &finding.technical_impact,
        ] {
            assert!(
                !field.chars().any(|c| "äöüÄÖÜß".contains(c)),
                "canonical-English JSON field contains German diacritics: {field}"
            );
        }
    }

    #[test]
    fn test_frame_title_keeps_wcag_412_and_specific_taxonomy() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "4.1.2",
                "Frame title",
                WcagLevel::A,
                Severity::High,
                "Iframe is missing an accessible name",
                "iframe:nth-of-type(1)",
            )
            .with_rule_id("frames/name-missing"),
        );
        results.add_violation(
            Violation::new(
                "2.4.1",
                "Bypass Blocks",
                WcagLevel::A,
                Severity::High,
                "No bypass mechanism found",
                "document",
            )
            .with_rule_id("headings/none"),
        );

        let report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            results,
            100,
        );
        let norm = normalize(&report);

        let frame = norm
            .normalized
            .findings
            .iter()
            .find(|f| f.rule_id == "frames/name-missing")
            .expect("frame-title finding should keep its own taxonomy rule");
        assert_eq!(frame.wcag_criterion, "4.1.2");
        assert_eq!(frame.axe_id.as_deref(), Some("frames/name-missing"));

        assert!(norm
            .normalized
            .findings
            .iter()
            .any(|f| f.rule_id == "headings/none"));
    }

    #[test]
    fn test_dom_parity_rules_keep_specific_taxonomy() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "3.2.2",
                "On Input",
                WcagLevel::A,
                Severity::Medium,
                "Form has input controls but no explicit submit button",
                "form",
            )
            .with_rule_id("forms/no-submit"),
        );
        results.add_violation(
            Violation::new(
                "1.3.1",
                "Landmark Main Present",
                WcagLevel::A,
                Severity::High,
                "Page has no main landmark",
                "document",
            )
            .with_rule_id("landmarks/main-missing"),
        );
        results.add_violation(
            Violation::new(
                "1.3.1",
                "Landmark Unique",
                WcagLevel::A,
                Severity::Medium,
                "Multiple navigation landmarks share the same accessible name",
                "nav",
            )
            .with_rule_id("landmarks/not-unique"),
        );

        let report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            results,
            100,
        );
        let norm = normalize(&report);

        let form = norm
            .normalized
            .findings
            .iter()
            .find(|f| f.rule_id == "forms/no-submit")
            .expect("form-no-submit finding should keep its own taxonomy rule");
        assert_eq!(form.wcag_criterion, "3.2.2");
        assert_eq!(form.axe_id.as_deref(), Some("forms/no-submit"));

        assert!(norm
            .normalized
            .findings
            .iter()
            .any(|f| f.rule_id == "landmarks/main-missing"
                && f.axe_id.as_deref() == Some("landmarks/main-missing")));
        assert!(norm
            .normalized
            .findings
            .iter()
            .any(|f| f.rule_id == "landmarks/not-unique"
                && f.axe_id.as_deref() == Some("landmarks/not-unique")));
    }

    #[test]
    fn test_normalize_severity_counts() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new("1.1.1", "Alt", WcagLevel::A, Severity::High, "Err", "n1")
                .with_rule_id("images/alt-missing"),
        );
        results.add_violation(
            Violation::new("1.1.1", "Alt", WcagLevel::A, Severity::High, "Err", "n2")
                .with_rule_id("images/alt-missing"),
        );
        results.add_violation(
            Violation::new(
                "2.4.4",
                "Link",
                WcagLevel::A,
                Severity::Medium,
                "Warn",
                "n3",
            )
            .with_rule_id("links/generic-name"),
        );

        let report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            results,
            100,
        );
        let norm = normalize(&report);

        // severity_counts: 2 distinct findings (one per rule + severity).
        assert_eq!(norm.normalized.severity_counts.high, 1);
        assert_eq!(norm.normalized.severity_counts.medium, 1);
        assert_eq!(norm.normalized.severity_counts.total, 2);

        // occurrence_counts: 3 element occurrences (2 for 1.1.1 + 1 for 2.4.4).
        assert_eq!(norm.normalized.occurrence_counts.high, 2);
        assert_eq!(norm.normalized.occurrence_counts.medium, 1);
        assert_eq!(norm.normalized.occurrence_counts.total, 3);
    }

    #[test]
    fn critical_interactive_finding_raises_risk_without_wcag_counts() {
        let mut report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        );
        report.interactive_findings.push(InteractiveFinding {
            category: "FocusTrap".to_string(),
            kind: InteractiveFindingKind::FocusTrapEscaped,
            maps_to_finding: None,
            severity: Severity::Critical,
            journey: "modal".to_string(),
            before_snapshot_label: None,
            after_snapshot_label: None,
            message: "Modal has no focus trap.".to_string(),
            fix_suggestion: None,
            values: InteractiveFindingValues::default(),
            uncertainty: None,
        });

        let norm = normalize(&report);

        assert_eq!(norm.normalized.risk.level, RiskLevel::Medium);
        assert_eq!(norm.normalized.severity_counts.total, 0);
        assert_eq!(norm.normalized.score, 100);
        assert_eq!(norm.normalized.risk.interactive_critical_issues, 1);
    }

    #[test]
    fn high_interactive_finding_raises_risk_without_wcag_counts() {
        let mut report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        );
        report.interactive_findings.push(InteractiveFinding {
            category: "SkipLink".to_string(),
            kind: InteractiveFindingKind::SkipLinkFocusNotMoved,
            maps_to_finding: None,
            severity: Severity::High,
            journey: "skip-link".to_string(),
            before_snapshot_label: None,
            after_snapshot_label: None,
            message: "Skip link is present but does not move focus to the target.".to_string(),
            fix_suggestion: None,
            values: InteractiveFindingValues::default(),
            uncertainty: None,
        });

        let norm = normalize(&report);

        assert_eq!(norm.normalized.risk.level, RiskLevel::Medium);
        assert_eq!(norm.normalized.risk.score, 5);
        assert_eq!(norm.normalized.risk.interactive_high_issues, 1);
        assert_eq!(norm.normalized.severity_counts.total, 0);
        assert_eq!(norm.normalized.score, 100);
    }

    #[test]
    fn test_normalize_lang_conflict_flag_keeps_finding() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "3.1.1",
                "Language",
                WcagLevel::A,
                Severity::High,
                "Missing lang",
                "n1",
            )
            .with_rule_id("document/lang-missing"),
        );

        let mut report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            results,
            100,
        );
        // Without SEO data — 3.1.1 should remain
        let norm_no_seo = normalize(&report);
        assert_eq!(norm_no_seo.normalized.findings.len(), 1);
        assert!(norm_no_seo.normalized.audit_flags.is_empty());

        // With SEO indicating has_lang — 3.1.1 should remain but be marked as a conflicting signal
        report.discoverability.seo = Some(crate::seo::SeoAnalysis {
            technical: crate::seo::TechnicalSeo {
                has_lang: true,
                ..Default::default()
            },
            ..Default::default()
        });
        let norm_with_seo = normalize(&report);
        assert_eq!(norm_with_seo.normalized.findings.len(), 1);
        assert_eq!(
            norm_with_seo.normalized.score,
            report.accessibility.score.round() as u32
        );
        assert_eq!(norm_with_seo.normalized.audit_flags.len(), 1);
        assert_eq!(
            norm_with_seo.normalized.audit_flags[0]
                .related_rule
                .as_deref(),
            Some("3.1.1")
        );
    }

    #[test]
    fn test_score_consistency() {
        let mut results = WcagResults::new();
        // A non-legal, non-blocking violation (Level AA, Low severity).
        results.add_violation(
            Violation::new(
                "1.4.3",
                "Contrast",
                WcagLevel::AA,
                Severity::Low,
                "Low contrast",
                "n1",
            )
            .with_rule_id("contrast/text-insufficient"),
        );

        let report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            results,
            100,
        );
        let norm = normalize(&report);

        // The grade describes the accessibility score (#233).
        let expected_grade = AccessibilityScorer::calculate_grade(norm.normalized.score as f32);
        assert_eq!(norm.normalized.grade, expected_grade);
    }

    #[test]
    fn test_normalize_with_best_practices_produces_module_entry() {
        use crate::best_practices::{
            BestPracticesAnalysis, ConsoleErrorsAnalysis, VulnerableLibrariesAnalysis,
        };

        let mut report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        );
        report.best_practices = Some(BestPracticesAnalysis {
            console_errors: ConsoleErrorsAnalysis {
                errors: vec![],
                warnings: vec![],
                error_count: 0,
                warning_count: 0,
                collected: true,
            },
            vulnerable_libraries: VulnerableLibrariesAnalysis {
                detected: vec![],
                vulnerable: vec![],
                has_vulnerabilities: false,
                duplicate_libraries: vec![],
                checked: true,
            },
            score: 90,
        });

        let norm = normalize(&report);

        let bp_entry = norm
            .normalized
            .module_scores
            .iter()
            .find(|m| m.name == "Best Practices");
        assert!(
            bp_entry.is_some(),
            "Best Practices module score must be present"
        );
        let entry = bp_entry.unwrap();
        assert_eq!(entry.score, 90);
        assert!(!entry.contributes_to_site_quality_score);

        assert!(
            norm.raw_best_practices.is_some(),
            "raw_best_practices must be passed through"
        );
    }

    /// A Best Practices run where neither collector worked keeps its
    /// default 100 in the raw payload but is marked `not_measured`, and one
    /// failed collector alone still counts as measured (partial).
    #[test]
    fn best_practices_without_any_collection_is_not_measured() {
        use crate::best_practices::{
            BestPracticesAnalysis, ConsoleErrorsAnalysis, VulnerableLibrariesAnalysis,
        };

        let analysis = |collected: bool, checked: bool| BestPracticesAnalysis {
            console_errors: ConsoleErrorsAnalysis {
                errors: vec![],
                warnings: vec![],
                error_count: 0,
                warning_count: 0,
                collected,
            },
            vulnerable_libraries: VulnerableLibrariesAnalysis {
                detected: vec![],
                vulnerable: vec![],
                has_vulnerabilities: false,
                duplicate_libraries: vec![],
                checked,
            },
            score: 100,
        };
        let measurement = |collected: bool, checked: bool| {
            let mut report = AuditReport::new(
                "https://example.com".to_string(),
                WcagLevel::AA,
                WcagResults::new(),
                100,
            );
            report.best_practices = Some(analysis(collected, checked));
            normalize(&report)
                .normalized
                .module_scores
                .iter()
                .find(|m| m.name == "Best Practices")
                .unwrap()
                .measurement_type
                .clone()
        };

        assert_eq!(measurement(false, false), "not_measured");
        assert_eq!(measurement(true, false), "measured");
        assert_eq!(measurement(true, true), "measured");
    }

    /// Older reports have no `collected`/`checked` and stay
    /// measured when read back.
    #[test]
    fn best_practices_from_old_json_counts_as_measured() {
        let old = serde_json::json!({
            "console_errors": {"errors": [], "warnings": [], "error_count": 0, "warning_count": 0},
            "vulnerable_libraries": {"detected": [], "vulnerable": [], "has_vulnerabilities": false},
            "score": 100
        });
        let bp: crate::best_practices::BestPracticesAnalysis = serde_json::from_value(old).unwrap();
        assert!(!bp.is_unmeasured());
        assert!(bp.console_errors.collected && bp.vulnerable_libraries.checked);
    }

    /// #902-2: the band stored next to the Security score is the same
    /// finding-corrected band the PDF prints next to the number, not the bare
    /// score band ("95 (Verbesserungswürdig)" next to JSON "Excellent").
    #[test]
    fn security_module_band_follows_the_finding_corrected_band() {
        use crate::security::{
            HeaderTier, SecurityAnalysis, SecurityHeaders, SecurityIssue, SslInfo,
        };
        let mut report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        );
        let analysis = |issues: Vec<SecurityIssue>| SecurityAnalysis {
            score: 95,
            grade: "A".to_string(),
            headers: SecurityHeaders::default(),
            ssl: SslInfo::default(),
            issues,
            protection: Default::default(),
            sourcemap_leaks: Default::default(),
            fetch: Default::default(),
            recommendations: vec![],
        };
        let band_of = |report: &AuditReport| {
            let norm = normalize(report).normalized;
            norm.module_scores
                .iter()
                .find(|m| m.name == "Security")
                .map(|m| m.band.clone())
                .expect("security entry")
        };

        report.security = Some(analysis(vec![]));
        assert_eq!(band_of(&report), "Excellent");

        report.security = Some(analysis(vec![SecurityIssue {
            header: "Content-Security-Policy".to_string(),
            issue_type: "unsafe_inline_script".to_string(),
            message: "unsafe-inline".to_string(),
            severity: Severity::High,
            tier: HeaderTier::Baseline,
            values: Default::default(),
            score_deduction: 0,
        }]));
        assert_eq!(band_of(&report), "Needs improvement");
    }

    #[test]
    fn test_vulnerable_libraries_reduce_security_score() {
        use crate::best_practices::{
            BestPracticesAnalysis, ConsoleErrorsAnalysis, VulnerableLibrariesAnalysis,
            VulnerableLibrary,
        };
        use crate::security::{SecurityAnalysis, SecurityHeaders, SslInfo};

        let mut report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        );
        report.security = Some(SecurityAnalysis {
            score: 80,
            grade: "B".to_string(),
            headers: SecurityHeaders::default(),
            ssl: SslInfo::default(),
            issues: vec![],
            protection: Default::default(),
            sourcemap_leaks: Default::default(),
            fetch: Default::default(),
            recommendations: vec![],
        });
        report.best_practices = Some(BestPracticesAnalysis {
            console_errors: ConsoleErrorsAnalysis {
                errors: vec![],
                warnings: vec![],
                error_count: 0,
                warning_count: 0,
                collected: true,
            },
            vulnerable_libraries: VulnerableLibrariesAnalysis {
                detected: vec![],
                vulnerable: vec![
                    VulnerableLibrary {
                        name: "jQuery".to_string(),
                        version: "1.11.3".to_string(),
                        severity: "high".to_string(),
                        description: "XSS".to_string(),
                        safe_version: "3.5.0+".to_string(),
                        advisories: vec![],
                        exploitability: Default::default(),
                    },
                    VulnerableLibrary {
                        name: "Lodash".to_string(),
                        version: "4.17.20".to_string(),
                        severity: "medium".to_string(),
                        description: "Prototype pollution".to_string(),
                        safe_version: "4.17.21+".to_string(),
                        advisories: vec![],
                        exploitability: Default::default(),
                    },
                ],
                has_vulnerabilities: true,
                duplicate_libraries: vec![],
                checked: true,
            },
            score: 60,
        });

        let norm = normalize(&report);

        let sec_entry = norm
            .normalized
            .module_scores
            .iter()
            .find(|m| m.name == "Security");
        assert!(sec_entry.is_some());
        // high=15 + medium=8 = 23 penalty; 80 - 23 = 57
        assert_eq!(sec_entry.unwrap().score, 57);
    }

    #[test]
    fn test_performance_results_new_fields_serialize() {
        use crate::performance::{PerformanceGrade, PerformanceScore, WebVitals};

        let perf = PerformanceResults {
            vitals: WebVitals::default(),
            score: PerformanceScore {
                overall: 80,
                grade: PerformanceGrade::Gold,
                lcp_score: None,
                fcp_score: None,
                cls_score: None,
                interactivity_score: None,
                si_score: None,
                metrics_available: 0,
                size_penalty: None,
                js_penalty: None,
                request_penalty: None,
                dom_penalty: None,
                is_capped: None,
                partial: false,
            },
            render_blocking: None,
            content_weight: None,
            third_party: None,
            critical_chain: None,
            minification: None,
            animations: None,
            coverage: None,
            measurement_warnings: vec![],
            runs: 1,
            stability: Default::default(),
        };

        let json = serde_json::to_string(&perf).expect("PerformanceResults must serialize");
        // New optional fields are skip_serializing_if = "Option::is_none" so they should be absent
        assert!(!json.contains("\"third_party\""));
        assert!(!json.contains("\"minification\""));
        assert!(!json.contains("\"coverage\""));
        assert!(!json.contains("\"animations\""));
        assert!(!json.contains("\"measurement_warnings\""));
        assert!(json.contains("\"score\""));
    }

    #[test]
    fn failed_scoring_collection_makes_the_module_partial_and_non_contributing() {
        // #777: SEO computed without its image inventory is no measured
        // score. It stays visible as partial but leaves the site-quality score,
        // and the contract rejects any report that still counts it.
        let seo = crate::seo::SeoAnalysis {
            score: 40,
            ..Default::default()
        };
        let mut report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        )
        .with_seo(seo);
        report
            .accessibility
            .execution
            .module_runs
            .push(crate::audit::ModuleRun {
                module: "seo".into(),
                status: crate::audit::ExecutionStatus::Partial,
                subchecks: vec![crate::audit::collection::CollectionRecord {
                    collector: "seo.image_efficiency".into(),
                    module: "seo".into(),
                    state: crate::audit::collection::CollectionState::Failed,
                    method: crate::audit::collection::CollectionMethod::JavaScript,
                    method_version: 1,
                    scoring: true,
                    reason_code: Some("evaluation_failed".into()),
                    gaps: vec![],
                }
                .into()],
                ..Default::default()
            });

        let norm = normalize(&report).normalized;
        let seo = norm
            .module_scores
            .iter()
            .find(|m| m.name == "SEO")
            .expect("SEO entry");
        assert_eq!(seo.measurement_type, "partial");
        assert!(!seo.contributes_to_site_quality_score);
        assert_eq!(
            norm.site_quality_score, 100,
            "SEO 40 must not pull the site-quality score down"
        );

        let mut counted = norm.clone();
        if let Some(m) = counted.module_scores.iter_mut().find(|m| m.name == "SEO") {
            m.measurement_type = "measured".into();
            m.contributes_to_site_quality_score = true;
        }
        let errors = counted.validate().unwrap_err();
        assert!(
            errors.to_string().contains("collection_gap_scored"),
            "{errors}"
        );

        // Replay: the stored raw report keeps the collection state, so a
        // re-normalized report is partial again (#777).
        let stored = serde_json::to_string(&report).unwrap();
        let replayed: AuditReport = serde_json::from_str(&stored).unwrap();
        let subcheck = &replayed.accessibility.execution.module_runs[0].subchecks[0];
        assert_eq!(
            subcheck.state,
            Some(crate::audit::collection::CollectionState::Failed)
        );
        assert!(subcheck.is_scoring_gap());
        let renormalized = normalize(&replayed).normalized;
        assert_eq!(renormalized.site_quality_score, norm.site_quality_score);
    }

    /// #777: the score validation covers every scored module, not only SEO,
    /// Security, Mobile and Performance. A lost scoring collection of Best
    /// Practices or HTML Conformance must not leave a measured score.
    #[test]
    fn lost_scoring_collection_is_checked_for_every_scored_module() {
        use crate::audit::collection::{CollectionMethod, CollectionRecord, CollectionState};
        let console = || crate::best_practices::console_errors::ConsoleErrorsAnalysis {
            errors: vec![],
            warnings: vec![],
            error_count: 0,
            warning_count: 0,
            collected: true,
        };
        let libraries = || crate::best_practices::vulnerable_libs::VulnerableLibrariesAnalysis {
            detected: vec![],
            vulnerable: vec![],
            has_vulnerabilities: false,
            duplicate_libraries: vec![],
            checked: true,
        };
        let html_conform = crate::html_conform::HtmlConformAnalysis {
            score: 30,
            checked: true,
            error_count: 0,
            warning_count: 0,
            info_count: 0,
            distinct_defect_count: 0,
            findings: vec![],
            raw_html: None,
        };
        let best_practices = crate::best_practices::BestPracticesAnalysis {
            console_errors: console(),
            vulnerable_libraries: libraries(),
            score: 40,
        };
        for (module, score_name, collector, report) in [
            (
                "html_conform",
                "HTML Conformance",
                "html_conform.document",
                AuditReport::new(
                    "https://example.com".to_string(),
                    WcagLevel::AA,
                    WcagResults::new(),
                    100,
                )
                .with_html_conform(html_conform),
            ),
            (
                "best_practices",
                "Best Practices",
                "best_practices.console",
                AuditReport::new(
                    "https://example.com".to_string(),
                    WcagLevel::AA,
                    WcagResults::new(),
                    100,
                )
                .with_best_practices(best_practices),
            ),
        ] {
            let mut report = Box::new(report);
            report
                .accessibility
                .execution
                .module_runs
                .push(crate::audit::ModuleRun {
                    module: module.into(),
                    status: crate::audit::ExecutionStatus::Partial,
                    subchecks: vec![CollectionRecord {
                        collector: collector.into(),
                        module: module.into(),
                        state: CollectionState::Failed,
                        method: CollectionMethod::JavaScript,
                        method_version: 1,
                        scoring: true,
                        reason_code: Some("evaluation_failed".into()),
                        gaps: vec![],
                    }
                    .into()],
                    ..Default::default()
                });
            let norm = normalize(&report).normalized;
            let entry = norm
                .module_scores
                .iter()
                .find(|m| m.name == score_name)
                .unwrap_or_else(|| panic!("{score_name} entry"));
            assert_ne!(entry.measurement_type, "measured", "{score_name}");
            assert!(!entry.contributes_to_site_quality_score, "{score_name}");

            let mut counted = norm.clone();
            let m = counted
                .module_scores
                .iter_mut()
                .find(|m| m.name == score_name)
                .unwrap();
            m.measurement_type = "measured".into();
            m.contributes_to_site_quality_score = true;
            let errors = counted.validate().unwrap_err();
            assert!(
                errors.to_string().contains("collection_gap_scored"),
                "{score_name}: {errors}"
            );
        }
    }

    /// #777: every scoring collector in the inventory, run through
    /// `normalize`: a lost measurement never leaves a measured score that
    /// feeds the site-quality score, whichever module owns it. The module list is
    /// closed — a scoring collector of a module this test cannot build fails
    /// it, so a new scored module has to bring its score assertion here.
    #[test]
    fn a_lost_scoring_collection_leaves_no_measured_score_in_any_module() {
        use crate::audit::collection::{
            CollectionMethod, CollectionRecord, CollectionState, COLLECTORS,
        };
        use crate::performance::{PerformanceGrade, PerformanceScore, WebVitals};
        let base = || {
            AuditReport::new(
                "https://example.com".to_string(),
                WcagLevel::AA,
                WcagResults::new(),
                100,
            )
        };
        let with_module = |module: &str| -> (AuditReport, Option<&'static str>) {
            match module {
                "seo" => (
                    base().with_seo(crate::seo::SeoAnalysis {
                        score: 40,
                        ..Default::default()
                    }),
                    Some("SEO"),
                ),
                "security" => (
                    base().with_security(crate::security::SecurityAnalysis {
                        score: 40,
                        grade: "D".into(),
                        headers: Default::default(),
                        ssl: Default::default(),
                        issues: vec![],
                        recommendations: vec![],
                        protection: Default::default(),
                        sourcemap_leaks: Default::default(),
                        fetch: Default::default(),
                    }),
                    Some("Security"),
                ),
                "mobile" => (
                    base().with_mobile(crate::mobile::MobileFriendliness {
                        score: 40,
                        viewport: Default::default(),
                        touch_targets: Default::default(),
                        font_sizes: Default::default(),
                        content_sizing: Default::default(),
                        issues: vec![],
                    }),
                    Some("Mobile"),
                ),
                "performance" => (
                    base().with_performance(crate::audit::PerformanceResults {
                        vitals: WebVitals::default(),
                        score: PerformanceScore {
                            overall: 40,
                            grade: PerformanceGrade::Bronze,
                            lcp_score: Some(10),
                            fcp_score: Some(5),
                            cls_score: Some(10),
                            interactivity_score: Some(10),
                            si_score: None,
                            metrics_available: 4,
                            size_penalty: None,
                            js_penalty: None,
                            request_penalty: None,
                            dom_penalty: None,
                            is_capped: None,
                            partial: false,
                        },
                        render_blocking: None,
                        content_weight: None,
                        third_party: None,
                        critical_chain: None,
                        minification: None,
                        animations: None,
                        coverage: None,
                        measurement_warnings: vec![],
                        runs: 1,
                        stability: Default::default(),
                    }),
                    Some("Performance"),
                ),
                "html_conform" => (
                    base().with_html_conform(crate::html_conform::HtmlConformAnalysis {
                        score: 40,
                        checked: true,
                        error_count: 0,
                        warning_count: 0,
                        info_count: 0,
                        distinct_defect_count: 0,
                        findings: vec![],
                        raw_html: None,
                    }),
                    Some("HTML Conformance"),
                ),
                "best_practices" => (
                    base().with_best_practices(crate::best_practices::BestPracticesAnalysis {
                        console_errors:
                            crate::best_practices::console_errors::ConsoleErrorsAnalysis {
                                errors: vec![],
                                warnings: vec![],
                                error_count: 0,
                                warning_count: 0,
                                collected: true,
                            },
                        vulnerable_libraries:
                            crate::best_practices::vulnerable_libs::VulnerableLibrariesAnalysis {
                                detected: vec![],
                                vulnerable: vec![],
                                has_vulnerabilities: false,
                                duplicate_libraries: vec![],
                                checked: true,
                            },
                        score: 40,
                    }),
                    Some("Best Practices"),
                ),
                other => panic!(
                    "scoring collector of module {other}: add its score assertion to this test"
                ),
            }
        };
        let mut checked = std::collections::BTreeSet::new();
        for spec in COLLECTORS.iter().filter(|spec| spec.scoring) {
            let (report, score_name) = with_module(spec.module);
            let mut report = Box::new(report);
            let site_quality_without_gap = normalize(&report).normalized.site_quality_score;
            report
                .accessibility
                .execution
                .module_runs
                .push(crate::audit::ModuleRun {
                    module: spec.module.into(),
                    status: crate::audit::ExecutionStatus::Partial,
                    subchecks: vec![CollectionRecord {
                        collector: spec.id.into(),
                        module: spec.module.into(),
                        state: CollectionState::Failed,
                        method: CollectionMethod::JavaScript,
                        method_version: spec.method_version,
                        scoring: true,
                        reason_code: Some("evaluation_failed".into()),
                        gaps: vec![],
                    }
                    .into()],
                    ..Default::default()
                });
            let norm = normalize(&report).normalized;
            match score_name {
                Some(name) => {
                    let entry = norm
                        .module_scores
                        .iter()
                        .find(|m| m.name == name)
                        .unwrap_or_else(|| panic!("{}: {name} entry", spec.id));
                    assert_ne!(entry.measurement_type, "measured", "{}", spec.id);
                    assert!(!entry.contributes_to_site_quality_score, "{}", spec.id);
                    // Forcing the claim back is rejected by the validator.
                    let mut counted = norm.clone();
                    let m = counted
                        .module_scores
                        .iter_mut()
                        .find(|m| m.name == name)
                        .unwrap();
                    m.measurement_type = "measured".into();
                    m.contributes_to_site_quality_score = true;
                    let errors = counted.validate().unwrap_err();
                    assert!(
                        errors.to_string().contains("collection_gap_scored"),
                        "{}: {errors}",
                        spec.id
                    );
                }
                None => {
                    assert_eq!(
                        norm.module_scores.len(),
                        1,
                        "{}: only Accessibility is scored",
                        spec.id
                    );
                    assert_eq!(
                        norm.site_quality_score, site_quality_without_gap,
                        "{}",
                        spec.id
                    );
                }
            }
            checked.insert(spec.module);
        }
        for module in [
            "seo",
            "security",
            "mobile",
            "performance",
            "html_conform",
            "best_practices",
        ] {
            assert!(checked.contains(module), "no scoring collector of {module}");
        }
    }

    /// #777: a collection state that does not say why, or that names a
    /// collector outside the inventory, is a contract violation.
    #[test]
    fn collection_records_must_be_known_and_explained() {
        use crate::audit::collection::{CollectionMethod, CollectionRecord, CollectionState};
        let record = |collector: &str, state, reason: Option<&str>| CollectionRecord {
            collector: collector.into(),
            module: "accessibility".into(),
            state,
            method: CollectionMethod::Cdp,
            method_version: 1,
            scoring: false,
            reason_code: reason.map(str::to_string),
            gaps: vec![],
        };
        let violations = |records: Vec<CollectionRecord>| {
            let mut report = Box::new(AuditReport::new(
                "https://example.com".to_string(),
                WcagLevel::AA,
                WcagResults::new(),
                100,
            ));
            report
                .accessibility
                .execution
                .module_runs
                .push(crate::audit::ModuleRun {
                    module: "accessibility".into(),
                    status: crate::audit::ExecutionStatus::Completed,
                    subchecks: records.into_iter().map(Into::into).collect(),
                    ..Default::default()
                });
            normalize(&report)
                .normalized
                .validate()
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default()
        };
        assert_eq!(
            violations(vec![record(
                "accessibility.frames",
                CollectionState::Measured,
                None
            )]),
            ""
        );
        let unknown = violations(vec![record(
            "accessibility.invented",
            CollectionState::Measured,
            None,
        )]);
        assert!(unknown.contains("collector_unknown"), "{unknown}");
        let unexplained = violations(vec![record(
            "accessibility.frames",
            CollectionState::Failed,
            None,
        )]);
        assert!(
            unexplained.contains("collection_state_unexplained"),
            "{unexplained}"
        );
    }

    #[test]
    fn test_unmeasured_performance_excluded_from_site_quality_score() {
        // QA-023: a performance module that ran but collected zero Core Web
        // Vitals must not drag the site-quality score down as if it scored 0 — it
        // should be excluded from the weighted sum (measurement_type
        // "not_measured"), so a clean a11y page keeps its site-quality score.
        use crate::performance::{PerformanceGrade, PerformanceScore, WebVitals};

        let report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        )
        .with_performance(PerformanceResults {
            vitals: WebVitals::default(),
            score: PerformanceScore {
                overall: 0,
                grade: PerformanceGrade::Bronze,
                lcp_score: None,
                fcp_score: None,
                cls_score: None,
                interactivity_score: None,
                si_score: None,
                metrics_available: 0,
                size_penalty: None,
                js_penalty: None,
                request_penalty: None,
                dom_penalty: None,
                is_capped: None,
                partial: false,
            },
            render_blocking: None,
            content_weight: None,
            third_party: None,
            critical_chain: None,
            minification: None,
            animations: None,
            coverage: None,
            measurement_warnings: vec![],
            runs: 1,
            stability: Default::default(),
        });

        let norm = normalize(&report).normalized;

        let perf_entry = norm
            .module_scores
            .iter()
            .find(|m| m.name == "Performance")
            .expect("performance module entry must be present");
        assert!(!perf_entry.contributes_to_site_quality_score);
        assert_eq!(perf_entry.measurement_type, "not_measured");

        // Site-quality score must match the accessibility-only score, not be
        // dragged down by an unmeasured 0-scored performance module.
        assert_eq!(norm.site_quality_score, norm.score);
    }

    #[test]
    fn test_dual_viewport_core_modules_use_published_module_weights() {
        use crate::audit::{ViewportScoreSet, ViewportScores};
        use crate::{WcagLevel, WcagResults};
        let mut report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        );
        report.viewport_scores = Some(ViewportScores {
            desktop: ViewportScoreSet {
                accessibility: 80,
                performance: None,
                site_quality: 80,
            },
            mobile: ViewportScoreSet {
                accessibility: 20,
                performance: None,
                site_quality: 20,
            },
            weighted_site_quality: 38,
        });
        let norm = normalize(&report);
        assert_eq!(norm.normalized.score, 38);
        assert_eq!(
            norm.normalized
                .module_scores
                .iter()
                .find(|module| module.name == "Accessibility")
                .map(|module| module.score),
            Some(38)
        );
        assert_eq!(norm.normalized.score_calculation_method, "module_weighted");
        assert!(norm.normalized.score_breakdown.is_none());
        let names_contributing: Vec<&str> = norm
            .normalized
            .module_scores
            .iter()
            .filter(|m| m.contributes_to_site_quality_score)
            .map(|m| m.name.as_str())
            .collect();
        assert!(
            names_contributing.contains(&"Accessibility"),
            "Accessibility must contribute in dual-viewport mode, got: {:?}",
            names_contributing
        );
    }

    /// #1039: the Mobile touch-target finding is a reference to WCAG 2.5.8.
    /// On a page where 2.5.8 charges the cause it stays out of the batch
    /// actions; on a page where nothing charges it (targets between 24 and
    /// 44 px) it is listed, with the occurrences of those pages only.
    #[test]
    fn batch_lists_a_reference_whose_cause_nothing_charges() {
        let page = |url: &str, wcag_fires: bool| {
            let mut results = WcagResults::new();
            if wcag_fires {
                results.add_violation(
                    Violation::new(
                        "2.5.8",
                        "Target Size (Minimum)",
                        crate::model::WcagLevel::AA,
                        Severity::Medium,
                        "target too small",
                        "a.x",
                    )
                    .with_rule_id("targets/size"),
                );
            }
            let report = AuditReport::new(url.into(), WcagLevel::AA, results, 1).with_mobile(
                crate::mobile::MobileFriendliness {
                    score: 100,
                    viewport: Default::default(),
                    touch_targets: Default::default(),
                    font_sizes: Default::default(),
                    content_sizing: Default::default(),
                    issues: vec![crate::mobile::MobileIssue {
                        category: "touch_targets".into(),
                        issue_type: "small_targets".into(),
                        message: "3 touch targets are too small".into(),
                        severity: Severity::Low,
                        impact: "x".into(),
                        values: crate::mobile::MobileIssueValues {
                            small_target_count: Some(3),
                            ..Default::default()
                        },
                    }],
                },
            );
            normalize(&report).normalized
        };
        let reports = [
            page("https://example.com/a", false),
            page("https://example.com/b", false),
            page("https://example.com/c", true),
        ];
        let aggregated = aggregate_batch_findings(&reports);
        let (mobile, urls) = aggregated
            .iter()
            .find(|(f, _)| f.rule_id == "mobile.small_targets")
            .expect("touch targets listed where 2.5.8 did not charge them");
        assert_eq!(mobile.occurrence_count, 6);
        assert_eq!(urls, &["https://example.com/a", "https://example.com/b"]);
        let (_, wcag_urls) = aggregated
            .iter()
            .find(|(f, _)| f.rule_id == "targets/size")
            .expect("2.5.8 finding");
        assert_eq!(wcag_urls, &["https://example.com/c"]);

        // Only the page where 2.5.8 charges the cause: no second action.
        let aggregated = aggregate_batch_findings(&reports[2..]);
        assert!(!aggregated
            .iter()
            .any(|(f, _)| f.rule_id == "mobile.small_targets"));
    }
    // ── Finding origin (#1109) ───────────────────────────────────────────

    fn origin_violation(
        rule_id: &str,
        node: &str,
        origin: FindingOrigin,
        provider: Option<&str>,
    ) -> Violation {
        let mut v = Violation::new(
            "1.1.1",
            "Non-text Content",
            WcagLevel::A,
            Severity::High,
            "Missing alt",
            node,
        )
        .with_rule_id(rule_id);
        v.origin = origin;
        v.provider = provider.map(str::to_string);
        v
    }

    fn origin_report(url: &str, violations: Vec<Violation>) -> NormalizedReport {
        let mut results = WcagResults::new();
        for v in violations {
            results.add_violation(v);
        }
        normalize(&AuditReport::new(
            url.to_string(),
            WcagLevel::AA,
            results,
            100,
        ))
        .normalized
    }

    #[test]
    fn a_frame_finding_carries_its_origin_and_provider_a_page_finding_stays_first_party() {
        let report = origin_report(
            "https://example.com/",
            vec![
                origin_violation("images/alt-missing", "n1", FindingOrigin::FirstParty, None),
                origin_violation(
                    "buttons/name-missing",
                    "frame:F1:n2",
                    FindingOrigin::CrossOriginFrame,
                    Some("YouTube"),
                ),
            ],
        );
        let page = report
            .findings
            .iter()
            .find(|f| f.rule_id == "images/alt-missing")
            .unwrap();
        assert_eq!(page.origin, FindingOrigin::FirstParty);
        assert!(page.providers.is_empty());
        let frame = report
            .findings
            .iter()
            .find(|f| f.rule_id == "buttons/name-missing")
            .unwrap();
        assert_eq!(frame.origin, FindingOrigin::CrossOriginFrame);
        assert_eq!(frame.providers, ["YouTube"]);
        assert_eq!(frame.occurrences[0].origin, FindingOrigin::CrossOriginFrame);
        assert_eq!(frame.occurrences[0].provider.as_deref(), Some("YouTube"));

        let json = serde_json::to_value(&report.findings).unwrap();
        let by_rule = |rule: &str| {
            json.as_array()
                .unwrap()
                .iter()
                .find(|f| f["rule_id"] == rule)
                .unwrap()
                .clone()
        };
        let page = by_rule("images/alt-missing");
        assert_eq!(page["origin"], "first_party");
        assert!(page.get("providers").is_none());
        assert!(page["occurrences"][0].get("origin").is_none());
        let frame = by_rule("buttons/name-missing");
        assert_eq!(frame["origin"], "cross_origin_frame");
        assert_eq!(frame["providers"], serde_json::json!(["YouTube"]));
        assert_eq!(frame["occurrences"][0]["origin"], "cross_origin_frame");
        assert_eq!(frame["occurrences"][0]["provider"], "YouTube");
    }

    #[test]
    fn a_finding_with_occurrences_of_two_origins_is_mixed_over_all_of_them() {
        let report = origin_report(
            "https://example.com/",
            vec![
                origin_violation("images/alt-missing", "n1", FindingOrigin::FirstParty, None),
                origin_violation(
                    "images/alt-missing",
                    "frame:F1:n2",
                    FindingOrigin::CrossOriginFrame,
                    Some("YouTube"),
                ),
            ],
        );
        let finding = &report.findings[0];
        assert_eq!(finding.occurrence_count, 2);
        assert_eq!(finding.origin, FindingOrigin::Mixed);
        assert_eq!(finding.providers, ["YouTube"]);
    }

    #[test]
    fn a_finding_without_origin_in_old_json_reads_as_first_party() {
        let report = origin_report(
            "https://example.com/",
            vec![origin_violation(
                "images/alt-missing",
                "n1",
                FindingOrigin::FirstParty,
                None,
            )],
        );
        let mut json = serde_json::to_value(&report.findings[0]).unwrap();
        json.as_object_mut().unwrap().remove("origin");
        let read: NormalizedFinding = serde_json::from_value(json).unwrap();
        assert_eq!(read.origin, FindingOrigin::FirstParty);
        assert!(read.providers.is_empty());
    }

    /// #1170: the roles of every occurrence are tallied, not only those of
    /// the listed sample, for the rules whose display title names the element
    /// kind, and the batch adds the tallies of its pages.
    #[test]
    fn roles_are_tallied_over_all_occurrences_for_the_named_rules() {
        let mut violations: Vec<Violation> = (0..7)
            .map(|i| {
                let mut v = origin_violation(
                    "links/name-missing",
                    &format!("n{i}"),
                    FindingOrigin::FirstParty,
                    None,
                );
                v.role = Some("link".to_string());
                v
            })
            .collect();
        let mut other =
            origin_violation("images/alt-missing", "n9", FindingOrigin::FirstParty, None);
        other.role = Some("image".to_string());
        violations.push(other);
        let page = |url: &str| origin_report(url, violations.clone());
        let a = page("https://example.com/a");
        let links = a
            .findings
            .iter()
            .find(|f| f.rule_id == "links/name-missing")
            .unwrap();
        assert_eq!(links.observed_roles.get("link"), Some(&7));
        assert!(links.occurrences.len() < 7);
        let alt = a
            .findings
            .iter()
            .find(|f| f.rule_id == "images/alt-missing")
            .unwrap();
        assert!(alt.observed_roles.is_empty());
        let json = serde_json::to_value(links).unwrap();
        assert_eq!(json["observed_roles"], serde_json::json!({ "link": 7 }));
        assert!(serde_json::to_value(alt)
            .unwrap()
            .get("observed_roles")
            .is_none());

        let aggregated = aggregate_batch_findings(&[a, page("https://example.com/b")]);
        let links = aggregated
            .iter()
            .find(|(f, _)| f.rule_id == "links/name-missing")
            .unwrap();
        assert_eq!(links.0.observed_roles.get("link"), Some(&14));
    }

    /// The batch names a provider finding once: the same rule in a frame of
    /// the same provider on every page is one aggregated finding with the
    /// provider once, not one entry or one provider per URL.
    #[test]
    fn the_batch_names_a_recurring_provider_finding_once() {
        let page = |url: &str| {
            origin_report(
                url,
                vec![origin_violation(
                    "buttons/name-missing",
                    "frame:F1:n2",
                    FindingOrigin::CrossOriginFrame,
                    Some("YouTube"),
                )],
            )
        };
        let reports = [
            page("https://example.com/a"),
            page("https://example.com/b"),
            page("https://example.com/c"),
        ];
        let aggregated = aggregate_batch_findings(&reports);
        assert_eq!(aggregated.len(), 1);
        let (finding, urls) = &aggregated[0];
        assert_eq!(urls.len(), 3);
        assert_eq!(finding.occurrence_count, 3);
        assert_eq!(finding.origin, FindingOrigin::CrossOriginFrame);
        assert_eq!(finding.providers, ["YouTube"]);

        // The same rule first-party on another page makes the aggregate mixed.
        let first_party = origin_report(
            "https://example.com/d",
            vec![origin_violation(
                "buttons/name-missing",
                "n3",
                FindingOrigin::FirstParty,
                None,
            )],
        );
        let aggregated = aggregate_batch_findings(&[reports[0].clone(), first_party]);
        assert_eq!(aggregated[0].0.origin, FindingOrigin::Mixed);
        assert_eq!(aggregated[0].0.providers, ["YouTube"]);
    }

    /// #1109 decision: attribution only. Scores, grades and the verdict of a
    /// report with frame findings are what they were before origins existed,
    /// and what the same findings give as main-document findings.
    #[test]
    fn origin_does_not_change_score_grade_or_decision() {
        let make = |frame_origin: FindingOrigin, provider: Option<&str>| {
            origin_report(
                "https://example.com/",
                vec![
                    origin_violation("images/alt-missing", "n1", FindingOrigin::FirstParty, None),
                    origin_violation(
                        "buttons/name-missing",
                        "frame:F1:n2",
                        frame_origin,
                        provider,
                    ),
                    origin_violation("links/name-missing", "frame:F1:n3", frame_origin, provider),
                ],
            )
        };
        let attributed = make(FindingOrigin::CrossOriginFrame, Some("YouTube"));
        let plain = make(FindingOrigin::FirstParty, None);
        assert_eq!(attributed.score, plain.score);
        assert_eq!(attributed.grade, plain.grade);
        assert_eq!(attributed.decision, plain.decision);
        for (a, p) in attributed.findings.iter().zip(&plain.findings) {
            assert_eq!(a.score_impact.base_penalty, p.score_impact.base_penalty);
            assert_eq!(a.score_impact.max_penalty, p.score_impact.max_penalty);
            assert_eq!(a.severity, p.severity);
        }
        // The value itself, fixed when the origin was added (2026-11-21).
        assert_eq!(attributed.score, PINNED_SCORE_WITH_FRAME_FINDINGS);
        assert_eq!(attributed.grade, PINNED_GRADE_WITH_FRAME_FINDINGS);
    }

    const PINNED_SCORE_WITH_FRAME_FINDINGS: u32 = 89;
    const PINNED_GRADE_WITH_FRAME_FINDINGS: &str = "B";
}
