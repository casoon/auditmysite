use crate::audit::normalized::*;
use crate::model::FindingOrigin;
use crate::wcag::{Violation, WcagResults};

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
    let mut other = origin_violation("images/alt-missing", "n9", FindingOrigin::FirstParty, None);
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
