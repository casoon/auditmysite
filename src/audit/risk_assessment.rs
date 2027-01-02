//! Risikobewertung des normalisierten Reports.
//!
//! Leitet aus den Befunden, ihren Vorkommen, den interaktiven Befunden und
//! der Screenreader-Zusammenfassung die `RiskAssessment` ab: Stufe, Score,
//! auslösende Schwelle, rechtlich relevante und blockierende Befunde.
//! Aufgerufen nur von `normalize`.

use crate::audit::finding_contract::represents_screen_reader_issue;
use crate::audit::normalized::{
    InteractiveFinding, InteractiveFindingKind, NormalizedFinding, RiskAssessment, RiskLevel,
    SeverityCounts,
};
use crate::taxonomy::Severity;

/// Interactive journey findings that prove a control cannot be left or
/// operated by keyboard (WCAG 2.1.2 / 2.1.1), distinct from soft focus/UX
/// hints such as `FocusTrapEscaped`.
pub(super) fn is_confirmed_interactive_keyboard_blocker(kind: InteractiveFindingKind) -> bool {
    matches!(
        kind,
        InteractiveFindingKind::FocusTrapEscapeNotClosing
            | InteractiveFindingKind::QuantityStepperKeyboardInoperable
    )
}

pub(super) fn compute_risk_assessment(
    findings: &[NormalizedFinding],
    occurrence_counts: &SeverityCounts,
    interactive_findings: &[InteractiveFinding],
    screen_reader: Option<&crate::screen_reader::ScreenReaderSummary>,
    score: u32,
    site_quality_score: u32,
) -> RiskAssessment {
    // Risk thresholds reflect total affected elements (occurrence_counts),
    // not the number of distinct rules (severity_counts).
    let critical_issues = occurrence_counts.critical;
    let high_issues = occurrence_counts.high;

    // Legal flags: count findings (one per rule and page) that are legally
    // relevant by the one definition, `is_bfsg_relevant_open` (#952-2).
    // Per-occurrence counting would inflate the number (e.g. 1000 images
    // without alt text is one rule violation, not 1000 legal flags).
    // `legal_flags` is the count every surface shows; `severe_legal_flags`
    // (the same findings at High/Critical severity) is the one the verdict,
    // the risk score and the risk level read.
    let mut legal_flags = findings.iter().filter(|f| f.is_bfsg_relevant()).count();
    let mut severe_legal_flags = findings.iter().filter(|f| f.is_severe_legal_flag()).count();

    // The screen-reader audit can detect journey-level BFSG barriers the static
    // WCAG engine misses, so the main report and the screen-reader sidecar should
    // not disagree on legal status (#484). Only *confirmed* Level-A blockers raise
    // the legal flag — the SR "high" severity findings (empty interactive elements
    // 4.1.2, unlabeled form fields 3.3.2). Medium/low heuristics (generic link
    // text, tab-stop count, heading order) are deliberately excluded so soft
    // signals do not inflate legal risk on otherwise well-maintained sites. The
    // consent-wall guard (#483) keeps incomplete audits from contributing.
    // The issue has to be among `findings`: under a baseline (#930) those are
    // the open ones, and a known issue does not gate.
    if let Some(sr) = screen_reader {
        let consent_wall = matches!(
            sr.summary.audit_quality,
            crate::screen_reader::SrAuditQuality::ConsentWallSuspected
        );
        if sr.bfsg_compliance.verdict == crate::screen_reader::BfsgVerdict::ViolationsFound
            && sr.issues.iter().any(|issue| {
                issue.severity.eq_ignore_ascii_case("high")
                    && findings
                        .iter()
                        .any(|f| represents_screen_reader_issue(f, issue))
            })
            && !consent_wall
        {
            legal_flags = legal_flags.max(1);
            severe_legal_flags = severe_legal_flags.max(1);
        }
    }

    // Blocking issues: controls assistive technology cannot identify or a
    // keyboard cannot operate — a missing name or role (4.1.2) or anything
    // under 2.1.1. Other 4.1.2 findings (duplicate IDs, nameless dialogs,
    // redundant roles, attribute values) are real defects but block no
    // control; counting them turned gov.uk's two empty status regions into
    // "controls not operable with assistive technology".
    // Only Medium+ severity — Low findings (e.g. accordion advisory) are not blockers.
    // Counted per element: on a public-sector site three name rules reported the
    // same menu element, which read as "3 Bedienelemente". Occurrences are
    // identified by node, or by selector where the node is a placeholder;
    // occurrences a finding counts but does not list stay counted as distinct.
    // Keyboard blockers (2.1.1) are tracked as their own subset: a control
    // without a name stays operable, one under 2.1.1 does not, and the
    // report texts must not say the one about the other.
    let mut blocking_elements = std::collections::HashSet::new();
    let mut keyboard_elements = std::collections::HashSet::new();
    let mut blocking_unlisted = 0usize;
    let mut keyboard_unlisted = 0usize;
    for f in findings.iter().filter(|f| {
        (f.wcag_criterion == "2.1.1"
            || (f.wcag_criterion == "4.1.2"
                && crate::taxonomy::is_missing_name_or_role(&f.rule_id)))
            && matches!(
                f.severity,
                Severity::Medium | Severity::High | Severity::Critical
            )
    }) {
        for o in &f.occurrences {
            let key = match (o.node_id.as_str(), &o.selector) {
                ("document", Some(selector)) => format!("sel:{selector}"),
                (node, _) => format!("node:{node}"),
            };
            if f.wcag_criterion == "2.1.1" {
                keyboard_elements.insert(key.clone());
            }
            blocking_elements.insert(key);
        }
        let unlisted = f.occurrence_count.saturating_sub(f.occurrences.len());
        blocking_unlisted += unlisted;
        if f.wcag_criterion == "2.1.1" {
            keyboard_unlisted += unlisted;
        }
    }
    let interactive_keyboard_blockers = interactive_findings
        .iter()
        .filter(|f| {
            matches!(f.severity, Severity::High | Severity::Critical)
                && is_confirmed_interactive_keyboard_blocker(f.kind)
        })
        .count();
    let blocking_issues =
        blocking_elements.len() + blocking_unlisted + interactive_keyboard_blockers;
    let keyboard_blocking_issues =
        keyboard_elements.len() + keyboard_unlisted + interactive_keyboard_blockers;
    let interactive_critical_issues = interactive_findings
        .iter()
        .filter(|f| f.severity == Severity::Critical)
        .count();
    let interactive_high_issues = interactive_findings
        .iter()
        .filter(|f| f.severity == Severity::High)
        .count();

    // Screen-reader audit issues are heuristic quality signals (reading order,
    // landmark/heading quality). They contribute to the risk score but never to
    // the legally-relevant severity_counts/legal_flags (#411). SR emits no
    // Critical severity — only low/medium/high strings.
    let (sr_high_issues, sr_medium_issues) = screen_reader
        .map(|sr| (sr.count_severity("high"), sr.count_severity("medium")))
        .unwrap_or((0, 0));

    // Weights are tool conventions, documented in docs/OUTPUT_CONTRACT.md
    // (risk_score) — keep the two in step.
    let risk_score = (severe_legal_flags as u32 * 20
        + critical_issues as u32 * 10
        + high_issues as u32 * 3
        + blocking_issues as u32 * 2
        + interactive_critical_issues as u32 * 10
        + interactive_high_issues as u32 * 5
        + sr_high_issues as u32 * 3
        + sr_medium_issues as u32)
        .min(100);

    // Risk level — explicit precedence; severe_legal_flags and blocking_issues both
    // raise the floor even when critical_issues is zero (see issue #250).
    //
    // "Critical" is reserved for *systemic* legal exposure: breadth (≥3 distinct
    // legally relevant rules of High/Critical severity) OR volume (≥5 critical occurrences). The breadth
    // path must NOT also require a critical occurrence — gating it on
    // `critical_issues > 0` made a site with 4 legal barriers rank *below* one
    // with a single flag but 5+ critical occurrences (#457). A single isolated
    // legal flag with a few critical occurrences stays High (#250).
    let level = if severe_legal_flags >= 3 || critical_issues >= 5 {
        RiskLevel::Critical
    } else if (severe_legal_flags > 0 && critical_issues > 0)
        || critical_issues >= 3
        || blocking_issues >= 5
        || risk_score >= 80
    {
        RiskLevel::High
    } else if (high_issues >= 3 && score < 80)
        || critical_issues >= 1
        || severe_legal_flags > 0
        || blocking_issues >= 1
        || interactive_critical_issues > 0
        || interactive_high_issues > 0
        || score <= 20
    {
        RiskLevel::Medium
    } else {
        RiskLevel::Low
    };

    let plural = |n: usize, singular: &str, plural: &str| -> String {
        if n == 1 {
            format!("{} {}", n, singular)
        } else {
            format!("{} {}", n, plural)
        }
    };
    let summary = match level {
        RiskLevel::Critical => {
            // If the site-quality score is high (≥ 80, i.e. Grade A or B), the
            // Critical risk level alongside a strong grade looks
            // contradictory. Surface the contrast explicitly so the report
            // explains why both signals can hold at once. See issue #237.
            let prefix = if site_quality_score >= 80 {
                "Critical risk despite high site-quality score"
            } else {
                "Critical risk"
            };
            if severe_legal_flags >= 3 {
                // Breadth-driven: multiple distinct legally-relevant barriers.
                format!(
                    "{}: {} with legal relevance (BFSG). {}.",
                    prefix,
                    plural(
                        severe_legal_flags,
                        "WCAG Level A/AA violation",
                        "WCAG Level A/AA violations"
                    ),
                    plural(
                        blocking_issues,
                        "blocker on interactive elements",
                        "blockers on interactive elements"
                    )
                )
            } else {
                // Volume-driven: a high number of critical occurrences.
                format!(
                    "{}: {} on interactive elements and content.",
                    prefix,
                    plural(critical_issues, "critical violation", "critical violations")
                )
            }
        }
        RiskLevel::High => format!(
            "High risk: {} and {}. Users are actively excluded.",
            plural(critical_issues, "critical issue", "critical issues"),
            plural(high_issues, "serious issue", "serious issues")
        ),
        RiskLevel::Medium => {
            if severe_legal_flags > 0 {
                format!(
                    "Medium risk: {} with legal relevance (BFSG){}.",
                    plural(
                        severe_legal_flags,
                        "WCAG Level A/AA violation",
                        "WCAG Level A/AA violations"
                    ),
                    if blocking_issues > 0 {
                        format!(
                            ", {} on interactive elements",
                            plural(blocking_issues, "blocker", "blockers")
                        )
                    } else {
                        String::new()
                    }
                )
            } else if blocking_issues > 0 {
                format!(
                    "Medium risk: {} detected on interactive elements. \
                     Restrictions for certain user groups.",
                    plural(blocking_issues, "blocker", "blockers")
                )
            } else if interactive_critical_issues > 0 {
                format!(
                    "Medium risk: {} from interactive keyboard and state-transition tests.",
                    plural(
                        interactive_critical_issues,
                        "critical finding",
                        "critical findings"
                    )
                )
            } else if interactive_high_issues > 0 {
                format!(
                    "Medium risk: {} from interactive keyboard and state-transition tests.",
                    plural(
                        interactive_high_issues,
                        "serious finding",
                        "serious findings"
                    )
                )
            } else {
                format!(
                    "Medium risk: {} detected. Restrictions for certain user groups.",
                    plural(
                        high_issues + critical_issues,
                        "serious issue",
                        "serious issues"
                    )
                )
            }
        }
        RiskLevel::Low => {
            let notable = interactive_high_issues + interactive_critical_issues;
            if notable > 0 {
                format!(
                    "Low risk: No critical violations — keyboard journey contains {}, manual review recommended.",
                    plural(notable, "notable finding", "notable findings")
                )
            } else {
                "Low risk: No critical violations — improvement potential exists.".to_string()
            }
        }
    };
    let (threshold, driven_by) = match level {
        RiskLevel::Critical => (
            60u32,
            // Attribute to the condition that actually triggered Critical:
            // breadth of legal exposure (≥3 distinct Level A/AA rules) vs. a high
            // volume of critical occurrences. A single flag that rode in on
            // volume must not be labelled "Legal Compliance" (#457).
            if severe_legal_flags >= 3 {
                "Legal Compliance"
            } else {
                "Accessibility"
            }
            .to_string(),
        ),
        RiskLevel::High => (30u32, "Accessibility".to_string()),
        RiskLevel::Medium => (
            10u32,
            if interactive_critical_issues > 0 {
                "Accessibility Journey"
            } else if score <= 20 {
                "Score"
            } else {
                "Accessibility"
            }
            .to_string(),
        ),
        RiskLevel::Low => (0u32, String::new()),
    };

    RiskAssessment {
        level,
        score: risk_score,
        threshold,
        driven_by,
        critical_issues,
        high_issues,
        legal_flags,
        severe_legal_flags,
        blocking_issues,
        keyboard_blocking_issues,
        interactive_critical_issues,
        interactive_high_issues,
        summary,
    }
}

#[cfg(test)]
mod blocking_tests {
    use crate::taxonomy::is_missing_name_or_role;

    #[test]
    fn only_missing_names_and_roles_block() {
        for id in [
            "names/required-missing",
            "names/symbol-only",
            "buttons/name-missing",
            "links/name-missing",
            "summary/name-missing",
        ] {
            assert!(is_missing_name_or_role(id), "{id}");
        }
        for id in [
            "ids/duplicate",
            "dialog/name-missing",
            "aria/role-redundant",
            "aria/attribute-value-invalid",
            "aria/combobox-popup-missing",
            "names/description-duplicates-name",
            "names/title-only",
        ] {
            assert!(!is_missing_name_or_role(id), "{id}");
        }
    }

    #[test]
    fn confirmed_interactive_keyboard_blockers_count_toward_blocking_issues() {
        use super::{compute_risk_assessment, is_confirmed_interactive_keyboard_blocker};
        use crate::audit::normalized::{
            InteractiveFinding, InteractiveFindingKind, InteractiveFindingValues, SeverityCounts,
        };
        use crate::taxonomy::Severity;

        assert!(is_confirmed_interactive_keyboard_blocker(
            InteractiveFindingKind::FocusTrapEscapeNotClosing
        ));
        assert!(is_confirmed_interactive_keyboard_blocker(
            InteractiveFindingKind::QuantityStepperKeyboardInoperable
        ));
        assert!(!is_confirmed_interactive_keyboard_blocker(
            InteractiveFindingKind::FocusTrapEscaped
        ));

        let finding = InteractiveFinding {
            category: "FocusTrap".to_string(),
            kind: InteractiveFindingKind::FocusTrapEscapeNotClosing,
            maps_to_finding: None,
            severity: Severity::Critical,
            journey: "modal".to_string(),
            before_snapshot_label: None,
            after_snapshot_label: None,
            message: "Dialog traps focus and does not close on Escape.".to_string(),
            fix_suggestion: None,
            values: InteractiveFindingValues::default(),
            uncertainty: None,
        };
        let risk =
            compute_risk_assessment(&[], &SeverityCounts::default(), &[finding], None, 100, 100);
        assert_eq!(risk.blocking_issues, 1);
        assert_eq!(risk.keyboard_blocking_issues, 1);
        assert_eq!(risk.interactive_critical_issues, 1);
    }
}
