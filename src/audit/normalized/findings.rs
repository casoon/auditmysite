//! The finding model: [`NormalizedFinding`] with its JSON wire form, element
//! patterns and occurrences, the grouping of WCAG violations into one finding
//! per rule, the legal-flag predicate and the interactive-finding filter.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::audit::finding_derive::{
    calculate_priority_score, complexity_text, derive_assurance, derive_bfsg_relevance,
    derive_complexity, derive_expected_impact, derive_remediation_priority, evidence_quality,
    expected_impact_text, wcag_detection_method, AssuranceBasis, ComplexityKind,
    ExpectedImpactKind, OccurrenceAnchor,
};
use crate::audit::interactive_finding::InteractiveFinding;
use crate::audit::scoring::ScoreGain;
use crate::model::FindingOrigin;
use crate::taxonomy::{ReportVisibility, RuleLookup, Scaling, Severity};

use super::wcag_criterion_of;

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
pub(in crate::audit) fn finding_patterns<'a>(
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
    /// How many of the occurrences are High or Critical themselves:
    /// `severity` is the highest of them, and a rule may report milder ones
    /// next to it. In-memory only, for the check of the score cap; `None` where
    /// it was not counted (non-WCAG findings, a finding read from JSON).
    pub urgent_occurrences: Option<usize>,
    /// Domain, source, outcome, applicability, cause and scoring
    /// responsibility — the contract every domain shares (#780).
    pub contract: crate::audit::finding_contract::FindingContract,
    /// Ids of the findings that lead the defect this one reports as well
    /// (`audit::same_defect`, #1437); empty for a finding to act on.
    pub merged_into: Vec<String>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    merged_into: Vec<String>,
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
            urgent_occurrences: _,
            contract,
            merged_into,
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
            merged_into,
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
            urgent_occurrences: None,
            contract: w.contract,
            merged_into: w.merged_into,
        })
    }
}

impl NormalizedFinding {
    /// `wcag` for accessibility rule findings, the domain name otherwise;
    /// derived from `contract.domain` (`FindingDomain::category`).
    pub fn category(&self) -> &'static str {
        self.contract.domain.category()
    }

    /// Whether another finding leads the defect this one reports as well.
    pub fn is_merged(&self) -> bool {
        !self.merged_into.is_empty()
    }

    /// See [`is_bfsg_relevant_open`]: the one test for a legal flag. A defect
    /// is flagged once, by its leading finding.
    pub fn is_bfsg_relevant(&self) -> bool {
        !self.is_merged()
            && is_bfsg_relevant_open(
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

// Maximum selector-deduplicated occurrences stored per finding.
// occurrence_count always reflects the true total; this only caps what is
// serialized to keep JSON payloads compact.
pub(super) const MAX_OCCURRENCES: usize = 5;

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

pub(super) fn build_wcag_findings(violations: &[crate::wcag::Violation]) -> Vec<NormalizedFinding> {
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
            let contract = crate::audit::finding_contract::FindingContract::wcag(&tax_id);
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
                urgent_occurrences: Some(
                    violations
                        .iter()
                        .filter(|v| v.severity >= Severity::High)
                        .count(),
                ),
                contract,
                merged_into: Vec::new(),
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

/// Puts the simulated score gain into a WCAG finding's expected impact and
/// re-bakes the canonical English sentence (#1169).
pub(super) fn set_score_gain(finding: &mut NormalizedFinding, gain: Option<ScoreGain>) {
    if let ExpectedImpactKind::Wcag { score_gain, .. } = &mut finding.expected_impact_kind {
        *score_gain = gain;
        finding.expected_impact = expected_impact_text(&finding.expected_impact_kind, true);
    }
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

pub(super) fn filter_aria_hidden_interactive(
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
