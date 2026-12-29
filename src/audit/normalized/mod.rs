//! Normalized Audit Model — Single Source of Truth für alle Outputs
//!
//! Transformiert den rohen AuditReport in ein normalisiertes Modell mit:
//! - Korrigiertem Score (nach Suppressions)
//! - Taxonomie-angereichertem Findings
//! - Einheitlicher Severity-Terminologie
//! - Konsistente Grade-Berechnung
//!
//! Layout: this file holds the report model ([`NormalizedReport`],
//! [`AuditContext`]) and `normalize`; `findings` the finding model and the
//! WCAG grouping, `batch` the cross-page aggregation, `scores` the module
//! score entries and `risk` the risk assessment types.

mod batch;
mod findings;
mod risk;
mod scores;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::audit::interpretation::Interpretation;
use crate::audit::module_scores::build_module_scores;
use crate::audit::report::{AuditReport, PerformanceResults, ViewportScores};
use crate::audit::risk_assessment::compute_risk_assessment;
use crate::audit::scoring::{AccessibilityScorer, PrincipleCoverage};
use crate::mobile::MobileFriendliness;
use crate::model::WcagLevel;
use crate::security::SecurityAnalysis;
use crate::seo::SeoAnalysis;
use crate::taxonomy::Severity;
use crate::wcag::WcagResults;

pub use crate::audit::finding_derive::{
    complexity_text, expected_impact_text, AssuranceBasis, ComplexityKind, DetectionMethod,
    EvidenceQuality, ExpectedImpactKind, ScoreEffect,
};
pub use crate::audit::interactive_finding::{
    finding_uncertainty_text, interactive_finding_text, AccessibilityJourney, FindingUncertainty,
    InteractiveFinding, InteractiveFindingKind, InteractiveFindingValues, JourneyExecution,
    JourneyRun, JourneyStep, JourneyTrace,
};

pub(crate) use batch::batch_listed_findings;
pub use batch::{aggregate_batch_findings, BATCH_TOP_ACTION_COUNT};
pub(super) use findings::finding_patterns;
use findings::{
    build_wcag_findings, filter_aria_hidden_interactive, set_score_gain, MAX_OCCURRENCES,
};
pub use findings::{
    is_bfsg_relevant_open, seo_heading_finding_text, FindingPattern, NormalizedFinding,
    OccurrenceDetail, ReportVisibilityData, ScoreImpactData, MAX_PATTERNS,
};
pub(crate) use findings::{violation_rule_id, wcag_group_key};
pub use risk::{RiskAssessment, RiskLevel};
use scores::weighted_site_quality_score;
pub use scores::{ModuleScoreEntry, ScoreBreakdown, SecurityCategoryScoreEntry};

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

/// Explicit audit caveat or conflicting signal surfaced to downstream outputs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AuditFlag {
    pub kind: String,
    pub related_rule: Option<String>,
    pub source: String,
    pub message: String,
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
    crate::audit::same_defect::link_same_defects(&mut findings, violations, screen_reader.as_ref());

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
mod tests;
