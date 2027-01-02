//! Single-report ViewModel builder.

mod actions_block;
#[cfg(test)]
mod builder_text_export;
#[cfg(test)]
mod builder_text_guard;
mod diagnosis;
mod executive;
mod methodology;
pub(crate) mod module_details;
mod modules_block;
mod positive;
mod serp;
use self::actions_block::build_actions_block;
use self::diagnosis::{
    build_criticality_groups, build_diagnosis_block, build_finding_summary, build_severity_tiers,
    build_thematic_clusters,
};
use self::executive::{build_executive_narrative, build_positive_signals};
use self::methodology::{build_appendix_block_from_normalized, build_methodology};
use self::module_details::build_module_details_from_normalized;
use self::modules_block::build_modules_block_from_normalized;
use self::positive::derive_positive_aspects_from_normalized;
use super::finding_group::{finding_group_from_normalized, merged_sources};
use super::helpers::localized_module_name;

use crate::audit::normalized::AuditContext;
use crate::audit::summary::analyze_with_locale;
use crate::i18n::I18n;
use crate::model::ReportLevel;
use crate::output::report_model::*;

use super::actions::{action_text, derive_action_plan};
use super::helpers::{
    build_benchmark_context, build_business_consequence, build_consequence_text,
    build_overall_impact, build_score_note, build_verdict_text, extract_domain,
    localized_report_subtitle, localized_report_title,
};

/// Names the measurements that hit the stability budget, with what they were
/// still seeing when it ran out.
///
/// `audit_quality.reasons` carries only a count
/// (`page_stability_budget_exhausted:2`), which tells a reader that something
/// was dropped but not what.
fn exhausted_stability_measurements(
    stability: &[crate::interaction::stability::StabilityProvenance],
    i18n: &I18n,
) -> String {
    use crate::interaction::stability::StabilityStatus;
    let parts: Vec<String> = stability
        .iter()
        .filter(|entry| entry.status == StabilityStatus::BudgetExhausted)
        .map(|entry| {
            let mut view = entry.viewport.clone();
            if let Some(first) = view.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            let mut text = i18n.t_args(
                "report-builder-stability-view",
                &[("view", view), ("ms", entry.waited_ms.to_string())],
            );
            // Only when it was actually counted: `mutation_count` falls back
            // to 0 when the in-page script does not report one, and "still 0
            // DOM changes" is a default printed as a measurement.
            if entry.mutation_count > 0 {
                text.push_str(&i18n.t_args(
                    "report-builder-stability-mutations",
                    &[("count", entry.mutation_count.to_string())],
                ));
            }
            if let Some(reason) = entry.reason.as_deref().filter(|r| !r.is_empty()) {
                text.push_str(&format!(" ({reason})"));
            }
            text
        })
        .collect();
    if parts.is_empty() {
        return i18n.t("report-builder-stability-individual");
    }
    parts.join(", ")
}

/// Build a complete ViewModel from a live audit context (single source of truth for score/grade).
/// Cached audits take the same path: the stored report is rehydrated first
/// (`audit::hydrate_cached_report`) and then rendered through this function.
pub fn build_view_model(normalized: &AuditContext<'_>, config: &ReportConfig) -> ReportViewModel {
    let localized;
    let normalized = if config.locale != "en" {
        localized = crate::audit::finding_text::localized_context(normalized);
        &localized
    } else {
        localized = crate::audit::finding_text::english_context(normalized);
        &localized
    };
    let i18n = I18n::new(&config.locale)
        .or_else(|_| I18n::new("de"))
        .expect("default locale must always load");
    // Findings arrive in `action_order` from the normalization — the order
    // the JSON lists them in. The PDF keeps it rather than re-sorting.
    let sorted_groups: Vec<FindingGroup> = normalized
        .normalized
        .findings
        .iter()
        .filter(|f| match config.level {
            ReportLevel::Quick | ReportLevel::Executive => f.report_visibility.executive,
            ReportLevel::Standard => f.report_visibility.standard,
            ReportLevel::Technical => f.report_visibility.technical,
        })
        // A defect several checks report has one group, that of the leading
        // finding, with the other checks as its sources (#1437).
        .filter(|f| !f.is_merged())
        .map(|f| {
            let mut group = finding_group_from_normalized(&i18n, f.clone(), Vec::new(), 1);
            group.sources =
                merged_sources(&i18n, std::slice::from_ref(&normalized.normalized), &f.id);
            group
        })
        .collect();

    let score = normalized.normalized.score;
    let grade = normalized.normalized.grade.clone();
    let audit_summary = analyze_with_locale(&normalized.normalized, &config.locale);
    let maturity_label = audit_summary.site_state.label_localized(&i18n);
    let problem_type = audit_summary.problem_type_label.clone();
    let mut technical_overview: Vec<String> = normalized
        .normalized
        .interpretation
        .as_ref()
        .map(|interp| {
            interp
                .technical_overview
                .iter()
                .map(|t| t.for_locale(&config.locale).to_string())
                .collect()
        })
        .unwrap_or_default();
    for cross in &audit_summary.cross_impacts {
        technical_overview.push(format!(
            "Cross-Impact {}: {}",
            cross.dimensions, cross.description
        ));
    }
    let overall_impact = build_overall_impact(&config.locale, &normalized.normalized);
    let date_fmt = i18n.t("date-format-str");
    let date = normalized
        .normalized
        .timestamp
        .format(&date_fmt)
        .to_string();
    let report_title = localized_report_title(&config.locale);
    let report_subtitle = localized_report_subtitle(&config.locale);
    let report_author = extract_domain(&normalized.normalized.url);
    // Same order as `summary.top_actions` in the JSON.
    let top_findings: Vec<FindingGroup> = sorted_groups.iter().take(5).cloned().collect();
    let positive_aspects = derive_positive_aspects_from_normalized(&i18n, normalized);
    let action_plan = derive_action_plan(&i18n, &sorted_groups);

    let mut module_names: Vec<String> = vec![localized_module_name("Accessibility", &i18n)];
    for module_name in &["Performance", "SEO", "Security", "Mobile", "UX", "Journey"] {
        if normalized
            .normalized
            .module_scores
            .iter()
            .any(|m| m.name == *module_name)
        {
            module_names.push(localized_module_name(module_name, &i18n));
        }
    }

    let (component_issues, component_occurrences) = sorted_groups
        .iter()
        .filter(|f| f.is_component_issue)
        .fold((0u32, 0u32), |(ci, co), f| {
            (ci + 1, co + f.finding.occurrence_count as u32)
        });
    let severity = SeverityBlock {
        critical: normalized.normalized.occurrence_counts.critical as u32,
        high: normalized.normalized.occurrence_counts.high as u32,
        medium: normalized.normalized.occurrence_counts.medium as u32,
        low: normalized.normalized.occurrence_counts.low as u32,
        total: normalized.normalized.occurrence_counts.total as u32,
        has_issues: normalized.normalized.occurrence_counts.total > 0,
        component_issues,
        component_occurrences,
    };

    let modules = build_modules_block_from_normalized(&i18n, normalized);

    let quick_win_count = action_plan.quick_wins.len();
    let critical_count = (normalized.normalized.occurrence_counts.critical
        + normalized.normalized.occurrence_counts.high) as u32;
    // WCAG-only by design (severity/occurrence_counts are the legally-relevant
    // accessibility counters; SEO findings are reported separately). The cover
    // label makes the accessibility scope explicit so this does not read as a
    // contradiction with cross-module measures (#446 area).
    let total_violations = normalized.normalized.occurrence_counts.total as u32;
    let nodes_analyzed = normalized.normalized.nodes_analyzed;
    let warning_count = normalized.raw_wcag.warnings.len() as u32;
    let not_testable_count = normalized.raw_wcag.not_testables.len() as u32;
    // Confirmed / warning / manual-check tally. Scores are derived from
    // `confirmed_violations` alone (unchanged); the other two classes exist so
    // no sentence in the report can claim "no findings" while other modules
    // render findings a few pages later.
    let evidence = crate::output::report_model::EvidenceClasses {
        confirmed_violations: total_violations,
        warnings: warning_count
            + normalized.normalized.interactive_findings.len() as u32
            + normalized
                .normalized
                .screen_reader
                .as_ref()
                .map(|sr| sr.issues.len() as u32)
                .unwrap_or(0),
        manual_checks: not_testable_count,
        criteria_checked: crate::audit::AccessibilityScorer::executed_aa_criteria(
            normalized.raw_wcag,
        ) as u32,
    };

    // The key-measures list names the top findings and, through the module
    // measures, every HTML-conformance family: none of them may be cut from
    // the plan (#902-8).
    let listed_rule_ids: Vec<String> = top_findings
        .iter()
        .chain(
            sorted_groups
                .iter()
                .filter(|f| f.finding.rule_id.starts_with("html_conform.")),
        )
        .map(|f| f.finding.rule_id.clone())
        .collect();
    let actions = build_actions_block(
        &i18n,
        &action_plan,
        score as f32,
        &audit_summary.site_state,
        &listed_rule_ids,
    );

    let module_details = build_module_details_from_normalized(&i18n, normalized);
    let executive = build_executive_narrative(
        &i18n,
        &normalized.normalized,
        &audit_summary,
        &severity,
        &top_findings,
    );

    // The same verdict the CLI prints and the JSON publishes — the PDF must
    // not tell a different story than `report-lint` and CI.
    let verdict_result = normalized.normalized.decision.clone();

    let management_risks = crate::audit::management_risk::build_management_risk_kinds(
        std::slice::from_ref(&normalized.normalized),
    );

    ReportViewModel {
        meta: MetaBlock {
            title: report_title.clone(),
            subtitle: normalized.normalized.url.clone(),
            date: date.clone(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            author: report_author.clone(),
            report_level: config.level,
            score_label: format!("{}/100", score),
        },
        cover: CoverBlock {
            brand: report_author,
            title: report_title,
            domain: normalized.normalized.url.clone(),
            subtitle: report_subtitle.to_string(),
            date: date.clone(),
            score,
            grade: grade.clone(),
            maturity_label: maturity_label.clone(),
            total_issues: total_violations,
            critical_issues: critical_count,
            modules: module_names,
            desktop_score: normalized
                .normalized
                .viewport_scores
                .as_ref()
                .map(|vs| vs.desktop.accessibility),
            mobile_score: normalized
                .normalized
                .viewport_scores
                .as_ref()
                .map(|vs| vs.mobile.accessibility),
        },
        summary: SummaryBlock {
            score,
            site_quality_score: normalized.normalized.site_quality_score,
            grade: grade.clone(),
            maturity_label: maturity_label.clone(),
            problem_type: problem_type.clone(),
            domain: normalized.normalized.url.clone(),
            date: date.clone(),
            executive_lead: audit_summary.verdict_intro.clone(),
            dominant_issue_note: audit_summary.dominant_issue_note.clone(),
            audit_quality_note: {
                use crate::audit::AuditQualityStatus;
                match normalized.normalized.execution.quality.status {
                    AuditQualityStatus::Complete => None,
                    // Framed as a normal automated-audit coverage limitation, not
                    // a tool defect: the audit itself completed successfully,
                    // only individual measurements hit a stability/retry budget
                    // and are therefore excluded from the reported scope
                    // (feedback: "Dieser Prüflauf ist unvollständig" next to a
                    // clean run read as if the tool had failed).
                    // The affected measurements are named here rather than
                    // deferred: the note used to end in "Details im
                    // Methodik-Anhang", and the appendix only restated the
                    // same sentence, so which measurements were dropped was
                    // never said anywhere. The data sits in
                    // `execution.navigation.stability`.
                    AuditQualityStatus::Partial => {
                        let exhausted = exhausted_stability_measurements(
                            &normalized.normalized.execution.navigation.stability,
                            &i18n,
                        );
                        Some(
                            i18n.t_args(
                                "report-builder-quality-partial",
                                &[("affected", exhausted)],
                            ),
                        )
                    }
                    AuditQualityStatus::Insufficient => {
                        // The short levels have no appendix to point to.
                        Some(i18n.t(if config.level.is_summary() {
                            "report-builder-quality-insufficient-summary"
                        } else {
                            "report-builder-quality-insufficient"
                        }))
                    }
                }
            },
            audit_quality_severe: normalized.normalized.execution.quality.status
                == crate::audit::AuditQualityStatus::Insufficient,
            verdict: build_verdict_text(
                &i18n,
                &normalized.normalized.url,
                score as f32,
                &normalized.normalized,
            ),
            ci_verdict: verdict_result.verdict,
            ci_verdict_reasons: verdict_result.reason_kinds,
            baseline: normalized.normalized.baseline.clone(),
            run_is_partial: normalized.normalized.execution.quality.status
                != crate::audit::AuditQualityStatus::Complete,
            score_calculation_method: normalized.normalized.score_calculation_method.clone(),
            score_breakdown: normalized.normalized.score_breakdown.clone(),
            score_note: build_score_note(&i18n, &normalized.normalized),
            metrics: {
                let label_violations_total = i18n.t("metric-violations-total");
                let label_critical = i18n.t("metric-critical-high");
                let label_checked_nodes = i18n.t("metric-checked-nodes");
                let label_quick_wins = i18n.t("report-builder-metric-quick-wins");
                let label_wcag_level = i18n.t("metric-wcag-level");
                let label_warnings = i18n.t("metric-warnings");
                let label_not_testable = i18n.t("metric-not-testable");
                // The headline metric is the accessibility score — what the
                // report assesses and what the grade classifies.
                // The weighted combined value has its own
                // named card in the score-driver section.
                let label_accessibility_score = i18n.t("metric-accessibility-score");
                vec![
                    MetricItem {
                        title: label_accessibility_score,
                        value: normalized.normalized.score.to_string(),
                        accent_color: Some("#0f766e".into()),
                    },
                    MetricItem {
                        title: label_violations_total,
                        value: total_violations.to_string(),
                        accent_color: Some("#f59e0b".into()),
                    },
                    MetricItem {
                        title: label_critical,
                        value: critical_count.to_string(),
                        accent_color: Some("#ef4444".into()),
                    },
                    MetricItem {
                        title: label_checked_nodes,
                        value: nodes_analyzed.to_string(),
                        accent_color: Some("#2563eb".into()),
                    },
                    MetricItem {
                        title: label_quick_wins.clone(),
                        value: quick_win_count.to_string(),
                        accent_color: Some("#7c3aed".into()),
                    },
                    MetricItem {
                        title: label_wcag_level,
                        value: normalized.normalized.wcag_level.to_string(),
                        accent_color: Some("#22c55e".into()),
                    },
                ]
                .into_iter()
                .chain(if evidence.warnings > 0 {
                    Some(MetricItem {
                        title: label_warnings,
                        value: evidence.warnings.to_string(),
                        accent_color: Some("#f97316".into()),
                    })
                } else {
                    None
                })
                .chain(if evidence.manual_checks > 0 {
                    Some(MetricItem {
                        title: label_not_testable,
                        value: evidence.manual_checks.to_string(),
                        accent_color: Some("#6b7280".into()),
                    })
                } else {
                    None
                })
                .collect()
            },
            top_actions: top_findings
                .iter()
                .take(3)
                .map(|f| action_text(&i18n, &f.finding.rule_id, &f.recommendation))
                .collect(),
            positive_aspects: positive_aspects
                .iter()
                .map(|a| format!("{}: {}", a.area, a.description))
                .collect(),
            overall_impact,
            technical_overview,
            benchmark_context: build_benchmark_context(&config.locale, &normalized.normalized),
            business_consequence: build_business_consequence(&i18n, &normalized.normalized),
            consequence: build_consequence_text(&i18n, &normalized.normalized),
            risk_level: normalized.normalized.risk.level.label_localized(&i18n),
            risk_summary: normalized.normalized.risk.summary_for(&config.locale),
        },
        executive,
        methodology: build_methodology(
            &i18n,
            &normalized.normalized,
            crate::audit::AccessibilityScorer::executed_aa_criteria(normalized.raw_wcag),
        ),
        modules,
        severity,
        findings: {
            let clusters = build_thematic_clusters(&config.locale, &sorted_groups);
            let finding_summary = build_finding_summary(
                &config.locale,
                &normalized.normalized.occurrence_counts,
                &audit_summary,
            );
            let by_severity = build_severity_tiers(&config.locale, &sorted_groups);
            let by_tier = build_criticality_groups(&config.locale, &sorted_groups);
            let wcag_concentration = {
                let mut wcag_findings: Vec<&crate::audit::normalized::NormalizedFinding> =
                    normalized
                        .normalized
                        .findings
                        .iter()
                        .filter(|f| {
                            !f.is_merged() && f.occurrence_count > 0 && !f.wcag_criterion.is_empty()
                        })
                        .collect();
                if wcag_findings.is_empty() {
                    None
                } else {
                    wcag_findings.sort_by_key(|f| std::cmp::Reverse(f.occurrence_count));
                    let total_occurrences: usize =
                        wcag_findings.iter().map(|f| f.occurrence_count).sum();
                    let top_n = wcag_findings.len().min(4);
                    let top_occurrences: usize = wcag_findings[..top_n]
                        .iter()
                        .map(|f| f.occurrence_count)
                        .sum();
                    let concentration_pct =
                        (top_occurrences as f64 * 100.0 / total_occurrences as f64).round() as i64;
                    let top1_title = crate::audit::finding_titles::localized_finding_text(
                        &config.locale,
                        wcag_findings[0],
                    )
                    .0;
                    Some(crate::output::report_model::ProblemConcentrationData {
                        total_occurrences,
                        top_n,
                        concentration_pct,
                        top1_title,
                    })
                }
            };
            FindingsBlock {
                summary: finding_summary,
                evidence,
                clusters,
                top_findings,
                by_severity,
                by_tier,
                all_findings: sorted_groups,
                merged_texts: normalized
                    .normalized
                    .findings
                    .iter()
                    .filter(|f| f.is_merged())
                    .flat_map(|f| f.occurrences.iter().map(|o| o.message.clone()))
                    .collect(),
                wcag_concentration,
            }
        },
        diagnosis: build_diagnosis_block(&config.locale, &normalized.normalized, &audit_summary),
        module_details,
        actions,
        appendix: build_appendix_block_from_normalized(&config.locale, &normalized.normalized),
        positive_signals: build_positive_signals(&i18n, normalized),
        management_risks,
        policies: normalized
            .normalized
            .findings
            .iter()
            .filter(|f| {
                f.contract.outcome == crate::audit::finding_contract::FindingOutcome::Policy
            })
            .map(|f| crate::output::report_model::PolicyNote {
                title: crate::audit::finding_titles::localized_finding_text(&config.locale, f).0,
                detail: f.description.clone(),
            })
            .collect(),
        annotations: None,
    }
}

#[cfg(test)]
mod tests {
    use super::build_view_model;
    use crate::audit::normalized::normalize;
    use crate::audit::AuditReport;
    use crate::model::WcagLevel;
    use crate::output::report_model::ReportConfig;
    use crate::wcag::{Severity, Violation, WcagResults};

    #[test]
    fn view_model_exposes_confidence_and_capabilities() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "1.1.1",
                "Non-text Content",
                WcagLevel::A,
                Severity::High,
                "Image missing alt attribute",
                "node-123",
            )
            .with_rule_id("images/alt-missing"),
        );

        let report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            results,
            1500,
        );
        let normalized = normalize(&report);
        let vm = build_view_model(&normalized, &ReportConfig::default());

        assert!(vm
            .methodology
            .confidence_summary
            .iter()
            .any(|(label, _)| label == "Audit-Vertrauen"));
        assert!(vm
            .methodology
            .capabilities
            .iter()
            .any(|cap| cap.signal == "WCAG-Regeln & Vorkommen"));
    }

    #[test]
    fn view_model_summary_counts_wcag_occurrences_not_seo_findings() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "4.1.2",
                "Name, Role, Value",
                WcagLevel::A,
                Severity::High,
                "Missing accessible name",
                "node-123",
            )
            .with_rule_id("buttons/name-missing"),
        );

        let mut report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            results,
            1500,
        );
        report.discoverability.seo = Some(crate::seo::SeoAnalysis {
            headings: crate::seo::HeadingStructure {
                h1_count: 2,
                issues: vec![crate::seo::SeoIssue::new(
                    "multiple_h1".to_string(),
                    "Multiple H1 headings".to_string(),
                    Severity::Medium,
                )],
                ..Default::default()
            },
            ..Default::default()
        });

        let normalized = normalize(&report);
        assert_eq!(normalized.normalized.findings.len(), 2);
        assert_eq!(normalized.normalized.occurrence_counts.total, 1);

        let vm = build_view_model(&normalized, &ReportConfig::default());

        let total_metric = vm
            .summary
            .metrics
            .iter()
            .find(|m| m.title.contains("Verstöße"))
            .expect("total violations metric");
        assert_eq!(total_metric.value, "1");

        let urgent_metric = vm
            .summary
            .metrics
            .iter()
            .find(|m| m.title == "Kritisch / Hoch")
            .expect("critical/high metric");
        assert_eq!(urgent_metric.value, "1");
    }

    /// #902 item 10: the PDF callout and the JSON
    /// `summary.accessibility_score_breakdown` must carry the same numbers.
    #[test]
    fn view_model_accessibility_areas_match_the_json_breakdown() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "1.4.3",
                "Contrast (Minimum)",
                WcagLevel::AA,
                Severity::High,
                "Insufficient color contrast",
                "node-1",
            )
            .with_rule_id("contrast/text-insufficient"),
        );
        let report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            results,
            1500,
        );
        let normalized = normalize(&report);
        let vm = build_view_model(&normalized, &ReportConfig::default());
        let json = serde_json::to_value(
            crate::output::json::UnifiedReport::single_from_normalized(&normalized.normalized),
        )
        .unwrap();
        let from_json: Vec<(String, u64)> = json["summary"]["accessibility_score_breakdown"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["area"].as_str().unwrap().to_string(),
                    c["estimated_lost_points"].as_u64().unwrap(),
                )
            })
            .collect();
        let from_vm: Vec<(String, u64)> = vm
            .modules
            .accessibility_score_areas
            .iter()
            .map(|c| (c.area.clone(), c.estimated_lost_points as u64))
            .collect();
        assert_eq!(from_vm, from_json);
        assert!(from_vm.iter().any(|(_, lost)| *lost > 0));
    }

    #[test]
    fn english_view_model_excludes_top_level_german_labels() {
        use crate::audit::normalized::normalize;
        use crate::audit::AuditReport;
        use crate::wcag::{Severity, Violation, WcagResults};

        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "1.1.1",
                "Non-text Content",
                WcagLevel::A,
                Severity::High,
                "Image missing alternative text",
                "node-hero-image",
            )
            .with_rule_id("images/alt-missing")
            .with_selector("img.hero")
            .with_html_snippet("<img class=\"hero\" src=\"hero.jpg\">")
            .with_fix("Add a meaningful alt attribute"),
        );
        let report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            results,
            1_500,
        );
        let normalized = normalize(&report);
        let vm = build_view_model(
            &normalized,
            &ReportConfig {
                locale: "en".to_string(),
                ..ReportConfig::default()
            },
        );

        // Top-level cover and executive narrative must not contain core German labels.
        let exec = &vm.executive;
        let candidates: Vec<&str> = vec![
            exec.cover_eyebrow.as_str(),
            exec.cover_kicker.as_str(),
            exec.next_steps_callout_body.as_str(),
            vm.summary.verdict.as_str(),
            vm.summary.executive_lead.as_str(),
            vm.summary.maturity_label.as_str(),
            vm.summary.problem_type.as_str(),
            vm.summary.business_consequence.as_str(),
            vm.summary.consequence.as_str(),
            vm.summary.risk_level.as_str(),
        ];

        // Marker words that should never appear in a localized English narrative.
        let forbidden = [
            "Automatisierter",
            "Empfohlen",
            "Maßnahmen",
            "Verbesserungshebel",
            "Solide Basis",
            "Kernaussagen",
            "Zertifikat ",
            "Auswirkungen",
            "Hauptproblem",
            "Stark",
            "Instabil",
            "Nutzbarkeit",
            "Barrierefreiheits",
            "Optimierungshebel",
            "Feinschliff",
            "Empfohlene",
            "Wirkung einer Behebung",
            "Erreicht",
            "Gering",
            "Hoch",
            "Mittel",
        ];

        for text in &candidates {
            for word in &forbidden {
                assert!(
                    !text.contains(word),
                    "English ViewModel still contains German marker '{}': {}",
                    word,
                    text
                );
            }
        }

        // Risk level must be a localized English label.
        assert!(
            ["Critical", "High", "Medium", "Low"].contains(&vm.summary.risk_level.as_str()),
            "Risk level should be an English label, got {}",
            vm.summary.risk_level
        );

        // Site state (maturity_label) must be one of the English variants.
        assert!(
            ["Strong", "Stable foundation", "Unstable", "Critical"]
                .contains(&vm.summary.maturity_label.as_str()),
            "Maturity label should be English, got {}",
            vm.summary.maturity_label
        );
    }

    fn report_with_repeated_rule(
        url: &str,
        rule: &str,
        name: &str,
        severity: Severity,
        count: usize,
    ) -> AuditReport {
        let mut results = WcagResults::new();
        for idx in 0..count {
            results.add_violation(
                Violation::new(
                    rule,
                    name,
                    WcagLevel::AA,
                    severity,
                    format!("{name} occurrence {idx}"),
                    format!("node-{idx}"),
                )
                .with_selector(format!("#item-{idx}"))
                .with_fix(format!("Fix required for {name}")),
            );
        }
        AuditReport::new(url.to_string(), WcagLevel::AA, results, 1_500)
    }

    #[test]
    fn report_archetype_many_repeated_findings_is_component_pattern() {
        let report = report_with_repeated_rule(
            "https://shop.example",
            "4.1.2",
            "Name, Role, Value",
            Severity::High,
            12,
        );
        let normalized = normalize(&report);
        let vm = build_view_model(&normalized, &ReportConfig::default());

        assert!(vm.severity.component_issues > 0);
        assert!(vm.severity.component_occurrences >= 10);
        assert!(vm
            .findings
            .top_findings
            .iter()
            .any(|f| f.is_component_issue && f.finding.occurrence_count >= 10));
    }

    #[test]
    fn report_archetype_mixed_findings_keeps_breadth_visible() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "4.1.2",
                "Name, Role, Value",
                WcagLevel::A,
                Severity::High,
                "Missing accessible name",
                "node-name",
            )
            .with_rule_id("buttons/name-missing"),
        );
        results.add_violation(
            Violation::new(
                "2.4.4",
                "Link Purpose",
                WcagLevel::A,
                Severity::Medium,
                "Generic link text",
                "node-link",
            )
            .with_rule_id("links/generic-name"),
        );
        let mut report = AuditReport::new(
            "https://berkeley.example".to_string(),
            WcagLevel::AA,
            results,
            1_500,
        );
        report.discoverability.seo = Some(crate::seo::SeoAnalysis {
            headings: crate::seo::HeadingStructure {
                issues: vec![crate::seo::SeoIssue::new(
                    "empty_heading".to_string(),
                    "Leere Überschrift".to_string(),
                    Severity::High,
                )],
                ..Default::default()
            },
            ..Default::default()
        });
        let normalized = normalize(&report);
        let vm = build_view_model(&normalized, &ReportConfig::default());

        assert!(vm.findings.all_findings.len() >= 3);
        assert_eq!(vm.severity.component_issues, 0);
        assert!(vm
            .findings
            .all_findings
            .iter()
            .any(|f| f.finding.dimension == "SEO"));
    }

    #[test]
    fn report_archetype_single_design_issue_becomes_dominant_pattern() {
        let report = report_with_repeated_rule(
            "https://casoon.example",
            "1.4.3",
            "Contrast (Minimum)",
            Severity::High,
            25,
        );
        let normalized = normalize(&report);
        let vm = build_view_model(&normalized, &ReportConfig::default());

        assert!(vm.severity.component_issues > 0);
        assert!(vm.diagnosis.dominant_issue.is_some());
        assert!(vm
            .findings
            .top_findings
            .iter()
            .any(|f| f.is_component_issue && f.finding.occurrence_count == 25));
    }

    #[test]
    fn report_archetype_clean_accessibility_still_has_module_context() {
        let report = AuditReport::new(
            "https://mv-lack.example".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            1_500,
        );
        let normalized = normalize(&report);
        let vm = build_view_model(&normalized, &ReportConfig::default());

        assert_eq!(vm.summary.score, 100);
        assert_eq!(vm.severity.total, 0);
        assert!(vm
            .summary
            .score_note
            .as_deref()
            .unwrap_or_default()
            .contains("keine bestätigten Accessibility-Verstöße"));
        assert!(vm.summary.verdict.contains("100/100"));
    }

    /// Builds an AuditReport with all modules registered in `active_modules()`.
    fn all_active_modules_report() -> AuditReport {
        use crate::audit::PerformanceResults;
        use crate::mobile::{
            ContentSizing, FontSizeAnalysis, MobileFriendliness, TouchTargetAnalysis,
            ViewportAnalysis,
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
            report.discoverability.content_visibility = Some(
                crate::content_visibility::analyze_content_visibility(&report),
            );
            report.commerce = Some(crate::commerce::CommerceAnalysis {
                page_kind: crate::commerce::CommercePageKind::ProductDetail,
                product: Some(crate::commerce::ProductCommerce {
                    price: Some(crate::commerce::PriceInfo {
                        value: "19.99".to_string(),
                        currency: Some("EUR".to_string()),
                        valid_until: None,
                    }),
                    availability: Some("InStock".to_string()),
                    delivery_time: None,
                    shipping: crate::commerce::ShippingInfo::default(),
                    returns: crate::commerce::ReturnsInfo::default(),
                    reviews: crate::commerce::ReviewInfo::default(),
                    score: 40,
                }),
                trust_pages: crate::commerce::TrustPages {
                    impressum: true,
                    agb: true,
                    widerruf: false,
                    versand: true,
                    zahlungsarten: true,
                    kontakt: true,
                },
                identification_function_detected: false,
                identification_function_bfsg_reference: None,
                findings: vec![
                    crate::commerce::CommerceFinding {
                        kind: crate::commerce::CommerceFindingKind::MissingShippingDetails,
                        severity: Severity::Medium,
                        message: crate::commerce::commerce_finding_text(
                            crate::commerce::CommerceFindingKind::MissingShippingDetails,
                            true,
                        ),
                    },
                    crate::commerce::CommerceFinding {
                        kind: crate::commerce::CommerceFindingKind::MissingWiderrufLink,
                        severity: Severity::High,
                        message: crate::commerce::commerce_finding_text(
                            crate::commerce::CommerceFindingKind::MissingWiderrufLink,
                            true,
                        ),
                    },
                ],
            });
        }
        report
    }

    fn report_with_all_report_areas() -> AuditReport {
        let mut report = all_active_modules_report();
        report.accessibility.wcag_results.add_violation(
            Violation::new(
                "1.1.1",
                "Non-text Content",
                WcagLevel::A,
                Severity::High,
                "Image is missing alternative text",
                "img",
            )
            .with_rule_id("images/alt-missing"),
        );
        report.accessibility.wcag_results.add_violation(
            Violation::new(
                "2.4.10",
                "Section Headings",
                WcagLevel::AAA,
                Severity::Low,
                "Long sections are not split by headings",
                "section",
            )
            .with_rule_id("heading-order"),
        );
        report.viewport_scores = Some(crate::audit::ViewportScores {
            desktop: crate::audit::ViewportScoreSet {
                accessibility: 95,
                performance: Some(90),
                site_quality: 92,
            },
            mobile: crate::audit::ViewportScoreSet {
                accessibility: 65,
                performance: Some(75),
                site_quality: 70,
            },
            weighted_site_quality: 77,
        });
        report.consent_banner_detected = true;
        report.consent_banner_cmp = Some("FixtureCMP".to_string());
        report
            .interactive_findings
            .push(crate::audit::normalized::InteractiveFinding {
                category: "SkipLink".to_string(),
                kind: crate::audit::normalized::InteractiveFindingKind::SkipLinkFocusNotMoved,
                maps_to_finding: None,
                severity: Severity::High,
                journey: "skip_link".to_string(),
                before_snapshot_label: Some("before".to_string()),
                after_snapshot_label: Some("after".to_string()),
                message: "Skip link does not move focus".to_string(),
                fix_suggestion: Some("Move focus to the main content target".to_string()),
                values: crate::audit::normalized::InteractiveFindingValues::default(),
                uncertainty: None,
            });
        report.accessibility_journey = Some(crate::audit::normalized::AccessibilityJourney {
            execution: Default::default(),
            focus_evidence: Vec::new(),
            traces: vec![crate::audit::normalized::JourneyTrace {
                journey: "skip_link".to_string(),
                steps: vec![crate::audit::normalized::JourneyStep {
                    action: "enter".to_string(),
                    target: Some("a[href=\"#main\"]".to_string()),
                    focus: Some("body".to_string()),
                    result: Some("focus_lost_to_body".to_string()),
                    snapshot_label: Some("after".to_string()),
                }],
            }],
        });
        report.screen_reader_audit = Some(crate::screen_reader::build_sr_audit_report(
            &report.url,
            report.timestamp,
            &crate::AXTree::new(),
            "en",
            None,
        ));
        #[cfg(feature = "experimental")]
        {
            report.discoverability.source_quality =
                Some(crate::source_quality::analyze_source_quality(&report));
        }
        report
    }

    /// The artifact cache persists `AuditReport` as `report.json` and reads it
    /// back on a cache hit. Every field serialized with `skip_serializing_if`
    /// must also carry `default`, or an entry whose field was skipped fails to
    /// parse and the CLI silently re-audits. The fixture includes an entity
    /// without properties, the case that broke 13 of 17 golden cache entries.
    #[test]
    fn cached_audit_report_round_trips_through_json() {
        let report = report_with_all_report_areas();
        #[cfg(feature = "experimental")]
        let report = {
            let mut report = report;
            report
                .discoverability
                .ai_visibility
                .as_mut()
                .expect("fixture has ai_visibility")
                .knowledge_graph
                .entities
                .push(crate::ai_visibility::GraphEntity {
                    name: "Example".to_string(),
                    entity_type: "Organization".to_string(),
                    source: crate::ai_visibility::EntitySource::Heading,
                    properties: Vec::new(),
                });
            report
        };

        let json = serde_json::to_value(&report).unwrap();
        let reparsed: AuditReport =
            serde_json::from_value(json.clone()).expect("serialized AuditReport must deserialize");
        assert_eq!(serde_json::to_value(&reparsed).unwrap(), json);
    }

    #[test]
    fn test_pdf_viewmodel_covers_all_active_modules() {
        use crate::output::module::active_modules;

        let report = all_active_modules_report();
        let normalized = normalize(&report);
        let vm = build_view_model(&normalized, &ReportConfig::default());
        let details = &vm.module_details;

        let active_keys: std::collections::BTreeSet<&str> = active_modules(&report)
            .into_iter()
            .map(|(k, _)| k)
            .collect();

        if active_keys.contains("performance") {
            assert!(
                details.performance.is_some(),
                "ModuleDetailsBlock.performance must be Some"
            );
        }
        if active_keys.contains("seo") {
            assert!(details.seo.is_some(), "ModuleDetailsBlock.seo must be Some");
        }
        if active_keys.contains("security") {
            assert!(
                details.security.is_some(),
                "ModuleDetailsBlock.security must be Some"
            );
        }
        if active_keys.contains("html_conform") {
            assert!(
                details.html_conform.is_some(),
                "ModuleDetailsBlock.html_conform must be Some"
            );
        }
        #[cfg(feature = "experimental")]
        if active_keys.contains("commerce") {
            assert!(
                details.commerce.is_some(),
                "ModuleDetailsBlock.commerce must be Some"
            );
        }
        if active_keys.contains("mobile") {
            assert!(
                details.mobile.is_some(),
                "ModuleDetailsBlock.mobile must be Some"
            );
        }
        #[cfg(feature = "experimental")]
        if active_keys.contains("ux") {
            assert!(details.ux.is_some(), "ModuleDetailsBlock.ux must be Some");
        }
        #[cfg(feature = "experimental")]
        if active_keys.contains("journey") {
            assert!(
                details.journey.is_some(),
                "ModuleDetailsBlock.journey must be Some"
            );
        }
        #[cfg(feature = "experimental")]
        if active_keys.contains("source_quality") {
            assert!(
                details.source_quality.is_some(),
                "ModuleDetailsBlock.source_quality must be Some"
            );
        }
        #[cfg(feature = "experimental")]
        if active_keys.contains("ai_visibility") {
            assert!(
                details.ai_visibility.is_some(),
                "ModuleDetailsBlock.ai_visibility must be Some"
            );
        }
        #[cfg(feature = "experimental")]
        if active_keys.contains("content_visibility") {
            assert!(
                details.content_visibility.is_some(),
                "ModuleDetailsBlock.content_visibility must be Some"
            );
        }
        if active_keys.contains("best_practices") {
            assert!(
                details.best_practices.is_some(),
                "ModuleDetailsBlock.best_practices must be Some"
            );
        }
    }

    /// Parity: active_modules() keys must equal pdf_rendered_modules() keys.
    #[test]
    fn test_module_parity_json_vs_pdf_viewmodel() {
        use crate::output::module::active_modules;
        use std::collections::BTreeSet;

        let report = all_active_modules_report();

        let json_keys: BTreeSet<&str> = active_modules(&report)
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        let pdf_keys = super::module_details::pdf_rendered_modules();

        let only_json: Vec<&&str> = json_keys.difference(&pdf_keys).collect();
        let only_pdf: Vec<&&str> = pdf_keys.difference(&json_keys).collect();

        assert!(
            only_json.is_empty() && only_pdf.is_empty(),
            "Module set mismatch:\n  only in JSON (active_modules): {:?}\n  only in PDF ViewModel (ModuleDetailsBlock): {:?}",
            only_json,
            only_pdf,
        );
    }

    /// The commerce PDF chapter is deliberately built only when there is
    /// substantive content (product decision, 2026-09-01): a shop page with
    /// `page_kind: Other` and every mandatory/trust page already linked has
    /// nothing beyond "all six links exist" to add.
    #[test]
    #[cfg(feature = "experimental")]
    fn test_commerce_details_absent_when_nothing_meaningful_to_show() {
        let mut report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            0,
        );
        report.commerce = Some(crate::commerce::CommerceAnalysis {
            page_kind: crate::commerce::CommercePageKind::Other,
            product: None,
            trust_pages: crate::commerce::TrustPages {
                impressum: true,
                agb: true,
                widerruf: true,
                versand: true,
                zahlungsarten: true,
                kontakt: true,
            },
            identification_function_detected: false,
            identification_function_bfsg_reference: None,
            findings: vec![],
        });

        let normalized = normalize(&report);
        let vm = build_view_model(&normalized, &ReportConfig::default());

        assert!(
            vm.module_details.commerce.is_none(),
            "commerce chapter must stay absent when page_kind is Other and every \
             trust page is already linked"
        );
    }

    /// Documents that `patterns` is rendered in both JSON (via ModuleBlob) and PDF
    /// and remains registered in `active_modules()` / `ModuleDetailsBlock`.
    #[test]
    fn test_patterns_parity_with_active_modules() {
        use crate::output::module::active_modules;

        let report = AuditReport::new(
            "https://example.com".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            0,
        )
        .with_patterns(crate::patterns::PatternAnalysis {
            recognized: vec![],
            violations: vec![],
            journey_candidates: vec![],
            help_mechanisms: vec![],
        });

        let active_keys: std::collections::BTreeSet<&str> = active_modules(&report)
            .into_iter()
            .map(|(k, _)| k)
            .collect();

        assert!(
            active_keys.contains("patterns"),
            "patterns is in AuditReport (and emitted in JSON/PDF) but missing from active_modules() — \
             add ReportModule impl for PatternAnalysis and register it in active_modules()"
        );

        let pdf_keys = super::module_details::pdf_rendered_modules();
        assert!(
            pdf_keys.contains("patterns"),
            "patterns is missing from ModuleDetailsBlock — \
             add a patterns field and update pdf_rendered_modules()"
        );
    }

    /// The experimental indicators (#916) run only on request and are never part
    /// of the PDF. `active_report_modules` is the only source of the module keys
    /// the PDF renders, so as long as it never returns them, no PDF code for
    /// them is reachable. The report below carries the results of all six.
    #[test]
    #[cfg(feature = "pdf")]
    #[cfg(feature = "experimental")]
    fn test_experimental_indicators_never_reach_the_pdf_module_sections() {
        use crate::output::module::active_report_modules;

        let report = all_active_modules_report();
        assert!(report.ux.is_some() && report.journey.is_some() && report.commerce.is_some());
        assert!(
            report.discoverability.source_quality.is_some()
                && report.discoverability.ai_visibility.is_some()
                && report.discoverability.content_visibility.is_some()
        );

        let keys: Vec<&str> = active_report_modules(&report)
            .into_iter()
            .map(|module| module.module_key())
            .collect();
        for experimental in [
            "ux",
            "journey",
            "commerce",
            "source_quality",
            "ai_visibility",
            "content_visibility",
        ] {
            assert!(
                !keys.contains(&experimental),
                "{experimental} must not reach the PDF module sections: {keys:?}"
            );
        }
        let pdf_keys = super::module_details::pdf_rendered_modules();
        assert!(
            keys.iter().all(|key| pdf_keys.contains(key)),
            "a PDF module section without an entry in pdf_rendered_modules: {keys:?}"
        );
    }

    #[test]
    #[cfg(feature = "pdf")]
    fn test_active_modules_have_json_detail_and_pdf_registry_coverage() {
        use crate::output::json::UnifiedReport;
        use crate::output::module::{active_modules, active_report_modules};
        use std::collections::BTreeSet;

        let report = all_active_modules_report();
        let active_keys: BTreeSet<&str> = active_modules(&report)
            .into_iter()
            .map(|(key, _)| key)
            .collect();

        let normalized = normalize(&report);
        let unified = UnifiedReport::single(&normalized, &report);
        let json_str = unified.to_json(true).expect("JSON should render");
        let json_value: serde_json::Value =
            serde_json::from_str(&json_str).expect("JSON should parse");
        let modules = json_value["pages"][0]["detail"]["modules"]
            .as_object()
            .expect("single report detail modules must be an object");
        let json_keys: BTreeSet<&str> = modules
            .iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(key, _)| key.as_str())
            .collect();
        let pdf_keys = super::module_details::pdf_rendered_modules();
        let i18n = crate::i18n::I18n::new("de").expect("test locale should load");
        let missing_pdf_hooks: Vec<&str> = active_report_modules(&report)
            .into_iter()
            .filter(|module| module.render_pdf(&i18n).is_empty())
            .map(|module| module.module_key())
            .collect();

        let missing_json: Vec<&&str> = active_keys.difference(&json_keys).collect();
        let missing_pdf: Vec<&&str> = active_keys.difference(&pdf_keys).collect();

        assert!(
            missing_json.is_empty() && missing_pdf.is_empty() && missing_pdf_hooks.is_empty(),
            "Active module coverage gap:\n  missing JSON detail entries: {:?}\n  missing PDF registry entries: {:?}\n  empty PDF hooks: {:?}",
            missing_json,
            missing_pdf,
            missing_pdf_hooks,
        );
    }

    /// The security and mobile tables printed German labels ("Vorhanden",
    /// "Zu klein", "Gültiges Zertifikat") into English PDFs. Module data from
    /// a real casoon.de audit.
    #[test]
    fn security_and_mobile_tables_en_have_no_german_labels() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/modules/security_mobile_casoon.json"
        ))
        .expect("fixture");
        let mut report = AuditReport::new(
            "https://www.casoon.de/".to_string(),
            WcagLevel::AA,
            WcagResults::new(),
            1_500,
        );
        report.security =
            Some(serde_json::from_value(fixture["security"].clone()).expect("security"));
        report.experience.mobile =
            Some(serde_json::from_value(fixture["mobile"].clone()).expect("mobile"));
        let normalized = normalize(&report);
        let config = ReportConfig {
            locale: "en".to_string(),
            ..ReportConfig::default()
        };
        let vm = build_view_model(&normalized, &config);

        let sec = vm
            .module_details
            .security
            .as_ref()
            .expect("security presentation");
        let mobile = vm
            .module_details
            .mobile
            .as_ref()
            .expect("mobile presentation");
        let mut labels: Vec<&str> = Vec::new();
        for (name, status, _, _) in &sec.headers {
            labels.push(name);
            labels.push(status);
        }
        for rows in [
            &sec.ssl_info,
            &mobile.viewport,
            &mobile.touch_targets,
            &mobile.font_analysis,
            &mobile.content_sizing,
        ] {
            for (label, value) in rows {
                labels.push(label);
                labels.push(value);
            }
        }
        for text in labels {
            assert!(
                !text.chars().any(|c| "äöüÄÖÜß".contains(c))
                    && ![
                        "Vorhanden",
                        "Fehlt",
                        "Zu klein",
                        "Gesamt",
                        "Tage",
                        "Ja",
                        "Nein"
                    ]
                    .iter()
                    .any(|de| text.contains(de)),
                "German label in English report: {text}"
            );
        }
    }

    #[test]
    fn test_report_areas_have_json_and_pdf_viewmodel_coverage() {
        use crate::output::json::UnifiedReport;
        use crate::output::module::REPORT_AREAS;

        let report = report_with_all_report_areas();
        let normalized = normalize(&report);
        let vm = build_view_model(&normalized, &ReportConfig::default());
        let unified = UnifiedReport::single(&normalized, &report);
        let json_str = unified.to_json(true).expect("JSON should render");
        let json_value: serde_json::Value =
            serde_json::from_str(&json_str).expect("JSON should parse");
        let page = &json_value["pages"][0];
        let detail_modules = &page["detail"]["modules"];

        for area in REPORT_AREAS {
            let json_present = match *area {
                "wcag_findings" => {
                    page["findings"]
                        .as_array()
                        .is_some_and(|items| !items.is_empty())
                        && detail_modules["accessibility"]["findings"]
                            .as_array()
                            .is_some_and(|items| !items.is_empty())
                }
                "a11y_journey" => page["interactive_findings"]
                    .as_array()
                    .is_some_and(|items| !items.is_empty()),
                "audit_flags" => page["audit_flags"]
                    .as_array()
                    .is_some_and(|items| !items.is_empty()),
                "search_experience" => !detail_modules["search_experience"].is_null(),
                "screen_reader" => !page["screen_reader"].is_null(),
                "advisory_findings" => page["findings"].as_array().is_some_and(|items| {
                    items.iter().any(|item| {
                        item["category"] != "wcag"
                            || !matches!(item["wcag_level"].as_str(), Some("A") | Some("AA"))
                    })
                }),
                "score_breakdown" => {
                    !page["score_breakdown"].is_null()
                        || page["module_scores"]
                            .as_array()
                            .is_some_and(|m| !m.is_empty())
                }
                unknown => panic!("REPORT_AREAS contains unmapped JSON area: {unknown}"),
            };

            let pdf_viewmodel_present = match *area {
                "wcag_findings" => !vm.findings.all_findings.is_empty(),
                "a11y_journey" => !report.interactive_findings.is_empty(),
                "audit_flags" => !normalized.normalized.audit_flags.is_empty(),
                "search_experience" => vm.module_details.search_experience.is_some(),
                "screen_reader" => report.screen_reader_audit.is_some(),
                "advisory_findings" => vm.findings.by_tier.iter().any(|group| {
                    group.tier == crate::output::report_model::CriticalityTier::Optimization
                        && group.total_findings > 0
                }),
                "score_breakdown" => {
                    normalized.normalized.score_breakdown.is_some()
                        || !normalized.normalized.module_scores.is_empty()
                }
                unknown => panic!("REPORT_AREAS contains unmapped PDF area: {unknown}"),
            };

            assert!(
                json_present,
                "REPORT_AREAS JSON coverage missing for {area}"
            );
            assert!(
                pdf_viewmodel_present,
                "REPORT_AREAS PDF/ViewModel coverage missing for {area}"
            );
        }
    }
}

/// #902 item 10: the accessibility score has ONE set of components, the points
/// each area cost, and they reconcile to the headline.
#[cfg(test)]
mod one_score_axis_tests {
    use super::*;
    use crate::audit::normalized::normalize;
    use crate::audit::AuditReport;
    use crate::wcag::{Severity, Violation, WcagLevel, WcagResults};

    #[test]
    fn components_are_the_same_in_json_and_view_model_and_add_up_to_the_headline() {
        let mut results = WcagResults::new();
        let mk = |c: &str, n: &str, s: Severity, id: &str| {
            Violation::new(c, n, WcagLevel::A, s, "msg", "node-1").with_rule_id(id)
        };
        for _ in 0..3 {
            results.add_violation(mk(
                "1.1.1",
                "Non-text",
                Severity::High,
                "images/alt-missing",
            ));
            results.add_violation(mk("1.3.1", "Info", Severity::Medium, "headings/skipped"));
            results.add_violation(mk("3.3.2", "Labels", Severity::High, "forms/label-missing"));
        }
        results.add_violation(mk(
            "1.3.1",
            "Info",
            Severity::Medium,
            "landmarks/main-missing",
        ));
        results.add_violation(mk(
            "1.4.3",
            "Contrast",
            Severity::High,
            "contrast/text-insufficient",
        ));
        let report = AuditReport::new("https://example.com".into(), WcagLevel::AA, results, 1500);
        let normalized = normalize(&report);
        let vm = build_view_model(&normalized, &ReportConfig::default());
        let json = serde_json::to_value(
            crate::output::json::UnifiedReport::single_from_normalized(&normalized.normalized),
        )
        .unwrap();
        let headline = json["summary"]["accessibility_score"].as_u64().unwrap();
        assert!(headline < 100, "the fixture must lose points");
        assert_eq!(headline, json["pages"][0]["accessibility_score"]);
        assert_eq!(headline, vm.summary.score as u64);

        let from_json: Vec<(String, u64, u64)> = json["summary"]["accessibility_score_breakdown"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                assert!(
                    c.get("score").is_none(),
                    "no second per-area 0-100 scale: {c}"
                );
                (
                    c["area"].as_str().unwrap().to_string(),
                    c["estimated_lost_points"].as_u64().unwrap(),
                    c["weight_pct"].as_u64().unwrap(),
                )
            })
            .collect();
        let from_vm: Vec<(String, u64, u64)> = vm
            .modules
            .accessibility_score_areas
            .iter()
            .map(|c| {
                (
                    c.area.clone(),
                    c.estimated_lost_points as u64,
                    c.weight_pct as u64,
                )
            })
            .collect();
        assert_eq!(from_vm, from_json);

        let lost: u64 = from_json.iter().map(|(_, l, _)| l).sum();
        assert_eq!(100 - lost, headline, "100 - sum(lost points) = headline");
        let share: u64 = from_json.iter().map(|(_, _, s)| s).sum();
        assert_eq!(share, 100, "weight_pct is the share of the loss");
        assert!(
            json["pages"][0]["detail"]
                .get("accessibility_subcategory_scores")
                .is_none(),
            "no second component set in the page detail"
        );
    }
}
