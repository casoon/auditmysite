use crate::audit::normalized::*;
use crate::wcag::{Violation, WcagResults};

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
    let flag = |criterion: &str, level: WcagLevel, severity: Severity, selector: Option<&str>| {
        let mut v = Violation::new(criterion, "x", level, severity, "x", "42");
        if let Some(sel) = selector {
            v = v.with_selector(sel);
        }
        let mut results = WcagResults::new();
        results.add_violation(v);
        let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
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
            Violation::new("1.4.3", "x", WcagLevel::AA, severity, "x", "42").with_selector("p.x"),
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
