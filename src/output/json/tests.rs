use super::*;
use crate::audit::normalized::{normalize, ModuleScoreEntry};
use crate::model::WcagLevel;
use crate::wcag::WcagResults;

fn first_page(report: &UnifiedReport) -> &PageEntry {
    &report.pages[0]
}

#[test]
fn test_single_envelope_shape() {
    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        500,
    );
    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);

    assert_eq!(unified.schema_version, "2.2");
    assert_eq!(unified.report_type, "single");
    assert_eq!(unified.pages.len(), 1);
    assert_eq!(unified.summary.url_count, 1);

    let output = unified.to_json(true).unwrap();
    assert!(output.contains("\"schema_version\": \"2.2\""));
    assert!(output.contains("\"report_type\": \"single\""));
    assert!(output.contains("\"metric_context\""));
    assert!(output.contains("\"higher_is_better\": true"));
    assert!(output.contains("example.com"));
    assert!(output.contains("\"accessibility_score\": 100"));
}

#[test]
fn test_management_risks_rationale_has_no_debug_format_leak() {
    // Regression (all 5 same-day live single-reports, 2026-08-31): perf/mobile
    // are Option<u32> and were formatted via `{:?}` in build_management_risks,
    // producing "performance Some(85), mobile Some(85)" literally in the JSON
    // rationale text instead of clean numbers/a "not measured" fallback.
    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        500,
    );
    let mut normalized = normalize(&report);
    normalized.normalized.risk.blocking_issues = 1;
    normalized.normalized.module_scores =
        vec![ModuleScoreEntry::new("Performance", 85, "measured", true)];
    let unified = UnifiedReport::single(&normalized, &report);

    for risk in &unified.summary.management_risks {
        assert!(
            !risk.rationale.contains("Some(") && !risk.rationale.contains("None"),
            "rationale leaks Rust Option debug format: {}",
            risk.rationale
        );
    }
    let performance = unified
        .summary
        .management_risks
        .iter()
        .find(|r| r.dimension == "Performance & mobile")
        .expect("Performance & mobile risk must be present");
    assert!(
        performance.rationale.contains("not measured"),
        "expected a clean fallback for the unmeasured mobile score: {}",
        performance.rationale
    );
}

#[test]
fn test_management_risks_reflect_blocking_issues_not_just_legal_flags() {
    // Regression (a shop site, 2026-08-31): overall risk_level
    // "medium", verdict "fail", 4 blocking
    // interaction issues (buttons without an accessible name, WCAG 4.1.2,
    // "medium" severity so legal_flags/critical/high all stayed 0) -- yet
    // every management_risks dimension previously read "low" regardless,
    // directly contradicting the report's own risk gate. "Legal / BFSG-EAA"
    // and "Conversion / usability" must escalate once blocking_issues > 0
    // even when legal_flags/critical/high are all zero.
    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        500,
    );
    let normalized = normalize(&report);
    let mut with_blockers = normalized.normalized.clone();
    with_blockers.risk.blocking_issues = 4;
    assert_eq!(with_blockers.severity_counts.critical, 0);
    assert_eq!(with_blockers.severity_counts.high, 0);
    assert_eq!(with_blockers.risk.legal_flags, 0);

    let risks = helpers::build_management_risks(std::slice::from_ref(&with_blockers));

    let legal = risks
        .iter()
        .find(|r| r.dimension == "Legal / BFSG-EAA")
        .expect("Legal / BFSG-EAA risk must be present");
    assert_ne!(legal.level, "low", "rationale: {}", legal.rationale);
    assert!(
        legal
            .rationale
            .contains("4 controls without an accessible name or role"),
        "rationale: {}",
        legal.rationale
    );

    let usability = risks
        .iter()
        .find(|r| r.dimension == "Conversion / usability")
        .expect("Conversion / usability risk must be present");
    assert_ne!(usability.level, "low", "rationale: {}", usability.rationale);
}

#[test]
fn test_single_summary_fields_present() {
    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        500,
    );
    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);

    assert_eq!(
        unified.summary.accessibility_score,
        Some(normalized.normalized.score)
    );
    assert_eq!(
        unified.summary.site_quality_score,
        Some(normalized.normalized.site_quality_score)
    );
    assert_eq!(unified.summary.violation_count, 0);
    assert_eq!(unified.summary.finding_count, 0);
    assert_eq!(unified.summary.finding_occurrence_count, 0);
    assert_eq!(unified.summary.occurrence_counts_scope, "wcag_only");
    assert_eq!(unified.summary.passed_url_count, 1);
    assert_eq!(unified.summary.failed_url_count, 0);
}

/// #651: the batch summary says how many URLs the scores cover out of how
/// many were attempted; single reports carry no such field.
#[test]
fn test_batch_summary_states_attempted_url_count() {
    let batch = BatchReport::from_reports(
        vec![AuditReport::new(
            "https://example.com/a".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        )],
        vec![crate::audit::BatchError {
            url: "https://example.com/b".to_string(),
            error: "Browser pool timeout: no page available after 615 seconds".to_string(),
            blocked_reason: None,
        }],
        200,
    );
    let json: serde_json::Value =
        serde_json::from_str(&UnifiedReport::batch(&batch).to_json(false).unwrap()).unwrap();
    assert_eq!(json["summary"]["url_count"], 1);
    assert_eq!(json["summary"]["attempted_url_count"], 2);
    assert_eq!(json["summary"]["coverage"]["succeeded"], 1);
    assert_eq!(json["summary"]["coverage"]["failed"], 1);
    assert_eq!(json["summary"]["coverage"]["attempted"], 2);
    assert_ne!(json["verdict"], "pass");
    assert_ne!(json["audit_quality"]["status"], "complete");
    assert_eq!(json["errors"][0]["url"], "https://example.com/b");

    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        500,
    );
    let normalized = normalize(&report);
    let single: serde_json::Value = serde_json::from_str(
        &UnifiedReport::single(&normalized, &report)
            .to_json(false)
            .unwrap(),
    )
    .unwrap();
    assert!(single["summary"].get("attempted_url_count").is_none());
}

#[test]
fn test_assessments_failures_en_status_and_artifact_manifest_are_serialized() {
    use crate::taxonomy::Severity;
    use crate::wcag::Violation;

    let mut results = WcagResults::new();
    results.add_warning(
        Violation::new(
            "1.3.1",
            "Structure warning",
            WcagLevel::A,
            Severity::Medium,
            "Verify the visual grouping.",
            "n1",
        )
        .with_rule_id("headings/skip-level"),
    );
    results.add_not_testable(
        Violation::new(
            "1.1.1",
            "Manual alternative review",
            WcagLevel::A,
            Severity::Medium,
            "Verify the text alternative in context.",
            "n2",
        )
        .with_rule_id("images/alt-missing"),
    );
    results.add_positive(
        Violation::new(
            "2.4.1",
            "Skip link present",
            WcagLevel::A,
            Severity::Low,
            "A skip link was detected.",
            "n3",
        )
        .with_rule_id("headings/none"),
    );
    results.rule_outcomes.push(
        crate::wcag::RuleRun::not_run("image_alt", crate::wcag::NotRun::Errored)
            .with_wcag(["1.1.1"])
            .in_viewport("mobile")
            .with_reason("dom_evaluation_failed"),
    );

    let mut report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        results,
        500,
    );
    report.accessibility.execution.quality = crate::audit::AuditQuality {
        status: crate::audit::AuditQualityStatus::Insufficient,
        qualified_results: true,
        failed_rule_checks: 1,
        partial_or_failed_modules: 0,
        reasons: vec!["rule_checks_failed".to_string()],
    };
    report.screen_reader_audit = Some(crate::screen_reader::build_sr_audit_report(
        &report.url,
        report.timestamp,
        &crate::AXTree::new(),
        "en",
        None,
    ));

    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let page = first_page(&unified);

    assert_eq!(page.accessibility_assessments.len(), 3);
    assert!(page
        .accessibility_assessments
        .iter()
        .any(|assessment| assessment.kind == "manual_review"));
    assert_eq!(unified.artifacts.len(), 1);
    assert_eq!(unified.artifacts[0].kind, "screen_reader_audit");

    let clause = page
        .detail
        .as_ref()
        .unwrap()
        .en301549_annex
        .clauses
        .iter()
        .find(|clause| clause.wcag == "1.1.1")
        .unwrap();
    assert_eq!(clause.status, En301549ClauseStatusKind::NotEvaluated);

    let output = unified.to_json(false).unwrap();
    assert!(!output.contains("/Users/"));
    assert!(!output.contains("stacktrace"));
}

/// "Lief nicht" ist nicht "bestanden": a criterion whose only rule recorded a
/// missing host measurement has no findings, yet the annex must not report
/// "no violations" for it.
#[test]
fn en301549_clause_is_not_evaluated_when_its_rule_lacked_a_capability() {
    let mut results = WcagResults::new();
    results.rule_outcomes.push(
        crate::wcag::RuleRun::not_run(
            "text-spacing/clipped",
            crate::wcag::NotRun::CapabilityMissing,
        )
        .with_wcag(["1.4.12"])
        .with_reason("host_measurement_missing"),
    );
    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        results,
        500,
    );
    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let clause = first_page(&unified)
        .detail
        .as_ref()
        .unwrap()
        .en301549_annex
        .clauses
        .iter()
        .find(|clause| clause.wcag == "1.4.12")
        .unwrap();
    assert_eq!(clause.status, En301549ClauseStatusKind::NotEvaluated);
}

#[test]
fn test_single_taxonomy_fields() {
    use crate::taxonomy::Severity;
    use crate::wcag::Violation;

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
        500,
    );
    let normalized = normalize(&report);
    let output = format_json_normalized(&normalized, &report, true).unwrap();

    assert!(output.contains("\"dimension\""));
    assert!(output.contains("\"subcategory\""));
    assert!(output.contains("\"issue_class\""));
    assert!(output.contains("\"aggregation_key\""));
    assert!(output.contains("\"user_impact\""));
    assert!(output.contains("\"principle_coverage\""));
}

#[test]
fn test_single_score_matches_normalized() {
    use crate::taxonomy::Severity;
    use crate::wcag::Violation;

    let mut results = WcagResults::new();
    results.add_violation(
        Violation::new(
            "1.1.1",
            "Alt",
            WcagLevel::A,
            Severity::High,
            "Missing",
            "n1",
        )
        .with_rule_id("images/alt-missing"),
    );

    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        results,
        500,
    );
    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let page = first_page(&unified);

    assert_eq!(page.accessibility_score, normalized.normalized.score);
    assert_eq!(page.grade, normalized.normalized.grade);
    assert_eq!(
        page.decision.verdict,
        normalized.normalized.decision.verdict
    );
}

/// #1169: a WCAG action carries its simulated score gain; the value is the
/// one on the finding, and it serializes as the schema describes.
#[test]
fn test_top_action_carries_the_simulated_score_gain() {
    use crate::taxonomy::Severity;
    use crate::wcag::Violation;

    let mut results = WcagResults::new();
    results.add_violation(
        Violation::new(
            "1.1.1",
            "Alt",
            WcagLevel::A,
            Severity::High,
            "Missing",
            "n1",
        )
        .with_rule_id("images/alt-missing"),
    );
    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        results,
        500,
    );
    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let json = serde_json::to_value(&unified).unwrap();
    let action = &json["summary"]["top_actions"][0];
    assert_eq!(action["rule_id"], "images/alt-missing");
    // The only finding: fixing it restores 100.
    assert_eq!(
        action["score_gain"],
        serde_json::json!({
            "accessibility": 100 - normalized.normalized.score,
            "basis": "simulated"
        })
    );
    assert!(action["expected_impact"]
        .as_str()
        .unwrap()
        .ends_with("on the accessibility score (simulated)."));
}

#[test]
fn test_single_violations_match_severity_counts() {
    use crate::taxonomy::Severity;
    use crate::wcag::Violation;

    let mut results = WcagResults::new();
    for node in ["n1", "n2", "n3"] {
        results.add_violation(
            Violation::new(
                "1.1.1",
                "Alt",
                WcagLevel::A,
                Severity::High,
                "Missing alt",
                node,
            )
            .with_rule_id("images/alt-missing"),
        );
    }
    results.add_violation(
        Violation::new(
            "1.4.3",
            "Contrast",
            WcagLevel::AA,
            Severity::High,
            "Low contrast",
            "n4",
        )
        .with_rule_id("contrast/text-insufficient"),
    );

    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        results,
        500,
    );
    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let page = first_page(&unified);

    assert_eq!(
        page.violation_count,
        page.findings
            .iter()
            .filter(|finding| finding.category() == "wcag")
            .map(|f| f.occurrence_count)
            .sum::<usize>()
    );
    for finding in &page.findings {
        assert!(!finding.occurrences.is_empty());
    }
}

#[test]
fn test_batch_envelope_shape() {
    use crate::audit::BatchReport;

    let reports = vec![
        AuditReport::new(
            "https://example.com/a".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        ),
        AuditReport::new(
            "https://example.com/b".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        ),
    ];
    let batch = BatchReport::from_reports(reports, vec![], 200);
    let unified = UnifiedReport::batch(&batch);

    assert_eq!(unified.report_type, "batch");
    assert_eq!(unified.pages.len(), 2);
    assert!(unified.audit_scope.is_some());
    assert!(unified.execution_environment.is_some());
    let site_analysis = unified
        .site_analysis
        .as_ref()
        .expect("batch site analysis present");
    for key in [
        "module_averages",
        "consistency",
        "page_types",
        "content_quality",
        "content_topics",
        "duplicates",
        "performance",
        "structured_data",
        "interactive_summary",
        "accessibility_assessments",
    ] {
        assert!(
            site_analysis.get(key).is_some(),
            "missing site_analysis.{key}"
        );
    }
    let consistency = &site_analysis["consistency"];
    for key in [
        "navigation",
        "headings",
        "canonical",
        "orphan_pages",
        "schema_graph",
        "help",
        "wcag_cross_page",
    ] {
        assert!(consistency.get(key).is_some(), "missing consistency.{key}");
    }
    // Batch pages carry a compact detail with fix_guidance only (#256).
    // No new data is collected — it is derived from the findings already
    // normalized for each page; with no violations fix_guidance is empty.
    assert!(unified.pages.iter().all(|p| p.detail.is_some()));
    for page in &unified.pages {
        let detail = page.detail.as_ref().expect("batch page detail present");
        assert!(detail.fix_guidance.is_empty());
    }

    let output = unified.to_json(true).unwrap();
    assert!(output.contains("\"report_type\": \"batch\""));
    assert!(output.contains("\"schema_version\": \"2.2\""));
    // No sample metadata attached → the block is omitted.
    assert!(!output.contains("\"sample\""));
}

#[test]
fn test_batch_envelope_includes_sample_metadata() {
    use crate::audit::{BatchReport, SampleMetadata};

    let reports = vec![AuditReport::new(
        "https://example.com/a".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        100,
    )];
    let batch = BatchReport::from_reports(reports, vec![], 200).with_sample(SampleMetadata {
        source: "sitemap".to_string(),
        total_discovered: 487,
        audited: 20,
        sample_limit: Some(20),
        selection: "first_n".to_string(),
        is_sample: true,
        strata: vec![],
    });

    let json: serde_json::Value =
        serde_json::from_str(&UnifiedReport::batch(&batch).to_json(false).unwrap()).unwrap();
    let sample = &json["sample"];
    assert_eq!(sample["source"], "sitemap");
    assert_eq!(sample["total_discovered"], 487);
    assert_eq!(sample["audited"], 20);
    assert_eq!(sample["sample_limit"], 20);
    assert_eq!(sample["selection"], "first_n");
    assert_eq!(sample["is_sample"], true);
}

#[test]
fn test_worst_risk_all_low() {
    use crate::audit::compute_worst_risk;
    use crate::audit::normalized::RiskLevel;
    use crate::wcag::WcagResults;
    // No critical/high/medium pages — result must be Low
    let reports: Vec<crate::audit::normalized::NormalizedReport> = (0..3)
        .map(|_| {
            crate::audit::normalized::normalize(&AuditReport::new(
                "https://example.com".to_string(),
                WcagLevel::AA,
                WcagResults::new(),
                100,
            ))
            .normalized
        })
        .collect();
    let result = compute_worst_risk(&reports);
    assert_eq!(
        result,
        RiskLevel::Low,
        "all-low batch must report Low risk, got {:?}",
        result
    );
}

#[test]
fn test_modules_under_page_detail() {
    use crate::output::module::active_modules;
    use crate::performance::{PerformanceGrade, PerformanceScore, WebVitals};

    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        500,
    )
    .with_performance(crate::audit::PerformanceResults {
        vitals: WebVitals::default(),
        score: PerformanceScore {
            overall: 80,
            grade: PerformanceGrade::Gold,
            lcp_score: Some(20),
            fcp_score: Some(20),
            cls_score: Some(20),
            interactivity_score: Some(20),
            si_score: Some(20),
            metrics_available: 5,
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
    })
    .with_seo(crate::seo::SeoAnalysis::default())
    .with_security(crate::security::SecurityAnalysis {
        score: 90,
        grade: "A".to_string(),
        headers: Default::default(),
        ssl: Default::default(),
        issues: vec![],
        recommendations: vec![],
        protection: Default::default(),
        sourcemap_leaks: Default::default(),
        fetch: Default::default(),
    });
    #[cfg(feature = "experimental")]
    let report = report
        .with_ux(crate::ux::analyze_ux(&crate::AXTree::new()))
        .with_journey(crate::page_flow::analyze_journey(&crate::AXTree::new()));

    let active_keys: Vec<&'static str> = active_modules(&report)
        .into_iter()
        .map(|(key, _)| key)
        .collect();

    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let json_str = unified.to_json(true).unwrap();
    let json_value: serde_json::Value = serde_json::from_str(&json_str).unwrap();

    let modules = &json_value["pages"][0]["detail"]["modules"];
    for key in &active_keys {
        assert!(
            modules.get(key).is_some(),
            "Module '{}' is active but missing from pages[0].detail.modules",
            key
        );
    }
}

/// Builds an AuditReport with all modules registered in `active_modules()`.
fn all_active_modules_report() -> AuditReport {
    use crate::audit::PerformanceResults;
    use crate::mobile::{
        ContentSizing, FontSizeAnalysis, MobileFriendliness, TouchTargetAnalysis, ViewportAnalysis,
    };
    use crate::performance::{PerformanceGrade, PerformanceScore, WebVitals};

    let mut report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        0,
    )
    .with_performance(PerformanceResults {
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
    })
    .with_seo(crate::seo::SeoAnalysis::default())
    .with_security(crate::security::SecurityAnalysis {
        score: 80,
        grade: "B".into(),
        headers: Default::default(),
        ssl: Default::default(),
        issues: vec![],
        recommendations: vec![],
        protection: Default::default(),
        sourcemap_leaks: Default::default(),
        fetch: Default::default(),
    })
    .with_html_conform(crate::html_conform::HtmlConformAnalysis {
        score: 90,
        checked: true,
        error_count: 0,
        warning_count: 1,
        info_count: 0,
        distinct_defect_count: 1,
        findings: vec![],
        raw_html: None,
    })
    .with_mobile(MobileFriendliness {
        score: 75,
        viewport: ViewportAnalysis::default(),
        touch_targets: TouchTargetAnalysis::default(),
        font_sizes: FontSizeAnalysis::default(),
        content_sizing: ContentSizing::default(),
        issues: vec![],
    })
    .with_best_practices(crate::best_practices::BestPracticesAnalysis {
        console_errors: crate::best_practices::ConsoleErrorsAnalysis {
            errors: vec![],
            warnings: vec![],
            error_count: 0,
            warning_count: 0,
            collected: true,
        },
        vulnerable_libraries: crate::best_practices::VulnerableLibrariesAnalysis {
            detected: vec![],
            vulnerable: vec![],
            has_vulnerabilities: false,
            duplicate_libraries: vec![],
            checked: true,
        },
        score: 100,
    })
    .with_tech_stack(crate::tech_stack::TechStackAnalysis { detected: vec![] })
    .with_patterns(crate::patterns::PatternAnalysis {
        recognized: vec![],
        violations: vec![],
        journey_candidates: vec![],
        help_mechanisms: vec![],
    });
    report.experience.privacy = Some(crate::privacy::fixtures::tracked());
    #[cfg(feature = "experimental")]
    {
        report = report
            .with_ux(crate::ux::analyze_ux(&crate::AXTree::new()))
            .with_journey(crate::page_flow::analyze_journey(&crate::AXTree::new()));
        let sq = crate::source_quality::analyze_source_quality(&report);
        let av = crate::ai_visibility::analyze_ai_visibility(&report);
        report.discoverability.source_quality = Some(sq);
        report.discoverability.ai_visibility = Some(av);
    }
    // content_visibility is set separately per test — its JSON emission
    // is conditional on signal_count > 0.
    report
}

#[test]
fn test_json_all_active_modules_non_null() {
    use crate::output::module::active_modules;

    let report = all_active_modules_report();
    let active_keys: Vec<&'static str> = active_modules(&report)
        .into_iter()
        .map(|(key, _)| key)
        // content_visibility is intentionally skipped: the JSON emitter suppresses it
        // when signal_count == 0 (an empty fixture produces no signals). This is
        // expected behavior, not a bug — tested via the PDF ViewModel path instead.
        .filter(|k| *k != "content_visibility")
        .collect();

    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let json_str = unified.to_json(true).unwrap();
    let json_value: serde_json::Value = serde_json::from_str(&json_str).unwrap();
    let modules = &json_value["pages"][0]["detail"]["modules"];

    for key in &active_keys {
        let value = modules.get(key);
        assert!(
            value.is_some(),
            "Module '{}' missing from pages[0].detail.modules",
            key
        );
        assert!(
            !value.unwrap().is_null(),
            "Module '{}' is null in pages[0].detail.modules",
            key
        );
    }
}

#[test]
fn test_search_experience_serialized_in_single_detail_modules() {
    let report = all_active_modules_report();
    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let json_str = unified.to_json(true).unwrap();
    let json_value: serde_json::Value = serde_json::from_str(&json_str).unwrap();
    let search_experience = &json_value["pages"][0]["detail"]["modules"]["search_experience"];

    assert!(
        search_experience.is_object(),
        "search_experience must be serialized in single report detail modules"
    );
    assert_eq!(search_experience["measurement_type"], "composite");
    assert!(search_experience["score"].as_u64().is_some());
    assert!(
        search_experience["components"]
            .as_array()
            .is_some_and(|components| !components.is_empty()),
        "search_experience must include its component inputs"
    );
}

/// #581: the Security category breakdown the PDF shows must also be in the
/// canonical single-report JSON (canonical English names, 0-100 scores), while
/// batch page details stay compact and omit it. The accessibility score has no
/// per-subcategory score set (#902).
#[test]
fn test_subcategory_scores_serialized_in_single_detail_only() {
    let report = all_active_modules_report();
    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let json_value: serde_json::Value =
        serde_json::from_str(&unified.to_json(true).unwrap()).unwrap();
    let detail = &json_value["pages"][0]["detail"];

    assert!(detail.get("accessibility_subcategory_scores").is_none());
    let security = detail["security_category_scores"]
        .as_array()
        .expect("security_category_scores must be serialized when Security ran");
    assert!(!security.is_empty());
    for entry in security {
        let name = entry["name"].as_str().expect("entry name");
        assert!(
            name.is_ascii(),
            "canonical English name expected, got {name:?}"
        );
        assert!(entry["score"].as_u64().is_some_and(|s| s <= 100));
        assert!(entry.get("subcategory_kind").is_none());
        assert!(entry.get("category_kind").is_none());
    }

    let batch = crate::audit::BatchReport::from_reports(vec![report], vec![], 0);
    let batch_json: serde_json::Value =
        serde_json::from_str(&UnifiedReport::batch(&batch).to_json(true).unwrap()).unwrap();
    let batch_detail = &batch_json["pages"][0]["detail"];
    assert!(batch_detail.get("security_category_scores").is_none());
}

#[test]
fn test_dual_viewport_summary_serialized_in_single_detail_modules() {
    let mut report = all_active_modules_report();
    report.dual_viewport = Some(crate::audit::DualViewportResults {
        desktop: crate::audit::ViewportAuditData {
            wcag_results: WcagResults::new(),
            accessibility_score: 92.0,
            performance: None,
            seo: None,
            mobile: None,
            #[cfg(feature = "experimental")]
            ux: None,
            #[cfg(feature = "experimental")]
            journey: None,
            screenshot: None,
            module_runs: vec![],
        },
        mobile: crate::audit::ViewportAuditData {
            wcag_results: WcagResults::new(),
            accessibility_score: 71.0,
            performance: None,
            seo: None,
            mobile: None,
            #[cfg(feature = "experimental")]
            ux: None,
            #[cfg(feature = "experimental")]
            journey: None,
            screenshot: None,
            module_runs: vec![],
        },
    });

    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let json_str = unified.to_json(true).unwrap();
    let json_value: serde_json::Value = serde_json::from_str(&json_str).unwrap();
    let dual = &json_value["pages"][0]["detail"]["modules"]["dual_viewport"];

    assert!(dual.is_object(), "dual_viewport summary must be serialized");
    assert_eq!(dual["desktop"]["accessibility_score"], 92);
    assert_eq!(dual["mobile"]["accessibility_score"], 71);
    assert_eq!(dual["desktop"]["wcag"]["violations"], 0);
}

#[test]
fn test_viewport_data_keeps_the_published_module_weight_derivation() {
    use crate::audit::{ViewportScoreSet, ViewportScores};
    let mut results = WcagResults::new();
    results.add_violation(
        crate::wcag::Violation::new(
            "1.3.1",
            "Structure",
            WcagLevel::A,
            crate::wcag::Severity::Medium,
            "Missing structure",
            "content",
        )
        .with_rule_id("headings/skip-level"),
    );
    let mut report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1);
    report.viewport_scores = Some(ViewportScores {
        desktop: ViewportScoreSet {
            accessibility: 80,
            performance: None,
            site_quality: 80,
        },
        mobile: ViewportScoreSet {
            accessibility: 100,
            performance: None,
            site_quality: 100,
        },
        weighted_site_quality: 94,
    });
    let normalized = normalize(&report);
    assert_eq!(
        normalized.normalized.score_calculation_method,
        "module_weighted"
    );
    let json: serde_json::Value = serde_json::from_str(
        &UnifiedReport::single(&normalized, &report)
            .to_json(false)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(json["pages"][0]["accessibility_score"], 94);
    assert_eq!(json["pages"][0]["site_quality_score"], 94);
    assert!(json["pages"][0]["score_breakdown"].is_null());
}

#[test]
fn test_batch_page_detail_omitted_when_none() {
    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        100,
    );
    let normalized = normalize(&report);
    let page = super::build_page(&normalized.normalized, None, None);
    let json_str = serde_json::to_string(&page).unwrap();
    let json_value: serde_json::Value = serde_json::from_str(&json_str).unwrap();
    assert!(
        !json_value.as_object().unwrap().contains_key("detail"),
        "batch page must not emit \"detail\" key when detail is None, got: {}",
        json_str
    );
}

#[test]
fn test_en301549_annex_present_on_single_detail() {
    use crate::taxonomy::Severity;
    use crate::wcag::Violation;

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
        500,
    );
    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let page = first_page(&unified);
    let detail = page.detail.as_ref().expect("single report has detail");
    let annex = &detail.en301549_annex;

    assert_eq!(annex.clauses.len(), 55);
    assert_eq!(
        annex.standard_version,
        crate::wcag::en301549::EN301549_VERSION
    );
    assert_eq!(
        annex.mapping_version,
        crate::wcag::en301549::EN301549_MAPPING_VERSION
    );
    assert!(!annex.disclaimer.is_empty());

    let clause_111 = annex
        .clauses
        .iter()
        .find(|c| c.wcag == "1.1.1")
        .expect("1.1.1 present");
    assert!(matches!(
        clause_111.status,
        crate::output::json::En301549ClauseStatusKind::ViolationsFound
    ));
    assert_eq!(clause_111.findings.len(), 1);

    // Summary-level batch roll-up must stay empty on single reports — the
    // full per-page annex lives under detail instead (see doc comment on
    // `UnifiedSummary::en301549_rollup`).
    assert!(unified.summary.en301549_rollup.is_empty());
}

#[test]
fn test_en301549_batch_rollup_present_and_page_detail_carries_full_annex() {
    let reports: Vec<AuditReport> = (0..3)
        .map(|i| {
            AuditReport::new(
                format!("https://example.com/{i}"),
                WcagLevel::AA,
                WcagResults::new(),
                100,
            )
        })
        .collect();
    let batch = crate::audit::BatchReport::from_reports(reports, vec![], 0);
    let unified = UnifiedReport::batch(&batch);

    assert_eq!(unified.summary.en301549_rollup.len(), 55);
    for rollup in &unified.summary.en301549_rollup {
        assert_eq!(rollup.affected_pages, 0, "no violations were seeded");
    }

    for page in &unified.pages {
        let detail = page.detail.as_ref().expect("batch page detail present");
        assert_eq!(detail.en301549_annex.clauses.len(), 55);
    }
}

/// English-locale guard (#406): the EN 301 549 annex (disclaimer + titles)
/// must contain no German umlauts/ß anywhere in the single-report JSON.
#[test]
fn test_en301549_annex_en_guard_no_umlauts() {
    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        500,
    );
    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let page = first_page(&unified);
    let annex_json = serde_json::to_string(&page.detail.as_ref().unwrap().en301549_annex).unwrap();
    let has_umlaut = |s: &str| s.chars().any(|c| "äöüÄÖÜß".contains(c));
    assert!(
        !has_umlaut(&annex_json),
        "en301549_annex must be canonical English, found umlaut/ß in: {annex_json}"
    );
}

#[test]
fn test_bik_guide_present_on_single_detail() {
    use crate::taxonomy::Severity;
    use crate::wcag::Violation;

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
        500,
    );
    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let page = first_page(&unified);
    let detail = page.detail.as_ref().expect("single report has detail");
    let guide = &detail.bik_guide;

    assert_eq!(
        guide.guide,
        crate::audit::annex::bik_guide::BIK_GUIDE_SOURCE
    );
    assert_eq!(guide.chapters.len(), 6);

    let images = guide
        .chapters
        .iter()
        .find(|c| c.id == "images")
        .expect("images chapter present");
    assert_eq!(
        images.status,
        crate::output::json::BikChapterStatusKind::FindingsPresent
    );
    assert_eq!(images.findings.len(), 1);

    // A chapter with no active detector at all (Pdf) must still render its
    // documented "not checked" state, never omitted from the six chapters.
    let pdf = guide
        .chapters
        .iter()
        .find(|c| c.id == "pdf")
        .expect("pdf chapter present");
    assert_eq!(
        pdf.status,
        crate::output::json::BikChapterStatusKind::NotChecked
    );
    assert!(pdf.findings.is_empty());
}

/// English-locale guard (#406): the BIK guide mapping's per-chapter data
/// (titles, ids, findings) must contain no German umlauts/ß in the
/// single-report JSON. Scoped to `chapters`, not the whole annex — `guide`
/// intentionally carries the source guide's own German proper name ("BIK für
/// Alle"), an untranslated citation, not generated prose.
#[test]
fn test_bik_guide_en_guard_no_umlauts() {
    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        500,
    );
    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let page = first_page(&unified);
    let chapters_json =
        serde_json::to_string(&page.detail.as_ref().unwrap().bik_guide.chapters).unwrap();
    let has_umlaut = |s: &str| s.chars().any(|c| "äöüÄÖÜß".contains(c));
    assert!(
        !has_umlaut(&chapters_json),
        "bik_guide.chapters must be canonical English, found umlaut/ß in: {chapters_json}"
    );
}

#[test]
fn test_collection_errors_absent_when_empty() {
    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        100,
    );
    let normalized = normalize(&report);
    let unified = UnifiedReport::single(&normalized, &report);
    let json_str = unified.to_json(false).unwrap();
    let json_value: serde_json::Value = serde_json::from_str(&json_str).unwrap();

    assert!(
        !json_value
            .as_object()
            .unwrap()
            .contains_key("collection_errors"),
        "collection_errors must be absent from JSON when there are no errors"
    );
    let detail = &json_value["pages"][0]["detail"];
    assert!(
        !detail
            .as_object()
            .unwrap()
            .contains_key("collection_errors"),
        "detail.collection_errors must be absent from JSON when there are no errors"
    );
}

#[test]
fn test_collection_errors_serialized_when_present() {
    let mut unified = UnifiedReport {
        schema_version: "2.2",
        report_type: "batch",
        tool_version: env!("CARGO_PKG_VERSION"),
        build_id: env!("AUDITMYSITE_BUILD_SHA"),
        metadata: ReportMetadata {
            tool: "test".to_string(),
            timestamp: chrono::DateTime::<chrono::Utc>::UNIX_EPOCH,
            wcag_level: "AA".to_string(),
            execution_time_ms: 0,
        },
        audit_scope: None,
        execution_environment: None,
        audit_quality: Default::default(),
        metric_context: metric_context("batch"),
        artifacts: Vec::new(),
        summary: UnifiedSummary {
            url_count: 0,
            accessibility_score: Some(0),
            accessibility_score_mean: None,
            site_quality_score: Some(0),
            grade: Some("F".to_string()),
            risk_level: crate::audit::normalized::RiskLevel::Low,
            violation_count: 0,
            finding_count: 0,
            finding_occurrence_count: 0,
            severity_counts: crate::audit::normalized::SeverityCounts {
                critical: 0,
                high: 0,
                medium: 0,
                low: 0,
                total: 0,
            },
            severity_counts_scope: "wcag_only".to_string(),
            occurrence_counts: crate::audit::normalized::SeverityCounts::default(),
            occurrence_counts_scope: "wcag_only".to_string(),
            passed_url_count: 0,
            failed_url_count: 0,
            fail_url_count: 0,
            warn_url_count: 0,
            attempted_url_count: None,
            coverage: None,
            exclusions: None,
            measurement_browsers: Vec::new(),
            violated_rule_count: 0,
            root_causes: vec![],
            en301549_rollup: vec![],
            performance_score: None,
            seo_score: None,
            security_score: None,
            mobile_score: None,
            performance_throttled_avg_score: None,
            lh_mobile_score: None,
            wcag_coverage: build_wcag_coverage_for_level("AA"),
            site_quality_score_weight_basis: 100,
            site_quality_score_weight_basis_uniform: None,
            accessibility_score_breakdown: vec![],
            management_risks: vec![],
            top_actions: vec![],
            duplicate_content: vec![],
            missing_tag_prevalence: vec![],
            canonical_issues: vec![],
            hreflang_issues: vec![],
            sitemap_http_issues: vec![],
            orphan_sitemap_urls: vec![],
            linked_not_in_sitemap: vec![],
            robots_conflicts: vec![],
            minification_inconsistencies: vec![],
            redirect_chain_issues: vec![],
            crawl_depth_diagnostics: None,
            experimental: None,
        },
        sample: None,
        pages: vec![],
        url_matrix: vec![],
        internal_comparison: None,
        crawl_diagnostics: None,
        sitemap_diagnostics: None,
        site_analysis: None,
        errors: vec![],
        collection_errors: vec![ReportError {
            module: "crawl_diagnostics",
            error_type: "serialization_failed",
            reason: "NaN value in field".to_string(),
        }],
        decision: crate::audit::verdict::VerdictResult::undecided(),
        annotations: None,
        baseline: None,
    };
    let json_str = unified.to_json(false).unwrap();
    let json_value: serde_json::Value = serde_json::from_str(&json_str).unwrap();

    let errs = &json_value["collection_errors"];
    assert!(errs.is_array(), "collection_errors must be an array");
    assert_eq!(errs.as_array().unwrap().len(), 1);
    assert_eq!(errs[0]["module"], "crawl_diagnostics");
    assert_eq!(errs[0]["error_type"], "serialization_failed");
    assert!(errs[0]["reason"].as_str().unwrap().contains("NaN"));

    // Verify detail-level collection_errors work the same way
    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        100,
    );
    let normalized = normalize(&report);
    let mut page_unified = UnifiedReport::single(&normalized, &report);
    if let Some(detail) = page_unified.pages[0].detail.as_mut() {
        detail.collection_errors.push(ReportError {
            module: "tech_stack",
            error_type: "serialization_failed",
            reason: "custom serializer error".to_string(),
        });
    }
    let json_str2 = page_unified.to_json(false).unwrap();
    let json_value2: serde_json::Value = serde_json::from_str(&json_str2).unwrap();
    let detail_errs = &json_value2["pages"][0]["detail"]["collection_errors"];
    assert!(detail_errs.is_array());
    assert_eq!(detail_errs[0]["module"], "tech_stack");
    // suppress unused warning from the first mut binding
    let _ = &mut unified;
}

/// The batch grade describes accessibility, like the single
/// report. It used to follow the weighted site-quality score, so a corporate site
/// (accessibility 49, site quality 62) read "D" and report-lint failed.
#[test]
fn test_batch_grade_follows_accessibility_not_site_quality() {
    let mut report = all_active_modules_report();
    report.accessibility.wcag_results = WcagResults::new();
    report.accessibility.wcag_results.add_violation(
        crate::wcag::Violation::new(
            "4.1.2",
            "Name Role Value",
            WcagLevel::A,
            crate::wcag::Severity::Critical,
            "Unnamed control",
            "control",
        )
        .with_rule_id("names/required-missing"),
    );
    report.accessibility.score = crate::audit::AccessibilityScorer::calculate_score(
        &report.accessibility.wcag_results.violations,
    );
    #[cfg(feature = "experimental")]
    {
        report.discoverability.source_quality =
            Some(crate::source_quality::analyze_source_quality(&report));
    }
    // The critical finding keeps the score below 49, on a gradient (#1226).
    let accessibility = report.accessibility.score.round() as u64;
    assert!(accessibility <= 49, "{accessibility}");
    let batch = BatchReport::from_reports(vec![report], vec![], 100);

    let json: serde_json::Value =
        serde_json::from_str(&UnifiedReport::batch(&batch).to_json(false).unwrap()).unwrap();
    let summary = &json["summary"];
    assert_eq!(summary["accessibility_score"], accessibility);
    // The unrounded mean the integer is rounded from (#1255).
    assert_eq!(
        summary["accessibility_score_mean"].as_f64(),
        batch.summary.average_score
    );
    assert!(
        summary["site_quality_score"].as_u64().unwrap() > accessibility,
        "fixture must separate the two scores: {summary}"
    );
    assert_eq!(summary["grade"], "F");
    assert!(summary.get("certificate").is_none(), "{summary}");
    assert!(json["decision"].get("certificate").is_none(), "{json}");
    assert_eq!(json["decision"]["contract"], "auditmysite.decision/3");

    let lint = crate::lint::lint(&json, None);
    assert!(
        lint.findings.iter().all(|f| !f.check_id.contains("grade")),
        "{:?}",
        lint.findings
    );
}

/// Blocking issues across the batch fail it, and the grade stays
/// the grade of the average accessibility score.
#[test]
fn test_batch_blocking_issues_fail_without_changing_the_grade() {
    let mut batch = BatchReport::from_reports(
        vec![AuditReport::new(
            "https://example.com/a".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        )],
        vec![],
        100,
    );
    batch.summary.average_score = Some(80.0);
    batch.summary.blocking_issues = 3;
    // The decision is derived at construction; recompute it from the edited summary.
    batch.summary.decision = crate::audit::compute_batch_verdict(
        &batch.summary,
        &batch.summary.decision.profile.clone(),
    );
    assert_eq!(
        batch.summary.grade().unwrap(),
        crate::audit::AccessibilityScorer::calculate_grade(80.0)
    );
    assert_eq!(batch.summary.decision.verdict, crate::audit::Verdict::Fail);
}

#[test]
fn empty_module_detail_says_why_it_is_empty() {
    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        500,
    );
    let normalized = normalize(&report);
    let state = |json: String| -> String {
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value["pages"][0]["detail"]["module_detail"]
            .as_str()
            .unwrap()
            .to_string()
    };
    // A fresh run collected its modules; a cache replay has no raw data and
    // must not look like modules that found nothing (#790).
    assert_eq!(
        state(
            UnifiedReport::single(&normalized, &report)
                .to_json(false)
                .unwrap()
        ),
        "full"
    );
    assert_eq!(
        state(format_json_cached(&normalized.normalized, false).unwrap()),
        "not_restored"
    );
    let batch = BatchReport::from_reports(vec![report], vec![], 1);
    let value: serde_json::Value =
        serde_json::from_str(&format_json_batch(&batch, false).unwrap()).unwrap();
    assert_eq!(value["pages"][0]["detail"]["module_detail"], "omitted");
}

/// #768: a batch in which no URL produced a report has no score. The JSON says
/// so (`null`, denominator 0, attempted/failed counts) instead of a 0.
#[test]
fn fully_failed_batch_json_has_no_score_and_an_explicit_denominator() {
    let errors = vec![
        crate::audit::BatchError {
            url: "https://a.example".to_string(),
            error: "navigation failed".to_string(),
            blocked_reason: None,
        },
        crate::audit::BatchError {
            url: "https://b.example".to_string(),
            error: "navigation failed".to_string(),
            blocked_reason: None,
        },
    ];
    let batch = BatchReport::from_reports(vec![], errors, 10);
    let json: serde_json::Value =
        serde_json::from_str(&format_json_batch(&batch, true).expect("batch JSON renders"))
            .unwrap();
    let summary = &json["summary"];
    assert!(summary["accessibility_score"].is_null(), "{summary}");
    assert!(summary["site_quality_score"].is_null(), "{summary}");
    // No grade computed from a stand-in 0 either.
    assert!(summary["grade"].is_null(), "{summary}");
    assert_eq!(summary["coverage"]["succeeded"], 0);
    assert_eq!(summary["coverage"]["attempted"], 2);
    assert_eq!(summary["coverage"]["failed"], 2);
    assert_eq!(summary["url_count"], 0);
}

/// #769: a page that only yielded CLS must not read as a perfect performance
/// result. The original repro: CLS-only vitals scored 100 and the headline
/// `performance.score.overall` said so next to a "partial" module score.
#[test]
fn cls_only_performance_is_partial_from_score_to_json() {
    use crate::performance::{calculate_performance_score, VitalMetric, WebVitals};
    let vitals = WebVitals {
        cls: Some(VitalMetric::new(0.0, 0.1, 0.25)),
        ..Default::default()
    };
    let score = calculate_performance_score(&vitals, None);
    let report = AuditReport::new(
        "https://example.com".to_string(),
        WcagLevel::AA,
        WcagResults::new(),
        0,
    )
    .with_performance(crate::audit::PerformanceResults {
        vitals,
        score,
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
    let normalized = normalize(&report);
    let entry = normalized
        .normalized
        .module_scores
        .iter()
        .find(|m| m.name == "Performance")
        .expect("performance entry");
    assert_eq!(entry.measurement_type, "partial");
    assert!(!entry.contributes_to_site_quality_score);

    let json: serde_json::Value = serde_json::from_str(
        &UnifiedReport::single(&normalized, &report)
            .to_json(false)
            .unwrap(),
    )
    .unwrap();
    let page = &json["pages"][0];
    assert!(
        page["performance_score"].is_null(),
        "{}",
        page["performance_score"]
    );
    assert!(json["summary"]["performance_score"].is_null());
    let details = &page["detail"]["modules"]["performance"]["score_details"];
    assert_eq!(details["partial"], true);
    assert_eq!(details["metrics_available"], 1);
    // Not counted into the weighted report score either.
    assert_eq!(json["summary"]["site_quality_score_weight_basis"], 40);
}

/// #952-2: a Medium BFSG-relevant finding (here 1.4.3, AA) is a legal flag by
/// the one definition, so the management card never says "0 findings with
/// possible legal relevance" next to it: card, finding rows and
/// `risk.legal_flags` count the same.
#[test]
fn management_legal_card_counts_the_findings_marked_bfsg_relevant() {
    use crate::taxonomy::Severity;
    use crate::wcag::Violation;

    let mut results = WcagResults::new();
    results.add_violation(
        Violation::new(
            "1.4.3",
            "Contrast (Minimum)",
            WcagLevel::AA,
            Severity::Medium,
            "low contrast",
            "p.x",
        )
        .with_rule_id("contrast/text-insufficient"),
    );
    let report = AuditReport::new("https://example.com".to_string(), WcagLevel::AA, results, 1);
    let normalized = normalize(&report).normalized;
    let relevant = normalized
        .findings
        .iter()
        .filter(|f| f.is_bfsg_relevant())
        .count();
    assert_eq!(relevant, 1, "findings: {}", normalized.findings.len());
    assert_eq!(normalized.risk.legal_flags, relevant);
    assert_eq!(normalized.risk.severe_legal_flags, 0);

    let risks = helpers::build_management_risks(std::slice::from_ref(&normalized));
    let legal = risks
        .iter()
        .find(|r| r.dimension == "Legal / BFSG-EAA")
        .unwrap();
    assert!(
        legal
            .rationale
            .starts_with("1 finding with possible legal relevance"),
        "{}",
        legal.rationale
    );
    assert_ne!(legal.level, "low");
}

/// The batch average an outlier is measured against is rounded like every
/// other batch average: pages at 95 and 96 average 96, not a truncated 95
/// (#1039).
#[test]
fn outlier_batch_average_is_rounded() {
    let page = |score: u32| {
        let report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            100,
        );
        let mut n = normalize(&report).normalized;
        n.score = score;
        n
    };
    assert_eq!(
        helpers::average_accessibility_score(&[page(95), page(96)]),
        96
    );
}
