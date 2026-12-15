use crate::audit::normalized::*;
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
    use crate::security::{HeaderTier, SecurityAnalysis, SecurityHeaders, SecurityIssue, SslInfo};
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
                    console_errors: crate::best_practices::console_errors::ConsoleErrorsAnalysis {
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
            other => {
                panic!("scoring collector of module {other}: add its score assertion to this test")
            }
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
