//! One defect, one finding to act on (#1437).
//!
//! Several modules report the same defect under their own check: a missing
//! `alt` is `images/alt-missing` and an HTML conformance error, a link without
//! a name is `links/name-missing` and a screen-reader issue. Every finding
//! stays in `findings` with its own id, severity and scoring; this module says
//! which of them leads. The others name it in `merged_into`, take over its
//! legal relevance and remediation priority, and are shown as sources of the
//! leading finding instead of a second card or action.
//!
//! Two findings are the same defect when
//!
//! - they share the defect key (`finding_contract::defect_key`: the same
//!   `contract.cause`, or a check that asks the question of that rule), or
//! - they are a screen-reader issue about controls without a name and WCAG
//!   findings that name every one of its elements.

use std::collections::{HashMap, HashSet};

use crate::audit::finding_contract::{
    defect_key, represents_screen_reader_issue, same_cause_other_measure, FindingDomain,
    FindingOutcome,
};
use crate::audit::normalized::NormalizedFinding;
use crate::screen_reader::{ScreenReaderSummary, SrAuditIssue};
use crate::wcag::Violation;

/// WCAG rules that report a control without an accessible name or label: what
/// the screen-reader audit reports as an empty announcement.
const NAME_RULES: &[&str] = &[
    "buttons/name-missing",
    "forms/label-missing",
    "images/area-alt-missing",
    "images/input-alt-missing",
    "links/name-missing",
    "names/required-missing",
    "summary/name-missing",
];

/// Links the findings of one page that describe the same defect. Expects the
/// findings in `action_order` and keeps that order.
pub(crate) fn link_same_defects(
    findings: &mut [NormalizedFinding],
    violations: &[Violation],
    screen_reader: Option<&ScreenReaderSummary>,
) {
    // Finding index -> indices of the findings that lead it.
    let mut leads: Vec<(usize, Vec<usize>)> = Vec::new();

    let mut by_defect: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, finding) in findings.iter().enumerate() {
        if !same_cause_other_measure(&finding.contract.cause) {
            by_defect.entry(defect_key(finding)).or_default().push(i);
        }
    }
    for group in by_defect.values().filter(|group| group.len() > 1) {
        // `min_by_key` keeps the first of equals, the more urgent one.
        let lead = *group
            .iter()
            .min_by_key(|&&i| lead_rank(&findings[i]))
            .expect("the group is not empty");
        leads.extend(
            group
                .iter()
                .filter(|&&i| i != lead)
                .map(|&i| (i, vec![lead])),
        );
    }

    if let Some(screen_reader) = screen_reader {
        for (i, finding) in findings.iter().enumerate() {
            let issues: Vec<&SrAuditIssue> = screen_reader
                .issues
                .iter()
                .filter(|issue| represents_screen_reader_issue(finding, issue))
                .collect();
            if let Some(rules) = name_rules_covering(&issues, violations) {
                let lead = (0..findings.len())
                    .filter(|&j| rules.contains(findings[j].rule_id.as_str()))
                    .collect();
                leads.push((i, lead));
            }
        }
    }

    for (i, lead) in leads {
        let relevance = lead
            .iter()
            .map(|&j| &findings[j].bfsg_relevance)
            .max_by_key(|relevance| relevance_rank(relevance))
            .expect("a merged finding has a leading one")
            .clone();
        let priority = findings[lead[0]].remediation_priority.clone();
        let visibility = findings[i].report_visibility;
        for &j in &lead {
            // The leading finding speaks for the merged one in the report, so
            // it is shown wherever that one would have been.
            let shown = &mut findings[j].report_visibility;
            shown.executive |= visibility.executive;
            shown.standard |= visibility.standard;
            shown.technical |= visibility.technical;
        }
        findings[i].merged_into = lead.iter().map(|&j| findings[j].id.clone()).collect();
        findings[i].bfsg_relevance = relevance;
        findings[i].remediation_priority = priority;
    }
}

/// Which finding of a defect leads, lowest first: the WCAG rule, then a
/// confirmed failure before a review item, then a check with texts of its own
/// before HTML conformance, whose message is the checker's, then the finding
/// that is charged before one that only refers to the cause.
fn lead_rank(finding: &NormalizedFinding) -> (bool, bool, bool, bool, bool) {
    (
        finding.category() != "wcag",
        finding.contract.outcome != FindingOutcome::Fail,
        finding.contract.domain == FindingDomain::HtmlConformance,
        !finding.contract.is_primary(),
        !finding.contract.scoring.charges(),
    )
}

fn relevance_rank(relevance: &str) -> u8 {
    match relevance {
        "high" => 2,
        "medium" => 1,
        _ => 0,
    }
}

/// The name rules that together report every element of `issues`; `None` when
/// one element is reported by the screen-reader audit alone.
fn name_rules_covering<'a>(
    issues: &[&SrAuditIssue],
    violations: &'a [Violation],
) -> Option<HashSet<&'a str>> {
    let mut rules = HashSet::new();
    for issue in issues {
        if issue.review || issue.affected_node_ids.is_empty() {
            return None;
        }
        for node in &issue.affected_node_ids {
            let reporting: Vec<&str> = violations
                .iter()
                .filter(|v| v.node_id == *node)
                .filter_map(|v| v.rule_id.as_deref())
                .filter(|rule| NAME_RULES.contains(rule))
                .collect();
            if reporting.is_empty() {
                return None;
            }
            rules.extend(reporting);
        }
    }
    (!rules.is_empty()).then_some(rules)
}

/// A page on which every defect of #1437 is reported by several checks: `lang`,
/// `alt`, a nameless link, an unlabelled field, the viewport and a skipped
/// heading level.
#[cfg(test)]
pub(crate) fn repeated_defects_page() -> crate::audit::AuditReport {
    use crate::model::WcagLevel;
    use crate::seo::SeoIssue;
    use crate::wcag::{Severity, WcagResults};

    let mut results = WcagResults::new();
    results.nodes_checked = 100;
    for (criterion, severity, rule, node) in [
        ("1.1.1", Severity::High, "images/alt-missing", "10"),
        ("1.1.1", Severity::High, "images/alt-missing", "11"),
        ("4.1.2", Severity::Critical, "links/name-missing", "20"),
        ("4.1.2", Severity::High, "buttons/name-missing", "21"),
        ("3.3.2", Severity::Critical, "forms/label-missing", "30"),
        ("3.1.1", Severity::High, "document/lang-missing", "1"),
    ] {
        results.add_violation(
            Violation::new(criterion, rule, WcagLevel::A, severity, "message", node)
                .with_rule_id(rule)
                .with_selector(format!("main .node-{node}")),
        );
    }
    let mut report = crate::audit::AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        results,
        100,
    );

    let conformance =
        |rule: &str, severity: &str, location: &str| crate::html_conform::HtmlConformFinding {
            rule_id: format!("assertion.{rule}"),
            severity: severity.to_string(),
            message: format!("Checker message of {rule}."),
            location: Some(location.to_string()),
            byte_offset: None,
            detail: None,
        };
    report = report.with_html_conform(crate::html_conform::HtmlConformAnalysis {
        score: 60,
        checked: true,
        error_count: 4,
        warning_count: 1,
        info_count: 0,
        distinct_defect_count: 4,
        findings: vec![
            conformance("elements.img-missing-alt", "error", "12:5"),
            conformance("elements.img-missing-alt", "error", "13:5"),
            // A second check of the same area for the same rule.
            conformance("elements.img-missing-alt-in-figure", "error", "14:5"),
            conformance("elements.html-missing-lang", "warning", "2:1"),
            conformance("headings.skip-level-h1-to-h3", "error", "20:1"),
            // A defect of its own: no rule on this page asks for it.
            conformance("ids.duplicate", "error", "30:9"),
        ],
        raw_html: None,
    });

    let mut seo = crate::seo::SeoAnalysis::default();
    seo.technical.issues.push(SeoIssue::new(
        "no_lang".to_string(),
        "Missing lang attribute on html element".to_string(),
        Severity::Medium,
    ));
    seo.headings.issues.push(SeoIssue::new(
        "skipped_level".to_string(),
        "Heading level skipped.".to_string(),
        Severity::Medium,
    ));
    seo.meta_issues.push(crate::seo::meta::MetaValidation::new(
        "viewport",
        crate::seo::meta::MetaIssueKind::MissingViewport,
        Default::default(),
        Severity::High,
        "",
    ));
    report = report.with_seo(seo);
    report = report.with_mobile(crate::mobile::MobileFriendliness {
        score: 40,
        viewport: Default::default(),
        touch_targets: Default::default(),
        font_sizes: Default::default(),
        content_sizing: Default::default(),
        issues: vec![crate::mobile::MobileIssue {
            category: "viewport".to_string(),
            issue_type: "missing_viewport".to_string(),
            message: "No mobile layout".to_string(),
            severity: Severity::Critical,
            impact: String::new(),
            values: Default::default(),
        }],
    });

    let mut sr = crate::screen_reader::build_sr_audit_report(
        "https://example.com",
        chrono::Utc::now(),
        &crate::AXTree::new(),
        "en",
        None,
    );
    let empty = |criterion: &str, nodes: &[&str], message: &str| SrAuditIssue {
        wcag_criterion: Some(criterion.to_string()),
        severity: "high".to_string(),
        affected_node_ids: nodes.iter().map(|n| n.to_string()).collect(),
        message: message.to_string(),
        review: false,
    };
    sr.issues = vec![
        empty("4.1.2", &["20", "21"], "Controls without a name."),
        empty("3.3.2", &["30"], "Form fields without a label."),
    ];
    report.screen_reader_audit = Some(sr);
    report
}

#[cfg(test)]
mod tests {
    use super::repeated_defects_page;
    use crate::audit::normalized::{normalize, NormalizedFinding, NormalizedReport};
    use crate::audit::AuditReport;

    fn normalized(report: &AuditReport) -> NormalizedReport {
        let normalized = normalize(report).normalized;
        normalized.validate().expect("the report contract holds");
        normalized
    }

    fn finding<'a>(report: &'a NormalizedReport, rule: &str) -> &'a NormalizedFinding {
        report
            .findings
            .iter()
            .find(|f| f.rule_id == rule)
            .unwrap_or_else(|| panic!("no finding {rule}"))
    }

    /// The rules whose findings lead `rule`, sorted.
    fn leads(report: &NormalizedReport, rule: &str) -> Vec<String> {
        let mut leads: Vec<String> = finding(report, rule)
            .merged_into
            .iter()
            .map(|id| {
                let lead = report.findings.iter().find(|f| f.id == *id);
                lead.expect("merged_into names a finding").rule_id.clone()
            })
            .collect();
        leads.sort();
        leads
    }

    #[test]
    fn each_defect_has_one_leading_finding() {
        let report = normalized(&repeated_defects_page());
        for (merged, expected) in [
            (
                "html_conform.assertion.elements.img-missing-alt",
                vec!["images/alt-missing"],
            ),
            (
                "html_conform.assertion.elements.img-missing-alt-in-figure",
                vec!["images/alt-missing"],
            ),
            (
                "html_conform.assertion.elements.html-missing-lang",
                vec!["document/lang-missing"],
            ),
            ("seo.technical.no_lang", vec!["document/lang-missing"]),
            // One issue over a link and a button: both cards name it.
            (
                "screen_reader.wcag_4_1_2",
                vec!["buttons/name-missing", "links/name-missing"],
            ),
            ("screen_reader.wcag_3_3_2", vec!["forms/label-missing"]),
            ("seo.meta.viewport", vec!["mobile.missing_viewport"]),
            // No WCAG finding: the check that is charged leads.
            (
                "html_conform.assertion.headings.skip-level-h1-to-h3",
                vec!["seo.headings.skipped_level"],
            ),
            ("html_conform.assertion.ids.duplicate", vec![]),
            ("images/alt-missing", vec![]),
        ] {
            assert_eq!(leads(&report, merged), expected, "{merged}");
        }
    }

    #[test]
    fn a_merged_finding_has_the_priority_and_relevance_of_its_lead() {
        let report = normalized(&repeated_defects_page());
        for merged in report.findings.iter().filter(|f| f.is_merged()) {
            let leads: Vec<_> = report
                .findings
                .iter()
                .filter(|f| merged.merged_into.contains(&f.id))
                .collect();
            assert!(leads.iter().all(|lead| !lead.is_merged()));
            assert!(
                leads
                    .iter()
                    .any(|lead| lead.bfsg_relevance == merged.bfsg_relevance
                        && lead.remediation_priority == merged.remediation_priority),
                "{}",
                merged.rule_id
            );
        }
    }

    /// The defect is flagged and charged as before: only the presentation is
    /// merged.
    #[test]
    fn merging_changes_no_score_flag_or_id() {
        let page = repeated_defects_page();
        let all = normalized(&page);
        let mut wcag_only = page.clone();
        wcag_only.html_conform = None;
        wcag_only.screen_reader_audit = None;
        let wcag = normalized(&wcag_only);
        assert_eq!(all.risk.legal_flags, wcag.risk.legal_flags);
        assert_eq!(all.risk.severe_legal_flags, wcag.risk.severe_legal_flags);
        assert_eq!(all.score, wcag.score);
        for finding in &wcag.findings {
            assert!(all.findings.iter().any(|f| f.id == finding.id));
        }
        // Nothing disappears from the findings.
        assert_eq!(
            finding(&all, "html_conform.assertion.elements.img-missing-alt").occurrence_count,
            2
        );
    }

    /// A control only the screen-reader audit finds keeps the finding its own.
    #[test]
    fn a_control_no_rule_names_keeps_the_screen_reader_finding() {
        let mut page = repeated_defects_page();
        if let Some(sr) = page.screen_reader_audit.as_mut() {
            sr.issues[0].affected_node_ids.push("99".to_string());
        }
        let report = normalized(&page);
        assert!(leads(&report, "screen_reader.wcag_4_1_2").is_empty());
        assert_eq!(
            leads(&report, "screen_reader.wcag_3_3_2"),
            vec!["forms/label-missing"]
        );
    }

    #[test]
    fn a_batch_lists_each_defect_once() {
        let report = normalized(&repeated_defects_page());
        let actions = crate::audit::normalized::aggregate_batch_findings(&[report.clone(), report]);
        assert!(actions.iter().all(|(f, _)| !f.is_merged()));
        assert!(actions
            .iter()
            .any(|(f, _)| f.rule_id == "images/alt-missing"));
    }

    #[test]
    fn merged_into_survives_the_json() {
        let report = normalized(&repeated_defects_page());
        let source = finding(&report, "seo.technical.no_lang");
        let json = serde_json::to_value(source).unwrap();
        assert_eq!(json["merged_into"][0], source.merged_into[0].as_str());
        let back: NormalizedFinding = serde_json::from_value(json).unwrap();
        assert_eq!(back.merged_into, source.merged_into);
        let lead = serde_json::to_value(finding(&report, "images/alt-missing")).unwrap();
        assert!(lead.get("merged_into").is_none());
    }
}
