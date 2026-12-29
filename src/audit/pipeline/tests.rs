use super::super::module::ModuleData;
use super::assembly::{measured_html_conform_score, reconcile_image_alt_count};
use super::*;
use crate::accessibility::AXTree;
use crate::audit::ModuleSet;
use crate::seo::SeoAnalysis;
use crate::wcag::{Violation, WcagResults};

/// The per-pass config drops the security module, but a run that asked for
/// security (and no performance) still collects best practices (#1276).
#[test]
fn security_without_performance_collects_best_practices_in_both_passes() {
    let cfg = PipelineConfig::default().with_modules(ModuleSet::none().with(Module::Security));
    for viewport in [Viewport::Desktop, Viewport::Mobile] {
        assert!(
            crate::audit::catalog::best_practices::collects_best_practices(
                &cfg.for_viewport(viewport)
            )
        );
    }
    let seo_only = PipelineConfig::default().with_modules(ModuleSet::none().with(Module::Seo));
    assert!(
        !crate::audit::catalog::best_practices::collects_best_practices(
            &seo_only.for_viewport(Viewport::Mobile)
        )
    );
}
use crate::browser::ThrottleProfile;
use crate::seo::HtmlValidationKind;
// Nur noch im Test gebraucht: Der Produktivpfad setzt seit der Umstellung
// auf die geteilten Regeln keine Schwere mehr selbst.
use crate::wcag::Severity;

#[test]
fn reconcile_image_alt_count_overwrites_page_health_with_canonical_wcag_count() {
    // #574: page_health's raw DOM probe found 42 <img> without an alt
    // attribute, but only 3 of those actually violate WCAG 1.1.1 (the
    // rest are AT-ignored/legitimately decorative) -- the reconciled
    // report must show the canonical WCAG count everywhere, not the raw
    // DOM count.
    let mut wcag_results = WcagResults::new();
    for _ in 0..3 {
        wcag_results.add_violation(Violation::new(
            "1.1.1",
            "Non-text Content",
            WcagLevel::A,
            Severity::High,
            "Image is missing alternative text",
            "node-1",
        ));
    }
    let mut report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        wcag_results,
        100,
    );
    let seo = SeoAnalysis {
        page_health: Some(crate::seo::page_health::PageHealthAnalysis {
            images_without_alt: 42,
            html_issues: vec![crate::seo::html_validation_issue(
                HtmlValidationKind::ImagesWithoutAlt,
                42,
                crate::taxonomy::Severity::High,
                Vec::new(),
            )],
            ..Default::default()
        }),
        ..Default::default()
    };
    report = report.with_seo(seo);

    reconcile_image_alt_count(&mut report);

    let page_health = report.discoverability.seo.unwrap().page_health.unwrap();
    assert_eq!(page_health.images_without_alt, 3);
    let issue = page_health
        .html_issues
        .iter()
        .find(|i| i.issue_type == HtmlValidationKind::ImagesWithoutAlt.issue_type())
        .expect("html_issues entry should still be present");
    assert_eq!(issue.count, Some(3));
    assert_eq!(issue.message, "3 <img> without alt");
}

#[test]
fn reconcile_image_alt_count_removes_entry_when_canonical_count_is_zero() {
    let report_base = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        100,
    );
    let seo = SeoAnalysis {
        page_health: Some(crate::seo::page_health::PageHealthAnalysis {
            images_without_alt: 5,
            html_issues: vec![crate::seo::html_validation_issue(
                HtmlValidationKind::ImagesWithoutAlt,
                5,
                crate::taxonomy::Severity::High,
                Vec::new(),
            )],
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut report = report_base.with_seo(seo);

    reconcile_image_alt_count(&mut report);

    let page_health = report.discoverability.seo.unwrap().page_health.unwrap();
    assert_eq!(page_health.images_without_alt, 0);
    assert!(!page_health
        .html_issues
        .iter()
        .any(|i| i.issue_type == HtmlValidationKind::ImagesWithoutAlt.issue_type()));
}

#[test]
fn active_module_labels_follow_pipeline_flags() {
    let config = PipelineConfig::default();
    let expected = vec![
        "Accessibility",
        "Accessibility Journey",
        "Best Practices",
        "HTML Conformance",
        "Mobile",
        "Performance",
        "Security",
        "SEO",
        "Tech Stack",
    ];
    assert_eq!(config.active_module_labels(), expected);
}

#[test]
fn matrix_subcheck_ids_are_the_collector_ids() {
    use crate::audit::support_matrix::{ExtraCheck, MATRIX};
    let id = |check| {
        MATRIX
            .iter()
            .find(|s| s.check == check)
            .unwrap()
            .subchecks
            .first()
            .copied()
    };
    assert_eq!(
        id(ExtraCheck::ThirdPartyIsolation),
        Some(crate::performance::third_party::ISOLATION.id)
    );
    #[cfg(feature = "experimental")]
    assert_eq!(
        id(ExtraCheck::SsrContent),
        Some(crate::content_visibility::ssr_gap::SSR_GAP.id)
    );
}

fn report_with_run(module: &str) -> AuditReport {
    let mut report = AuditReport::new(
        "https://example.com".into(),
        WcagLevel::AA,
        WcagResults::new(),
        0,
    );
    report
        .accessibility
        .execution
        .module_runs
        .push(crate::audit::ModuleRun {
            module: module.into(),
            status: crate::audit::ExecutionStatus::Completed,
            viewports: vec![],
            subchecks: vec![],
            reason_code: None,
            message: None,
        });
    report
}

/// A requested isolation pass that cannot run leaves a recorded outcome:
/// Failed without baseline, NotApplicable without third-party origins —
/// and the module run no longer reads as cleanly completed.
#[test]
fn skipped_isolation_leaves_a_recorded_outcome() {
    use crate::audit::collection::CollectionState;
    let isolation = &crate::performance::third_party::ISOLATION;
    assert!(isolation_skip_outcome(Some(2)).is_none());
    for (origins, state, status) in [
        (
            None,
            CollectionState::Failed,
            crate::audit::ExecutionStatus::Failed,
        ),
        (
            Some(0),
            CollectionState::NotApplicable,
            crate::audit::ExecutionStatus::Completed,
        ),
    ] {
        let mut report = report_with_run("performance");
        record_extra_outcome(
            &mut report,
            isolation,
            isolation_skip_outcome(origins).unwrap(),
        );
        let run = &report.accessibility.execution.module_runs[0];
        let sub = run
            .subchecks
            .iter()
            .find(|s| s.subcheck == isolation.id)
            .expect("subcheck recorded");
        assert_eq!(sub.state, Some(state), "{origins:?}");
        assert_eq!(run.status, status, "{origins:?}");
        assert!(sub.reason_code.is_some());
    }
}

/// The cache fingerprint keeps the form it had with the seven `check_*`
/// fields (#933). The expected strings are written out from that format,
/// not taken from a run; only the crate version is filled in. A `CACHE_FMT`
/// bump changes `fmt=` here and nothing else.
#[test]
fn audit_signature_keeps_its_form_with_the_module_set() {
    let version = env!("CARGO_PKG_VERSION");

    assert_eq!(
        PipelineConfig::default().audit_signature(),
        format!(
            "v={version};fmt=37;level=AA;perf=1;seo=1;sec=1;mobile=1;html_conform=1;\
             privacy=0;isolate_tp_impact=0;perf_runs=3;ssr_content=0;stack=1;experimental=;\
             consent=0;interactive=Full;state_changes=0;journey_budget_ms=15000;\
             session=isolated;accept_language=en-US,en;user_agent=;images=1;stability_budget_ms=1500;state_id=;state=;lang=en;disabled=;enabled_only=;\
             exclude=[data-audit-exclude];display=site_default;\
             indexable=IndexabilityExpectation {{ expected: None, source: Undeclared }}"
        )
    );

    let mut narrowed = PipelineConfig::default()
        .with_wcag_level(WcagLevel::AAA)
        .with_modules(ModuleSet::none().with(Module::Seo).with(Module::Privacy))
        .with_interactive(crate::model::InteractiveMode::Off);
    narrowed.lang = "de".to_string();
    assert_eq!(
        narrowed.audit_signature(),
        format!(
            "v={version};fmt=37;level=AAA;perf=0;seo=1;sec=0;mobile=0;html_conform=0;\
             privacy=1;isolate_tp_impact=0;perf_runs=3;ssr_content=0;stack=0;experimental=;\
             consent=0;interactive=Off;state_changes=0;journey_budget_ms=15000;\
             session=isolated;accept_language=en-US,en;user_agent=;images=1;stability_budget_ms=1500;state_id=;state=;lang=de;disabled=;enabled_only=;\
             exclude=[data-audit-exclude];display=site_default;\
             indexable=IndexabilityExpectation {{ expected: None, source: Undeclared }}"
        )
    );

    // Each module sets its own key and no other.
    let keys = [
        (Module::Performance, "perf"),
        (Module::Seo, "seo"),
        (Module::Security, "sec"),
        (Module::Mobile, "mobile"),
        (Module::HtmlConform, "html_conform"),
        (Module::Privacy, "privacy"),
        (Module::Stack, "stack"),
    ];
    for (module, _) in keys {
        let signature = PipelineConfig::default()
            .with_modules(ModuleSet::none().with(module))
            .audit_signature();
        for (other, key) in keys {
            let expected = format!(";{key}={};", u8::from(other == module));
            assert!(signature.contains(&expected), "{module:?}: {signature}");
        }
    }
}

fn test_pipeline_config() -> PipelineConfig {
    let mut config = PipelineConfig::default()
        .with_modules(
            ModuleSet::none()
                .with(Module::Performance)
                .with(Module::Seo)
                .with(Module::Mobile),
        )
        .with_interactive(crate::model::InteractiveMode::Off);
    config.lang = "de".to_string();
    config
}

#[test]
fn audit_signature_changes_with_audit_relevant_options() {
    let base = test_pipeline_config();
    let base_sig = base.audit_signature();

    // WCAG level changes the signature.
    let mut other = test_pipeline_config();
    other.wcag_level = WcagLevel::AAA;
    assert_ne!(base_sig, other.audit_signature());

    // Toggling a module changes the signature.
    let mut other = test_pipeline_config();
    other.modules = other.modules.with(Module::Security);
    assert_ne!(base_sig, other.audit_signature());

    // Repeated performance runs store a spread a single run does not (#791).
    let mut other = test_pipeline_config();
    other.perf_runs = 1;
    assert_ne!(base_sig, other.audit_signature());

    // Consent handling changes the signature.
    let mut other = test_pipeline_config();
    other.dismiss_consent = true;
    assert_ne!(base_sig, other.audit_signature());

    // Interactive budget changes the possible journey findings.
    let mut other = test_pipeline_config();
    other.journey_budget_ms += 1;
    assert_ne!(base_sig, other.audit_signature());

    // Output language drives locale-dependent detection/text in the cached
    // report, so it must invalidate the cache (#405).
    let mut other = test_pipeline_config();
    other.lang = "en".to_string();
    assert_ne!(base_sig, other.audit_signature());

    // Disabling a rule changes which findings can appear (#560).
    let mut other = test_pipeline_config();
    other.rule_filter.disabled_rules = vec!["color-contrast".to_string()];
    assert_ne!(base_sig, other.audit_signature());
}

#[test]
fn audit_signature_ignores_non_content_options() {
    let base = test_pipeline_config();
    let base_sig = base.audit_signature();

    // Timeout, verbosity, persistence and screenshots do not affect findings.
    let mut other = test_pipeline_config();
    other.timeout_secs = 120;
    other.verbose = true;
    other.persist_artifacts = false;
    other.capture_screenshots = true;
    other.capture_element_evidence = true;
    assert_eq!(base_sig, other.audit_signature());
}

#[test]
fn for_viewport_desktop_disables_seo_security_mobile_stack() {
    let config = PipelineConfig::default();
    let desktop = config.for_viewport(Viewport::Desktop);

    assert!(!desktop.modules.contains(Module::Seo));
    assert!(!desktop.modules.contains(Module::Security));
    assert!(!desktop.modules.contains(Module::Mobile));
    assert!(!desktop.modules.contains(Module::Stack));
    assert_eq!(
        desktop.modules.contains(Module::Performance),
        config.modules.contains(Module::Performance)
    );
}

#[test]
fn for_viewport_mobile_disables_security() {
    let config = PipelineConfig::default();
    let mobile = config.for_viewport(Viewport::Mobile);

    assert!(!mobile.modules.contains(Module::Security));
    assert_eq!(
        mobile.modules.contains(Module::Seo),
        config.modules.contains(Module::Seo)
    );
    assert_eq!(
        mobile.modules.contains(Module::Mobile),
        config.modules.contains(Module::Mobile)
    );
    assert_eq!(
        mobile.modules.contains(Module::Stack),
        config.modules.contains(Module::Stack)
    );
}

#[test]
fn desktop_score_input_includes_shared_page_rules_only() {
    let v = |rule: &str, axe_id: &str| {
        Violation::new(rule, rule, WcagLevel::A, Severity::High, "msg", "node-1")
            .with_rule_id(axe_id)
    };
    let desktop = [v("2.1.2", "keyboard-trap")];
    let mobile = [
        v("4.1.1", wcag::rules::HTML_CONTENT_MODEL_RULE.axe_id),
        v("1.4.10", wcag::rules::REFLOW_RULE.axe_id),
        v("4.1.2", "button-name"),
    ];

    let ids: Vec<_> = shared_page_rule_refs(desktop.iter(), mobile.iter())
        .into_iter()
        .filter_map(|v| v.rule_id.as_deref())
        .collect();

    assert_eq!(
        ids,
        [
            "keyboard-trap",
            wcag::rules::HTML_CONTENT_MODEL_RULE.axe_id,
            wcag::rules::REFLOW_RULE.axe_id,
        ]
    );
}

/// #1169: the score the action simulation recomputes from the merged,
/// viewport-tagged violations is the score the pipeline computes from the
/// two passes.
#[test]
fn merged_violations_reproduce_the_viewport_blend() {
    let v = |rule: &str, axe_id: &str, selector: &str| {
        Violation::new(rule, rule, WcagLevel::AA, Severity::Medium, "msg", selector)
            .with_rule_id(axe_id)
            .with_selector(selector)
    };
    let mut desktop = WcagResults::new();
    desktop.add_violation(v("1.4.3", "contrast/text-insufficient", "p.a"));
    desktop.add_violation(v("2.4.4", "links/generic-name", "a.more"));
    let mut mobile = WcagResults::new();
    mobile.add_violation(v("1.4.3", "contrast/text-insufficient", "p.a"));
    mobile.add_violation(v("2.5.8", "targets/size", "button.t"));
    mobile.add_violation(v("2.5.8", "targets/size", "button.u"));
    mobile.add_violation(v("1.1.1", "images/alt-missing", "img.hero"));
    mobile.add_violation(v("4.1.2", "buttons/name-missing", "button.menu"));
    mobile.add_violation(v(
        "1.3.1",
        wcag::rules::HTML_CONTENT_MODEL_RULE.axe_id,
        "ul.nav",
    ));

    let (d, m) = AccessibilityScorer::viewport_scores(
        &desktop.violations.iter().collect::<Vec<_>>(),
        &mobile.violations.iter().collect::<Vec<_>>(),
    );
    let (d, m) = (
        AccessibilityScorer::displayed_score(d),
        AccessibilityScorer::displayed_score(m),
    );
    assert_ne!(d, m, "the blend has to matter");
    let merged = merge_wcag_violations(&desktop, &mobile);
    let expected = AccessibilityScorer::cap_aggregated_score(
        AccessibilityScorer::weighted_viewport_score(m, d),
        &merged.violations,
    );
    assert_eq!(
        AccessibilityScorer::page_score(&merged.violations.iter().collect::<Vec<_>>(), true),
        expected
    );
}

#[test]
fn test_merge_wcag_violations_dedup() {
    fn make_v(rule: &str, selector: &str) -> Violation {
        let mut v = Violation::new(rule, rule, WcagLevel::A, Severity::High, "msg", "node-1");
        v.selector = Some(selector.to_string());
        v
    }

    let desktop = WcagResults {
        violations: vec![
            make_v("1.1.1", "#img1"),  // shared
            make_v("2.4.4", "#link1"), // desktop-only
        ],
        warnings: vec![],
        positives: vec![],
        not_testables: vec![],
        passes: 5,
        incomplete: 0,
        nodes_checked: 100,
        rule_outcomes: vec![],
        localized_texts: Default::default(),
    };
    let mobile = WcagResults {
        violations: vec![
            make_v("1.1.1", "#img1"),  // shared
            make_v("1.4.3", "#text1"), // mobile-only
        ],
        warnings: vec![],
        positives: vec![],
        not_testables: vec![],
        passes: 4,
        incomplete: 0,
        nodes_checked: 90,
        rule_outcomes: vec![],
        localized_texts: Default::default(),
    };

    let merged = merge_wcag_violations(&desktop, &mobile);
    assert_eq!(merged.violations.len(), 3); // 1 shared + 1 desktop-only + 1 mobile-only

    let shared = merged
        .violations
        .iter()
        .find(|v| v.rule == "1.1.1")
        .unwrap();
    assert!(shared.tags.contains(&"both-viewports".to_string()));

    let desktop_only = merged
        .violations
        .iter()
        .find(|v| v.rule == "2.4.4")
        .unwrap();
    assert!(desktop_only.tags.contains(&"desktop-only".to_string()));

    let mobile_only = merged
        .violations
        .iter()
        .find(|v| v.rule == "1.4.3")
        .unwrap();
    assert!(mobile_only.tags.contains(&"mobile-only".to_string()));

    assert_eq!(merged.passes, 5); // max of desktop/mobile
    assert_eq!(merged.nodes_checked, 100);
}

#[test]
fn test_merge_wcag_violations_repeated_selector_pairs_one_to_one() {
    fn make_v(selector: &str) -> Violation {
        let mut v = Violation::new(
            "1.3.1",
            "1.3.1",
            WcagLevel::A,
            Severity::Low,
            "msg",
            "document",
        );
        v.selector = Some(selector.to_string());
        v
    }
    let results = |n: usize| WcagResults {
        violations: (0..n).map(|_| make_v("ul.link-list__list")).collect(),
        warnings: vec![],
        positives: vec![],
        not_testables: vec![],
        passes: 0,
        incomplete: 0,
        nodes_checked: 0,
        rule_outcomes: vec![],
        localized_texts: Default::default(),
    };

    let merged = merge_wcag_violations(&results(18), &results(18));
    assert_eq!(merged.violations.len(), 18);
    assert!(merged
        .violations
        .iter()
        .all(|v| v.tags.contains(&"both-viewports".to_string())));

    // One element more on desktop stays one desktop-only occurrence.
    let merged = merge_wcag_violations(&results(3), &results(2));
    assert_eq!(merged.violations.len(), 3);
    let desktop_only = merged
        .violations
        .iter()
        .filter(|v| v.tags.contains(&"desktop-only".to_string()))
        .count();
    assert_eq!(desktop_only, 1);
}

/// #527 drops a warning only when the *same rule* already stands as a
/// violation on the element -- two shared rules under one criterion on
/// `<html>` are two findings (#690).
#[test]
fn test_merge_keeps_warning_of_another_rule_on_the_same_element() {
    let v = |rule_id: &str| {
        Violation::new(
            "2.4.1",
            "Bypass",
            WcagLevel::A,
            Severity::High,
            rule_id,
            "3",
        )
        .with_selector("html")
        .with_rule_id(rule_id)
    };
    let pass = || WcagResults {
        violations: vec![v("landmarks/main-missing")],
        warnings: vec![
            v("keyboard/skip-link-missing").as_warning(),
            v("landmarks/main-missing").as_warning(),
        ],
        ..WcagResults::new()
    };

    let merged = merge_wcag_violations(&pass(), &pass());
    let warnings: Vec<_> = merged
        .warnings
        .iter()
        .filter_map(|w| w.rule_id.as_deref())
        .collect();
    assert_eq!(warnings, vec!["keyboard/skip-link-missing"]);
}

/// Two different buttons with the same short selector: the fail on one
/// must not swallow the review on the other (#692, label-in-name).
#[test]
fn test_merge_keeps_warning_on_another_element_with_same_selector() {
    let v = |backend: i64| {
        let mut v = Violation::new(
            "2.5.3",
            "Label in Name",
            WcagLevel::A,
            Severity::Medium,
            "label-in-name/mismatch",
            "3",
        )
        .with_selector("button")
        .with_rule_id("label-in-name/mismatch");
        v.backend_node_id = Some(backend);
        v
    };
    let pass = || WcagResults {
        violations: vec![v(10)],
        warnings: vec![v(20).as_warning(), v(10).as_warning()],
        ..WcagResults::new()
    };

    let merged = merge_wcag_violations(&pass(), &pass());
    let backends: Vec<_> = merged
        .warnings
        .iter()
        .filter_map(|w| w.backend_node_id)
        .collect();
    assert_eq!(backends, vec![20]);
}

#[test]
fn test_merge_wcag_violations_empty_desktop() {
    fn make_v(rule: &str, selector: &str) -> Violation {
        let mut v = Violation::new(rule, rule, WcagLevel::A, Severity::High, "msg", "node-1");
        v.selector = Some(selector.to_string());
        v
    }

    let desktop = WcagResults {
        violations: vec![],
        warnings: vec![],
        positives: vec![],
        not_testables: vec![],
        passes: 0,
        incomplete: 0,
        nodes_checked: 0,
        rule_outcomes: vec![],
        localized_texts: Default::default(),
    };
    let mobile = WcagResults {
        violations: vec![make_v("1.1.1", "#img1"), make_v("1.4.3", "#text1")],
        warnings: vec![],
        positives: vec![],
        not_testables: vec![],
        passes: 3,
        incomplete: 0,
        nodes_checked: 50,
        rule_outcomes: vec![],
        localized_texts: Default::default(),
    };

    let merged = merge_wcag_violations(&desktop, &mobile);
    assert_eq!(merged.violations.len(), 2);
    assert!(merged
        .violations
        .iter()
        .all(|v| v.tags.contains(&"mobile-only".to_string())));
    assert_eq!(merged.passes, 3);
    assert_eq!(merged.nodes_checked, 50);
}

#[test]
fn test_merge_wcag_violations_empty_mobile() {
    fn make_v(rule: &str, selector: &str) -> Violation {
        let mut v = Violation::new(rule, rule, WcagLevel::A, Severity::High, "msg", "node-1");
        v.selector = Some(selector.to_string());
        v
    }

    let desktop = WcagResults {
        violations: vec![make_v("2.4.4", "#link1")],
        warnings: vec![],
        positives: vec![],
        not_testables: vec![],
        passes: 7,
        incomplete: 0,
        nodes_checked: 80,
        rule_outcomes: vec![],
        localized_texts: Default::default(),
    };
    let mobile = WcagResults {
        violations: vec![],
        warnings: vec![],
        positives: vec![],
        not_testables: vec![],
        passes: 4,
        incomplete: 0,
        nodes_checked: 60,
        rule_outcomes: vec![],
        localized_texts: Default::default(),
    };

    let merged = merge_wcag_violations(&desktop, &mobile);
    assert_eq!(merged.violations.len(), 1);
    assert!(merged
        .violations
        .iter()
        .all(|v| v.tags.contains(&"desktop-only".to_string())));
    assert_eq!(merged.passes, 7); // max
    assert_eq!(merged.nodes_checked, 80); // max
}

#[test]
fn test_merge_wcag_violations_contradictory_severity_preserves_critical() {
    use crate::wcag::Severity;

    let mut desktop_v = Violation::new(
        "1.4.3",
        "Contrast",
        WcagLevel::AA,
        Severity::Critical,
        "msg",
        "node-1",
    );
    desktop_v.selector = Some("#text1".to_string());

    let mut mobile_v = Violation::new(
        "1.4.3",
        "Contrast",
        WcagLevel::AA,
        Severity::High,
        "msg",
        "node-1",
    );
    mobile_v.selector = Some("#text1".to_string());

    let desktop = WcagResults {
        violations: vec![desktop_v],
        warnings: vec![],
        positives: vec![],
        not_testables: vec![],
        passes: 0,
        incomplete: 0,
        nodes_checked: 0,
        rule_outcomes: vec![],
        localized_texts: Default::default(),
    };
    let mobile = WcagResults {
        violations: vec![mobile_v],
        warnings: vec![],
        positives: vec![],
        not_testables: vec![],
        passes: 0,
        incomplete: 0,
        nodes_checked: 0,
        rule_outcomes: vec![],
        localized_texts: Default::default(),
    };

    let merged = merge_wcag_violations(&desktop, &mobile);
    assert_eq!(merged.violations.len(), 1);
    let v = &merged.violations[0];
    // A supported viewport's critical finding cannot be downgraded by
    // the other viewport's less severe observation of the same defect.
    assert_eq!(v.severity, Severity::Critical);
    assert!(v.tags.contains(&"both-viewports".to_string()));
}

/// #767: html-conform declining the document reports `checked: false`
/// with the neutral score 100. On the viewport path that 100 must not
/// enter the blend; a measured 0 must.
#[test]
fn unchecked_html_conformance_stays_out_of_the_viewport_blend() {
    let html = |checked: bool, score: u32| crate::html_conform::HtmlConformAnalysis {
        score,
        checked,
        error_count: 0,
        warning_count: 0,
        info_count: 0,
        distinct_defect_count: 0,
        findings: Vec::new(),
        raw_html: None,
    };
    let blend = |hc: Option<&crate::html_conform::HtmlConformAnalysis>| {
        compute_viewport_site_quality(
            60.0,
            &[("HTML Conformance", measured_html_conform_score(hc))],
        )
    };
    // Unchecked: accessibility alone, whatever score the struct carries.
    assert_eq!(blend(Some(&html(false, 100))), 60);
    assert_eq!(blend(None), 60);
    // Measured 0 counts at the published weight 5 against 40:
    // (60*40 + 0*5) / 45 = 53.3.
    assert_eq!(blend(Some(&html(true, 0))), 53);
}

#[test]
fn test_compute_viewport_site_quality_acc_only() {
    assert_eq!(compute_viewport_site_quality(80.0, &[]), 80);
}

#[test]
fn test_compute_viewport_site_quality_with_perf() {
    // acc=80 (40%) + perf=60 (20%) → (80*40 + 60*20) / 60 = 4400/60 ≈ 73
    let result = compute_viewport_site_quality(80.0, &[("Performance", Some(60))]);
    assert_eq!(result, 73);
}

/// The viewport path uses the published module weights — SEO
/// 15, HTML conformance 5 — so with every module on one viewport it is
/// the module-weighted mean over the 90 non-security points. a real
/// corporate site, mobile: (49·40 + 77·20 + 65·15 + 80·10 + 62·5) / 90 = 62.06.
/// The old path (SEO 20, no HTML conformance) gave 62.2; asymmetric
/// scores show the difference.
#[test]
fn viewport_site_quality_uses_the_published_module_weights() {
    let modules = |seo: u32, hc: u32| {
        compute_viewport_site_quality(
            49.0,
            &[
                ("Performance", Some(77)),
                ("SEO", Some(seo)),
                ("Mobile", Some(80)),
                ("HTML Conformance", Some(hc)),
            ],
        )
    };
    assert_eq!(modules(65, 62), 62);
    // SEO 100, HTML conformance 0: weights 15/5 give 64, the old 20/0
    // gave 70.
    assert_eq!(modules(100, 0), 64);
    // Unmeasured performance drops out instead of counting as 0.
    assert_eq!(
        compute_viewport_site_quality(80.0, &[("Performance", None)]),
        80
    );
}

/// #771: the raw viewport path against an independent weight table, for
/// every subset of the four modules it blends and boundary accessibility
/// scores. Weights are written out here (Accessibility 40, Performance
/// 20, SEO 15, Mobile 10, HTML 5; Security joins after the blend), not
/// read from `taxonomy`, so a drifting weight fails.
#[test]
fn weighted_site_quality_is_the_viewport_blend_and_not_a_module_weight() {
    // 70 % mobile, 30 % desktop, rounded.
    assert_eq!(viewport_weighted_site_quality(100, 0), 70);
    assert_eq!(viewport_weighted_site_quality(0, 100), 30);
    assert_eq!(viewport_weighted_site_quality(80, 60), 74);
    // Equal passes blend to themselves: no module weight sneaks in.
    for v in [0, 1, 49, 100] {
        assert_eq!(viewport_weighted_site_quality(v, v), v);
    }
    // Mobile: accessibility 100 (weight 40) with performance 0 (weight 20)
    // gives 67; the blend is 0.7 * 67 + 0.3 * 100 = 77, whatever the
    // module weights are: it stays a labelled viewport blend.
    let mobile = compute_viewport_site_quality(100.0, &[("Performance", Some(0))]);
    let desktop = compute_viewport_site_quality(100.0, &[]);
    assert_eq!(desktop, 100);
    assert_eq!(mobile, 67);
    assert_eq!(viewport_weighted_site_quality(mobile, desktop), 77);
}

#[test]
fn viewport_site_quality_matches_the_published_weights_for_every_subset() {
    let table = [
        ("Performance", 20.0, 35u32),
        ("SEO", 15.0, 80),
        ("Mobile", 10.0, 55),
        ("HTML Conformance", 5.0, 10),
    ];
    for mask in 0..16 {
        for acc in [0u32, 49, 70, 100] {
            let modules: Vec<(&str, Option<u32>)> = table
                .iter()
                .enumerate()
                .map(|(i, (name, _, score))| (*name, (mask >> i & 1 == 1).then_some(*score)))
                .collect();
            let (mut sum, mut weight) = (acc as f64 * 40.0, 40.0);
            for (i, (_, w, score)) in table.iter().enumerate() {
                if mask >> i & 1 == 1 {
                    sum += *score as f64 * w;
                    weight += w;
                }
            }
            assert_eq!(
                compute_viewport_site_quality(acc as f32, &modules),
                (sum / weight).round() as u32,
                "subset {mask:04b}, accessibility {acc}"
            );
        }
    }
}

#[test]
fn failed_page_rule_is_not_reported_as_clean() {
    let marker =
        crate::wcag::technical_rule_failure_for("reflow", WcagLevel::AA, "dom_evaluation_failed");
    let (outcome, visible) = page_rule_outcome("reflow", Some("1.4.10"), "mobile", vec![marker]);

    assert!(visible.is_empty());
    assert!(crate::wcag::rule_run_errored(&outcome));
    assert_eq!(outcome.viewport.as_deref(), Some("mobile"));
    assert_eq!(outcome.reason.as_deref(), Some("dom_evaluation_failed"));
    // Das Kriterium muss auch am *nicht* gelaufenen Vermerk stehen --
    // sonst sagt der Bericht nicht, was ungeprueft blieb.
    assert_eq!(outcome.wcag, vec!["1.4.10".to_string()]);
}

#[test]
fn missing_requested_module_qualifies_audit() {
    let mut results = WcagResults::new();
    results.rule_outcomes.push(
        crate::wcag::RuleRun::ran("image_alt", 0)
            .with_wcag(["1.1.1"])
            .in_viewport("desktop"),
    );
    let mut report = AuditReport::new("https://example.com".to_string(), WcagLevel::AA, results, 1);
    report.accessibility.execution.scope.requested_modules =
        vec!["accessibility".to_string(), "seo".to_string()];

    ensure_requested_module_runs(&mut report);
    update_audit_quality(&mut report);

    assert_eq!(
        report
            .accessibility
            .execution
            .module_runs
            .iter()
            .find(|run| run.module == "accessibility")
            .unwrap()
            .status,
        crate::audit::ExecutionStatus::Completed
    );
    assert_eq!(
        report
            .accessibility
            .execution
            .module_runs
            .iter()
            .find(|run| run.module == "seo")
            .unwrap()
            .status,
        crate::audit::ExecutionStatus::Failed
    );
    assert!(report.accessibility.execution.quality.qualified_results);
}

/// #774: a header fetch that failed leaves `security` empty. The export
/// carries no Security score and no security finding, and the report is
/// qualified by the missing module: "not measured", never "all headers
/// missing" and never an unqualified pass.
#[test]
fn failed_security_fetch_is_not_measured_in_the_export() {
    let mut report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        1,
    );
    report.accessibility.execution.scope.requested_modules =
        vec!["accessibility".to_string(), "security".to_string()];
    assert!(report.security.is_none());

    ensure_requested_module_runs(&mut report);
    update_audit_quality(&mut report);

    let security = report
        .accessibility
        .execution
        .module_runs
        .iter()
        .find(|run| run.module == "security")
        .expect("the requested module has a run");
    assert_eq!(security.status, crate::audit::ExecutionStatus::Failed);
    let normalized = crate::audit::normalized::normalize(&report);
    assert!(normalized.normalized.execution.quality.qualified_results);
    assert!(normalized
        .normalized
        .module_scores
        .iter()
        .all(|m| m.name != "Security"));
    let json =
        serde_json::to_value(crate::output::UnifiedReport::single(&normalized, &report)).unwrap();
    let page = &json["pages"][0];
    assert!(page["findings"]
        .as_array()
        .unwrap()
        .iter()
        .all(|f| !f["rule_id"].as_str().unwrap_or("").starts_with("security.")));
    assert_eq!(page["audit_quality"]["qualified_results"], true);
}

/// #767: html-conform declining the document must qualify the run — an
/// unchecked module is a failed module run, never a measured 100.
#[test]
fn unchecked_html_module_qualifies_the_run() {
    let mut snapshot = SnapshotData {
        ax_tree: AXTree::new(),
        performance: None,
        seo: None,
        security: None,
        mobile: None,
        #[cfg(feature = "experimental")]
        ux: None,
        #[cfg(feature = "experimental")]
        journey: None,
        html_conform: None,
        tech_stack: None,
        best_practices: None,
        module_runs: Vec::new(),
    };
    let unchecked = crate::html_conform::HtmlConformAnalysis {
        score: 100,
        checked: false,
        error_count: 0,
        warning_count: 0,
        info_count: 0,
        distinct_defect_count: 0,
        findings: Vec::new(),
        raw_html: None,
    };
    snapshot.apply_module_data(
        "html_conform",
        Viewport::Desktop,
        ModuleData::HtmlConform(Box::new(unchecked)),
    );
    let run = snapshot
        .module_runs
        .iter()
        .find(|run| run.module == "html_conform")
        .expect("the collected module has a run");
    assert_eq!(run.status, crate::audit::ExecutionStatus::Failed);

    let mut results = WcagResults::new();
    results.rule_outcomes.push(
        crate::wcag::RuleRun::ran("image_alt", 0)
            .with_wcag(["1.1.1"])
            .in_viewport("desktop"),
    );
    let mut report = AuditReport::new("https://example.com".to_string(), WcagLevel::AA, results, 1);
    report.accessibility.execution.scope.requested_modules =
        vec!["accessibility".to_string(), "html_conform".to_string()];
    report.accessibility.execution.module_runs = snapshot.module_runs.clone();
    ensure_requested_module_runs(&mut report);
    update_audit_quality(&mut report);

    let normalized = crate::audit::normalize_checked(&report).unwrap();
    assert!(normalized.normalized.execution.quality.qualified_results);
    assert!(normalized
        .normalized
        .module_scores
        .iter()
        .all(|m| m.name != "HTML Conformance" || !m.contributes_to_site_quality_score));
}

#[test]
fn missing_throttled_profile_marks_performance_partial() {
    let mut report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        1,
    );
    report
        .accessibility
        .execution
        .module_runs
        .push(crate::audit::ModuleRun {
            module: "performance".to_string(),
            status: crate::audit::ExecutionStatus::Completed,
            ..Default::default()
        });

    attach_throttled_profile_subchecks(&mut report, &[]);

    let performance = report
        .accessibility
        .execution
        .module_runs
        .iter()
        .find(|run| run.module == "performance")
        .unwrap();
    assert_eq!(performance.status, crate::audit::ExecutionStatus::Partial);
    assert_eq!(
        performance.subchecks.len(),
        ThrottleProfile::AUTO_PROFILES.len()
    );
    assert!(performance
        .subchecks
        .iter()
        .all(|check| check.status == crate::audit::ExecutionStatus::Failed));
}
