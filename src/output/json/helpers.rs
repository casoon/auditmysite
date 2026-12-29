use super::*;

pub(super) fn build_wcag_coverage_summary(normalized: &NormalizedReport) -> WcagCoverageSummary {
    build_wcag_coverage_for_level(&normalized.wcag_level.to_string())
}

fn en301549_status_kind(
    status: crate::audit::annex::en301549::ClauseStatus,
) -> crate::output::json::En301549ClauseStatusKind {
    use crate::audit::annex::en301549::ClauseStatus;
    use crate::output::json::En301549ClauseStatusKind as Kind;
    match status {
        ClauseStatus::ViolationsFound => Kind::ViolationsFound,
        ClauseStatus::NoViolationsAutomated => Kind::NoViolationsAutomated,
        ClauseStatus::ManualReviewRequired => Kind::ManualReviewRequired,
    }
}

/// Build the per-page EN 301 549 annex — always present, single AND batch
/// (same rule as `fix_guidance`, issue #256). Pure projection over the
/// page's own findings; nothing stored in `NormalizedReport`.
pub(super) fn build_en301549_annex(
    normalized: &NormalizedReport,
) -> crate::output::json::En301549Annex {
    use crate::audit::annex::en301549::{derive_annex, out_of_standard_finding_count};
    use crate::output::json::{
        En301549Annex, En301549ClauseEntry, En301549FindingRef, OutOfScopeChapterEntry,
    };
    use crate::wcag::en301549::{
        EN301549_DISCLAIMER_EN, EN301549_MAPPING_VERSION, EN301549_VERSION, OUT_OF_SCOPE_CHAPTERS,
    };

    let clauses = derive_annex(&normalized.findings)
        .into_iter()
        .map(|r| {
            let failed = normalized.rule_outcomes.iter().any(|outcome| {
                outcome.wcag.iter().any(|c| c == r.clause.wcag)
                    && crate::wcag::rule_run_unmeasured(outcome)
            });
            let completed = normalized.rule_outcomes.iter().any(|outcome| {
                outcome.wcag.iter().any(|c| c == r.clause.wcag)
                    && !crate::wcag::rule_run_unmeasured(outcome)
            });
            let base = en301549_status_kind(r.status);
            let status = if base == crate::output::json::En301549ClauseStatusKind::ViolationsFound {
                base
            } else if failed && completed {
                crate::output::json::En301549ClauseStatusKind::PartialAutomatedEvaluation
            } else if failed {
                crate::output::json::En301549ClauseStatusKind::NotEvaluated
            } else {
                base
            };
            En301549ClauseEntry {
                en_clause: r.clause.en_clause,
                wcag: r.clause.wcag,
                level: r.clause.wcag_level,
                title: r.clause.title_en,
                status,
                findings: r
                    .findings
                    .into_iter()
                    .map(|f| En301549FindingRef {
                        rule_id: f.rule_id,
                        occurrences: f.occurrences,
                    })
                    .collect(),
            }
        })
        .collect();

    En301549Annex {
        standard_version: EN301549_VERSION,
        mapping_version: EN301549_MAPPING_VERSION,
        scope: "web_chapter_9_automated_subset",
        clauses,
        out_of_standard_findings: out_of_standard_finding_count(&normalized.findings),
        out_of_scope_chapters: OUT_OF_SCOPE_CHAPTERS
            .iter()
            .map(|c| OutOfScopeChapterEntry {
                chapter: c.chapter,
                title: c.title_en,
            })
            .collect(),
        disclaimer: EN301549_DISCLAIMER_EN.to_string(),
    }
}

/// Batch-only domain-wide roll-up: worst status per clause across all pages,
/// plus the count of pages with a confirmed violation for it. Built next to
/// `build_management_risks`' `legal_flags` aggregation below, since both fold
/// over the same `&[NormalizedReport]` batch slice. Thin wrapper over
/// `wcag::en301549::derive_batch_rollup`, shared with the batch PDF annex.
pub(super) fn build_en301549_batch_rollup(
    reports: &[NormalizedReport],
) -> Vec<crate::output::json::En301549BatchClauseRollup> {
    use crate::output::json::En301549BatchClauseRollup;

    crate::audit::annex::en301549::derive_batch_rollup(
        reports.iter().map(|r| r.findings.as_slice()),
    )
    .into_iter()
    .map(|r| {
        let failed = reports.iter().any(|report| {
            report.rule_outcomes.iter().any(|outcome| {
                outcome.wcag.iter().any(|c| c == r.clause.wcag)
                    && crate::wcag::rule_run_unmeasured(outcome)
            })
        });
        let completed = reports.iter().any(|report| {
            report.rule_outcomes.iter().any(|outcome| {
                outcome.wcag.iter().any(|c| c == r.clause.wcag)
                    && !crate::wcag::rule_run_unmeasured(outcome)
            })
        });
        let base = en301549_status_kind(r.status);
        let status = if base == crate::output::json::En301549ClauseStatusKind::ViolationsFound {
            base
        } else if failed && completed {
            crate::output::json::En301549ClauseStatusKind::PartialAutomatedEvaluation
        } else if failed {
            crate::output::json::En301549ClauseStatusKind::NotEvaluated
        } else {
            base
        };
        En301549BatchClauseRollup {
            en_clause: r.clause.en_clause,
            wcag: r.clause.wcag,
            level: r.clause.wcag_level,
            title: r.clause.title_en,
            status,
            affected_pages: r.affected_pages,
        }
    })
    .collect()
}

fn bik_status_kind(
    status: crate::audit::annex::bik_guide::BikChapterStatus,
) -> crate::output::json::BikChapterStatusKind {
    use crate::audit::annex::bik_guide::BikChapterStatus;
    use crate::output::json::BikChapterStatusKind as Kind;
    match status {
        BikChapterStatus::FindingsPresent => Kind::FindingsPresent,
        BikChapterStatus::NoFindingsDetected => Kind::NoFindingsDetected,
        BikChapterStatus::NotChecked => Kind::NotChecked,
    }
}

fn bik_chapter_id_str(id: crate::audit::annex::bik_guide::BikChapterId) -> &'static str {
    use crate::audit::annex::bik_guide::BikChapterId;
    match id {
        BikChapterId::Images => "images",
        BikChapterId::LinkText => "link_text",
        BikChapterId::Structure => "structure",
        BikChapterId::EasyLanguage => "easy_language",
        BikChapterId::Pdf => "pdf",
        BikChapterId::Videos => "videos",
    }
}

/// Build the per-page "BIK für Alle" guide mapping — always present, single
/// AND batch (same rule as `fix_guidance`/`en301549_annex`). Pure projection;
/// nothing stored in `NormalizedReport`. `seo_technical_issues`/`easy_language_detected` are only available from a
/// live single-report audit's raw module data — callers without it (cached,
/// batch) pass empty slices / `false`, see `audit::annex::bik_guide` module doc.
pub(super) fn build_bik_guide_annex(
    normalized: &NormalizedReport,
    seo_technical_issues: &[crate::seo::SeoIssue],
    easy_language_detected: bool,
) -> crate::output::json::BikGuideAnnex {
    use crate::audit::annex::bik_guide::{derive_bik_chapters, BIK_GUIDE_SOURCE};
    use crate::output::json::{BikChapterEntry, BikFindingRefEntry, BikGuideAnnex};

    let screen_reader_issues: &[crate::screen_reader::SrAuditIssue] = normalized
        .screen_reader
        .as_ref()
        .map(|sr| sr.issues.as_slice())
        .unwrap_or(&[]);
    let chapters = derive_bik_chapters(
        &normalized.findings,
        &normalized.interactive_findings,
        screen_reader_issues,
        seo_technical_issues,
        easy_language_detected,
        &normalized.accessibility_assessments,
    )
    .into_iter()
    .map(|r| BikChapterEntry {
        id: bik_chapter_id_str(r.chapter.id),
        title: r.chapter.title_en,
        status: bik_status_kind(r.status),
        findings: r
            .findings
            .into_iter()
            .map(|f| BikFindingRefEntry {
                label: f.label,
                occurrences: f.occurrences,
            })
            .collect(),
    })
    .collect();

    BikGuideAnnex {
        guide: BIK_GUIDE_SOURCE,
        chapters,
    }
}

pub(super) fn build_wcag_coverage_for_level(level: &str) -> WcagCoverageSummary {
    let (automated, total) = crate::wcag::coverage::coverage_stats();
    WcagCoverageSummary {
        wcag_version: crate::wcag::coverage::WCAG_VERSION,
        level: format!("WCAG {} {level}", crate::wcag::coverage::WCAG_VERSION),
        automated_criteria: automated,
        manual_review_criteria: crate::wcag::coverage::manual_review_criteria().len(),
        total_wcag_aa_criteria: total,
        note: "Automated score covers detectable criteria only; context-dependent WCAG criteria require manual review.".to_string(),
    }
}

/// Break the accessibility score down by area, using the scorer's own
/// per-rule penalties as the single source of truth.
///
/// The headline `accessibility_score` is the authority; the areas reconcile to
/// it and carry no scale of their own. The scorer's global steps —
/// `diversity_factor`, the square-root compression above `COMPRESSION_KNEE`,
/// `apply_soft_floor` and the critical/high score cap — are non-linear and
/// depend on the finding set as a whole, so no per-area 0-100 sub-score can add
/// up to the headline number. A breakdown that carried one next to the lost
/// points disagreed with them (an area "89" beside 7 lost points, #902 item
/// 10), and the model before that was a second scoring model of its own
/// (a real report, 2026-09-19: areas averaging 57 under a score of 20). So this distributes the loss
/// the score *actually* took (`100 - accessibility_score`) across the areas in proportion to each area's
/// share of the raw per-rule penalty.
///
/// That makes one identity exact and checkable, which `lint` enforces:
///
/// ```text
/// sum(estimated_lost_points) == 100 - accessibility_score
/// ```
///
/// `weight_pct` is consequently each area's share of that loss (summing to 100
/// whenever anything was lost), not an invented importance weight.
pub(crate) fn build_accessibility_score_breakdown(
    reports: &[NormalizedReport],
    accessibility_score: u32,
) -> Vec<AccessibilityScoreComponent> {
    const AREAS: [&str; 8] = [
        "Semantics",
        "Forms",
        "Keyboard",
        "Focus management",
        "Images / alternative text",
        "ARIA",
        "Heading structure",
        "Landmarks / page structure",
    ];

    // Raw penalty per area, from the `ScoreImpact` of each finding's rule.
    let mut raw_penalty = [0f64; AREAS.len()];
    // Occurrences per rule over all reports, so the driver of a batch is the
    // rule that costs most across the set, not the single worst page.
    let mut driver_rules: [std::collections::BTreeMap<&str, (&str, usize)>; AREAS.len()] =
        Default::default();

    for finding in reports.iter().flat_map(|report| report.findings.iter()) {
        let Some(area) = score_area_for_finding(finding) else {
            continue;
        };
        let Some(idx) = AREAS.iter().position(|a| *a == area) else {
            continue;
        };

        let Some(rule) = crate::taxonomy::RuleLookup::by_id(&finding.rule_id) else {
            continue;
        };
        raw_penalty[idx] += rule
            .score_impact
            .calculate_penalty(finding.occurrence_count.max(1)) as f64;

        driver_rules[idx]
            .entry(finding.rule_id.as_str())
            .or_insert((finding.title.as_str(), 0))
            .1 += finding.occurrence_count.max(1);
    }
    let drivers: Vec<Option<(&str, usize)>> = driver_rules
        .iter()
        .map(|rules| {
            rules
                .values()
                .copied()
                .reduce(|best, next| if next.1 > best.1 { next } else { best })
        })
        .collect();

    let total_raw: f64 = raw_penalty.iter().sum();
    let total_loss = 100u32.saturating_sub(accessibility_score);

    // Largest-remainder apportionment, so the parts sum to `total_loss`
    // exactly instead of drifting by a point or two through rounding.
    let lost_points = apportion(&raw_penalty, total_raw, total_loss);
    let share_pct = apportion(
        &raw_penalty,
        total_raw,
        if total_raw > 0.0 { 100 } else { 0 },
    );

    AREAS
        .iter()
        .enumerate()
        .map(|(idx, area)| AccessibilityScoreComponent {
            area: (*area).to_string(),
            weight_pct: share_pct[idx],
            estimated_lost_points: lost_points[idx],
            main_driver: drivers[idx]
                .map(|(title, count)| {
                    format!(
                        "{title} ({count} occurrence{})",
                        if count == 1 { "" } else { "s" }
                    )
                })
                .unwrap_or_else(|| "No detected driver".to_string()),
        })
        .collect()
}

/// Distribute `total` over `parts` in proportion to each part's share of
/// `sum`, using largest-remainder so the result sums to exactly `total`.
fn apportion<const N: usize>(parts: &[f64; N], sum: f64, total: u32) -> [u32; N] {
    let mut out = [0u32; N];
    if total == 0 || sum <= 0.0 {
        return out;
    }

    let mut remainders: Vec<(usize, f64)> = Vec::with_capacity(N);
    let mut assigned = 0u32;
    for (idx, part) in parts.iter().enumerate() {
        let exact = part / sum * total as f64;
        let floor = exact.floor();
        out[idx] = floor as u32;
        assigned += floor as u32;
        remainders.push((idx, exact - floor));
    }

    // Hand the rounding residue to the largest remainders first.
    remainders.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (idx, _) in remainders.into_iter().take((total - assigned) as usize) {
        out[idx] += 1;
    }
    out
}

/// Which score-breakdown area a finding belongs to, or `None` when it does
/// not belong in the accessibility breakdown at all.
///
/// Reads the answer from the taxonomy (`taxonomy::score_area`) instead of
/// searching the finding's prose for keywords. The old text matching kept
/// mis-filing findings in shipped reports — a landmark rule whose description
/// mentioned `'image'` was published under "Images / alternative text", and an
/// SEO multiple-H1 finding drove the "Heading structure" area of the
/// *accessibility* breakdown.
///
/// Non-WCAG findings return `None`: `accessibility_score` is computed from
/// WCAG violations only, so letting an SEO finding into its breakdown made the
/// breakdown describe a different population than the score it explains.
pub(crate) fn score_area_for_finding(
    finding: &crate::audit::normalized::NormalizedFinding,
) -> Option<&'static str> {
    if finding.category() != "wcag" {
        return None;
    }
    Some(
        crate::taxonomy::score_area_for_rule(&finding.rule_id)
            // Only reachable for findings whose rule_id is not in the rule
            // register at all; `every_accessibility_rule_has_a_score_area`
            // keeps registered rules off this path.
            .unwrap_or_else(|| {
                crate::taxonomy::score_area_for_subcategory(finding.subcategory_kind)
            })
            .label(),
    )
}

/// JSON view of the shared risk dimensions.
///
/// The derivation itself lives in `audit::management_risk` so the PDF renders
/// the same dimensions instead of a second heuristic of its own.
/// Canonical English is baked in here (#406); the PDF re-derives the text in
/// the run language from the same `ManagementRiskKind`.
pub(super) fn build_management_risks(reports: &[NormalizedReport]) -> Vec<ManagementRisk> {
    crate::audit::management_risk::build_management_risk_kinds(reports)
        .into_iter()
        .map(|kind| ManagementRisk {
            dimension: kind.dimension(true),
            level: kind.tier().as_str().to_string(),
            rationale: kind.rationale(true),
        })
        .collect()
}

/// Top actions, one per rule across all pages, in the order the PDF lists
/// them.
pub(super) fn build_decision_actions(
    reports: &[NormalizedReport],
    root_causes: &[crate::audit::RootCause],
) -> Vec<DecisionAction> {
    crate::audit::normalized::aggregate_batch_findings(reports)
        .into_iter()
        .take(crate::audit::normalized::BATCH_TOP_ACTION_COUNT)
        .map(|(finding, urls)| {
            // `root_causes` is sorted by reach, so the first match is the
            // rule's most widespread pattern.
            let root_cause_id = root_causes
                .iter()
                .find(|cause| cause.rule_id == finding.rule_id)
                .map(|cause| cause.id.clone());
            DecisionAction {
                rule_id: finding.rule_id,
                title: finding.title,
                risk: format!("{:?}", finding.severity).to_lowercase(),
                priority: finding.remediation_priority,
                complexity: finding.complexity,
                occurrence_count: finding.occurrence_count,
                url_count: urls.len(),
                finding_id: finding.id,
                root_cause_id,
                score_gain: finding.expected_impact_kind.score_gain().copied(),
                expected_impact: finding.expected_impact,
            }
        })
        .collect()
}

pub(super) fn build_internal_comparison(reports: &[NormalizedReport]) -> InternalComparison {
    let module_names = {
        let mut names = std::collections::BTreeSet::new();
        for report in reports {
            for module in &report.module_scores {
                names.insert(module.name.clone());
            }
        }
        names
    };

    let module_extremes = module_names
        .into_iter()
        .filter_map(|module| {
            let mut scored: Vec<(&NormalizedReport, u32)> = reports
                .iter()
                .filter_map(|report| {
                    report
                        .module_scores
                        .iter()
                        .find(|m| m.name == module)
                        .map(|m| (report, m.score))
                })
                .collect();
            if scored.is_empty() {
                return None;
            }
            scored.sort_by_key(|(_, score)| *score);
            let (worst_report, worst_score) = scored.first().copied()?;
            let (best_report, best_score) = scored.last().copied()?;
            Some(ModuleExtreme {
                module,
                best_url: best_report.url.clone(),
                best_score,
                worst_url: worst_report.url.clone(),
                worst_score,
            })
        })
        .collect();

    let avg = average_accessibility_score(reports);
    let outlier_urls = reports
        .iter()
        .filter_map(|report| {
            let delta = report.score as i32 - avg as i32;
            (delta <= -15).then(|| UrlOutlier {
                url: report.url.clone(),
                accessibility_score: report.score,
                batch_average: avg,
                delta_points: delta,
                reason: "Accessibility score is at least 15 points below the batch average."
                    .to_string(),
            })
        })
        .collect();

    // The former `root_causes` list here called anything on two pages or
    // with 10 occurrences a "likely template or component"; recurring
    // patterns are `summary.root_causes` now (2.0 finding model).
    InternalComparison {
        module_extremes,
        outlier_urls,
    }
}

pub(super) fn average_accessibility_score(reports: &[NormalizedReport]) -> u32 {
    if reports.is_empty() {
        0
    } else {
        // Rounded like `summary.average_score` and the module averages (#1039).
        let sum: u32 = reports.iter().map(|r| r.score).sum();
        (sum as f64 / reports.len() as f64).round() as u32
    }
}

/// Sum of the module weights that actually fed `site_quality_score`.
///
/// The score is divided by the weight of the *contributing* modules, so a
/// module that did not run — or that ran but could not measure, as Performance
/// does when no Core Web Vital came back (#QA-023) — silently changes the
/// denominator rather than the result. Publishing the basis lets a consumer
/// see that two runs are not comparable.
pub(super) fn site_quality_score_weight_basis(reports: &[NormalizedReport]) -> u32 {
    // Batch: the lowest basis across the audited pages, so the published value
    // never overstates how much of the model backs the average. When the pages
    // disagree, `weight_basis_is_uniform` is what says the average mixes
    // different bases — this number alone cannot.
    page_weight_bases(reports).into_iter().min().unwrap_or(0)
}

/// Whether every audited page contributed the same weight basis. `false` means
/// `site_quality_score` values were averaged across different module sets and are
/// not directly comparable.
pub(super) fn weight_basis_is_uniform(reports: &[NormalizedReport]) -> bool {
    let bases = page_weight_bases(reports);
    bases.windows(2).all(|pair| pair[0] == pair[1])
}

fn page_weight_bases(reports: &[NormalizedReport]) -> Vec<u32> {
    reports
        .iter()
        .map(|report| {
            report
                .module_scores
                .iter()
                .filter(|m| m.contributes_to_site_quality_score)
                .map(|m| m.weight_pct)
                .sum()
        })
        .collect()
}

/// Number of distinct violated WCAG rules.
pub(super) fn distinct_wcag_rule_count(
    findings: &[crate::audit::normalized::NormalizedFinding],
) -> usize {
    findings
        .iter()
        .filter(|finding| finding.category() == "wcag")
        .map(|f| f.rule_id.as_str())
        .collect::<std::collections::HashSet<_>>()
        .len()
}

pub(super) fn aggregate_severity(pages: &[PageEntry]) -> crate::audit::normalized::SeverityCounts {
    crate::audit::normalized::SeverityCounts {
        critical: pages.iter().map(|p| p.severity_counts.critical).sum(),
        high: pages.iter().map(|p| p.severity_counts.high).sum(),
        medium: pages.iter().map(|p| p.severity_counts.medium).sum(),
        low: pages.iter().map(|p| p.severity_counts.low).sum(),
        total: pages.iter().map(|p| p.severity_counts.total).sum(),
    }
}

pub(super) fn aggregate_occurrences(
    pages: &[PageEntry],
) -> crate::audit::normalized::SeverityCounts {
    crate::audit::normalized::SeverityCounts {
        critical: pages.iter().map(|p| p.occurrence_counts.critical).sum(),
        high: pages.iter().map(|p| p.occurrence_counts.high).sum(),
        medium: pages.iter().map(|p| p.occurrence_counts.medium).sum(),
        low: pages.iter().map(|p| p.occurrence_counts.low).sum(),
        total: pages.iter().map(|p| p.occurrence_counts.total).sum(),
    }
}

pub(super) fn normalized_module_score(
    normalized: &NormalizedReport,
    module_name: &str,
) -> Option<u32> {
    normalized
        .module_scores
        .iter()
        .find(|m| m.name == module_name)
        .filter(|m| has_headline_score(m))
        .map(|m| m.score)
}

/// A module whose measurement is partial or missing has no headline score:
/// the number is a diagnostic subset (e.g. CLS-only performance reads 100),
/// kept in `module_scores` and the module detail, but not repeated as the
/// page's `<module>_score` (#769).
fn has_headline_score(entry: &crate::audit::normalized::ModuleScoreEntry) -> bool {
    !matches!(entry.measurement_type.as_str(), "partial" | "not_measured")
}

pub(super) fn avg_module_score(pages: &[PageEntry], name: &str) -> Option<u32> {
    let scores: Vec<u32> = pages
        .iter()
        .flat_map(|p| p.module_scores.iter())
        .filter(|m| m.name == name && has_headline_score(m))
        .map(|m| m.score)
        .collect();
    if scores.is_empty() {
        None
    } else {
        // Round rather than truncate so this matches the PDF's module-average
        // computation (builder/batch.rs) — truncation could show a different
        // score band (e.g. 74 amber vs 75 green) for the same underlying value
        // (#QA-026).
        let sum: u32 = scores.iter().sum();
        Some((sum as f64 / scores.len() as f64).round() as u32)
    }
}

pub(super) fn with_normalized_score(
    mut value: serde_json::Value,
    normalized: &NormalizedReport,
    module_name: &str,
) -> serde_json::Value {
    let Some(entry) = normalized
        .module_scores
        .iter()
        .find(|m| m.name == module_name)
    else {
        return value;
    };

    if let Some(obj) = value.as_object_mut() {
        if module_name == "Performance" {
            if let Some(existing) = obj.remove("score") {
                obj.insert("score_details".to_string(), existing);
            }
        }
        obj.insert("score".to_string(), serde_json::json!(entry.score));
        // A letter grade only where one exists — a module of weight 0 carries
        // the band word alone. `remove` rather than leaving the
        // module's own grade in place: the raw module payload may carry a
        // pre-adjustment grade (UX/Journey before the a11y penalty), and a
        // stale letter is worse than none.
        match &entry.grade {
            Some(grade) => {
                obj.insert("grade".to_string(), serde_json::json!(grade));
            }
            None => {
                obj.remove("grade");
            }
        }
        obj.insert("band".to_string(), serde_json::json!(entry.band));
    }

    value
}

pub(super) fn inject_unused_js_bytes(
    mut value: serde_json::Value,
    raw: &crate::audit::PerformanceResults,
) -> serde_json::Value {
    let Some(cov) = &raw.coverage else {
        return value;
    };
    if let Some(obj) = value.as_object_mut() {
        if let Some(cov_val) = obj.get_mut("coverage") {
            if let Some(cov_obj) = cov_val.as_object_mut() {
                cov_obj.insert(
                    "unused_js_bytes".to_string(),
                    serde_json::json!(cov.unused_js.unused_bytes),
                );
            }
        }
    }
    value
}

pub(super) fn with_measurement_type(
    mut value: serde_json::Value,
    measurement_type: &str,
) -> serde_json::Value {
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "measurement_type".to_string(),
            serde_json::json!(measurement_type),
        );
    }
    value
}

/// Attaches the module's heuristic signal contract (#784): what its score
/// may and may not be read as, and that it is not externally validated.
#[cfg(feature = "experimental")]
pub(super) fn with_signal_contract(
    mut value: serde_json::Value,
    module_id: &str,
) -> serde_json::Value {
    if let (Some(obj), Some(contract)) = (
        value.as_object_mut(),
        crate::audit::signal_contract::signal_contract(module_id),
    ) {
        obj.insert(
            "signal_contract".to_string(),
            serde_json::json!({
                "format": crate::audit::signal_contract::SIGNAL_CONTRACT_FORMAT,
                "contract": contract,
            }),
        );
    }
    value
}

pub(super) fn batch_report_timestamp(batch_report: &BatchReport) -> DateTime<Utc> {
    batch_report
        .reports
        .iter()
        .map(|report| report.timestamp)
        .max()
        .unwrap_or(DateTime::<Utc>::UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::normalized::{
        ComplexityKind, ExpectedImpactKind, NormalizedFinding, ReportVisibilityData, ScoreEffect,
        ScoreImpactData,
    };
    use crate::taxonomy::Severity;

    fn make_finding(rule_id: &str, description: &str) -> NormalizedFinding {
        NormalizedFinding {
            known: false,
            contract: Default::default(),
            merged_into: Vec::new(),
            origin: Default::default(),
            providers: Default::default(),
            observed_roles: Default::default(),
            urgent_occurrences: None,
            id: String::new(),
            patterns: Vec::new(),
            pattern_count: 0,
            rule_id: rule_id.into(),
            wcag_criterion: "1.3.4".into(),
            axe_id: None,
            wcag_level: "AA".into(),
            dimension: "Accessibility".into(),
            subcategory: "Structure & Semantics".into(),
            issue_class: "Weak".into(),
            dimension_kind: crate::taxonomy::Dimension::Accessibility,
            subcategory_kind: crate::taxonomy::Subcategory::StructureSemantics,
            issue_class_kind: crate::taxonomy::IssueClass::Weak,
            severity: Severity::High,
            user_impact: String::new(),
            technical_impact: String::new(),
            score_impact: ScoreImpactData {
                base_penalty: 3.0,
                max_penalty: 6.0,
                scaling: "Fixed".into(),
            },
            report_visibility: ReportVisibilityData::default(),
            aggregation_key: rule_id.into(),
            title: "Restricted screen orientation".into(),
            description: description.into(),
            help_url: None,
            understanding_url: None,
            occurrence_count: 1,
            priority_score: 1.0,
            confidence: "very_high".into(),
            false_positive_risk: "very_low".into(),
            verification: "automatically_confirmed".into(),
            assurance: Default::default(),
            complexity: "low".into(),
            complexity_reason: "Test fixture".into(),
            complexity_kind: ComplexityKind::LowScope,
            expected_impact: "Test fixture".into(),
            expected_impact_kind: ExpectedImpactKind::Wcag {
                occurrence_count: 1,
                score_effect: ScoreEffect::Low,
                wcag_level: "AA".into(),
                score_gain: None,
            },
            bfsg_relevance: "medium".into(),
            remediation_priority: "normal".into(),
            occurrences: vec![],
        }
    }

    fn make_report(findings: Vec<NormalizedFinding>) -> crate::audit::normalized::NormalizedReport {
        let mut report = crate::audit::normalized::normalize(&crate::audit::AuditReport::new(
            "https://example.com".to_string(),
            crate::WcagLevel::AA,
            crate::wcag::WcagResults::new(),
            100,
        ))
        .normalized;
        report.findings = findings;
        report
    }

    /// The breakdown must account for exactly the points the score
    /// lost. The old model produced a weighted average of 57 next to a
    /// reported score of 20.
    #[test]
    fn breakdown_lost_points_sum_to_the_actual_score_loss() {
        let mut forms = make_finding("forms/label-missing", "Field without a label.");
        forms.occurrence_count = 7;
        let mut landmarks = make_finding("landmarks/main-missing", "No main landmark.");
        landmarks.occurrence_count = 31;
        let mut keyboard = make_finding("dialog/focusable-missing", "Illogical focus order.");
        keyboard.occurrence_count = 1;

        let report = make_report(vec![forms, landmarks, keyboard]);

        for score in [0u32, 20, 45, 73, 99, 100] {
            let breakdown =
                build_accessibility_score_breakdown(std::slice::from_ref(&report), score);
            let lost: u32 = breakdown.iter().map(|a| a.estimated_lost_points).sum();
            assert_eq!(
                lost,
                100 - score,
                "score {score}: lost points must sum to the actual loss",
            );
            // No area may lose more than the page did.
            for area in &breakdown {
                assert!(
                    area.estimated_lost_points <= 100 - score,
                    "{}: lost more than the page",
                    area.area
                );
            }
        }
    }

    /// The share is of the *loss*, so with nothing lost there is nothing to
    /// share out — and no area may be blamed for points that were never lost.
    #[test]
    fn breakdown_is_all_clean_when_there_are_no_findings() {
        let report = make_report(vec![]);
        let breakdown = build_accessibility_score_breakdown(std::slice::from_ref(&report), 100);

        assert_eq!(breakdown.len(), 8);
        for area in &breakdown {
            assert_eq!(area.weight_pct, 0, "{}", area.area);
            assert_eq!(area.estimated_lost_points, 0, "{}", area.area);
            assert_eq!(area.main_driver, "No detected driver", "{}", area.area);
        }
    }

    /// Largest-remainder apportionment: the parts must always sum to the
    /// total, including the awkward cases that plain rounding drifts on.
    #[test]
    fn apportion_always_sums_to_the_total() {
        assert_eq!(
            apportion(&[1.0, 1.0, 1.0], 3.0, 100).iter().sum::<u32>(),
            100
        );
        assert_eq!(
            apportion(&[1.0, 2.0, 7.0], 10.0, 80).iter().sum::<u32>(),
            80
        );
        assert_eq!(apportion(&[0.0, 0.0, 5.0], 5.0, 37).iter().sum::<u32>(), 37);
        // Degenerate inputs must not panic or invent points.
        assert_eq!(apportion(&[0.0, 0.0], 0.0, 40), [0, 0]);
        assert_eq!(apportion(&[3.0, 1.0], 4.0, 0), [0, 0]);
        // A single loaded area takes the whole loss.
        assert_eq!(apportion(&[0.0, 9.0], 9.0, 80), [0, 80]);
    }

    /// The basis must reflect what actually fed the score, so a
    /// consumer can tell that two runs are not comparable. A module that did
    /// not measure changes the denominator, not the result (#QA-023).
    #[test]
    fn weight_basis_drops_when_a_weighted_module_does_not_contribute() {
        let mut report = make_report(vec![]);
        assert_eq!(
            site_quality_score_weight_basis(std::slice::from_ref(&report)),
            report
                .module_scores
                .iter()
                .filter(|m| m.contributes_to_site_quality_score)
                .map(|m| m.weight_pct)
                .sum::<u32>(),
        );

        let full = site_quality_score_weight_basis(std::slice::from_ref(&report));
        if let Some(entry) = report
            .module_scores
            .iter_mut()
            .find(|m| m.contributes_to_site_quality_score && m.weight_pct > 0)
        {
            let dropped = entry.weight_pct;
            entry.contributes_to_site_quality_score = false;
            assert_eq!(
                site_quality_score_weight_basis(std::slice::from_ref(&report)),
                full - dropped,
            );
        }
    }

    /// Batch: averaging `site_quality_score` across pages with different
    /// module sets mixes incomparable numbers. The published basis must not
    /// overstate the backing, and the uniformity flag must say when they
    /// disagreed.
    #[test]
    fn batch_weight_basis_reports_the_lowest_and_flags_disagreement() {
        let full = make_report(vec![]);
        let mut reduced = make_report(vec![]);
        let dropped = reduced
            .module_scores
            .iter_mut()
            .find(|m| m.contributes_to_site_quality_score && m.weight_pct > 0)
            .map(|m| {
                m.contributes_to_site_quality_score = false;
                m.weight_pct
            })
            .expect("a weighted module to drop");

        let full_basis = site_quality_score_weight_basis(std::slice::from_ref(&full));

        assert!(weight_basis_is_uniform(&[full.clone(), full.clone()]));
        assert_eq!(
            site_quality_score_weight_basis(&[full.clone(), full.clone()]),
            full_basis,
        );

        let mixed = [full, reduced];
        assert!(
            !weight_basis_is_uniform(&mixed),
            "differing module sets must not read as uniform",
        );
        assert_eq!(
            site_quality_score_weight_basis(&mixed),
            full_basis - dropped,
            "the published basis must be the lowest, not the first page's",
        );
    }

    /// A single-URL run cannot know whether a template or component
    /// is behind a repeated finding — it has seen one DOM. The claim is only
    /// made where recurrence across pages was actually observed.
    #[test]
    fn project_risk_claims_a_template_cause_only_across_pages() {
        let mut widespread = make_finding("landmarks/not-unique", "");
        widespread.occurrence_count = 31;

        let single =
            build_management_risks(std::slice::from_ref(&make_report(vec![widespread.clone()])));
        let project = single
            .iter()
            .find(|r| r.dimension == "Project risk")
            .expect("project risk dimension");
        assert!(
            !project.rationale.contains("component or template"),
            "single-page run infers a template cause: {}",
            project.rationale,
        );
        assert!(
            project.rationale.contains("audit further pages"),
            "single-page run should say what would confirm it: {}",
            project.rationale,
        );

        let batch = build_management_risks(&[
            make_report(vec![widespread.clone()]),
            make_report(vec![widespread]),
        ]);
        let project = batch
            .iter()
            .find(|r| r.dimension == "Project risk")
            .expect("project risk dimension");
        assert!(
            project.rationale.contains("component or template"),
            "recurrence across pages should support the claim: {}",
            project.rationale,
        );
    }

    fn dimensions(report: &crate::audit::normalized::NormalizedReport) -> Vec<String> {
        build_management_risks(std::slice::from_ref(report))
            .into_iter()
            .map(|r| r.dimension)
            .collect()
    }

    /// #1139: a module score alone is no risk row. A site with SEO 67 and no
    /// SEO finding of Medium severity or higher gets neither an SEO, a
    /// conversion nor a trust row; the score is on the cover already.
    #[test]
    fn a_module_score_alone_makes_no_risk_row() {
        let mut report = make_report(vec![]);
        report.module_scores = vec![crate::audit::normalized::ModuleScoreEntry::new(
            "SEO", 67, "measured", true,
        )];
        report.score = 55;
        let found = dimensions(&report);
        for dropped in [
            "SEO / visibility",
            "Conversion / usability",
            "Trust / brand",
        ] {
            assert!(!found.iter().any(|d| d == dropped), "{dropped}: {found:?}");
        }

        // A Low SEO finding is a hint, not a cause for a risk row.
        let mut low = make_finding("seo/meta-description-missing", "");
        low.contract.domain = crate::audit::finding_contract::FindingDomain::Seo;
        low.severity = Severity::Low;
        let mut with_low = report.clone();
        with_low.findings = vec![low];
        assert!(!dimensions(&with_low)
            .iter()
            .any(|d| d == "SEO / visibility"));
    }

    /// #1139: an SEO finding of at least Medium severity brings the row back,
    /// and it names the finding count next to the score.
    #[test]
    fn an_seo_finding_of_medium_severity_makes_the_seo_row() {
        let mut finding = make_finding("seo/title-missing", "");
        finding.contract.domain = crate::audit::finding_contract::FindingDomain::Seo;
        finding.severity = Severity::Medium;
        let mut report = make_report(vec![finding]);
        report.module_scores = vec![crate::audit::normalized::ModuleScoreEntry::new(
            "SEO", 90, "measured", true,
        )];
        let risks = build_management_risks(std::slice::from_ref(&report));
        let seo = risks
            .iter()
            .find(|r| r.dimension == "SEO / visibility")
            .expect("SEO row");
        assert_eq!(
            seo.rationale,
            "1 SEO finding of medium or higher severity (SEO score 90/100)."
        );
        // Never a strength, even with a good score.
        assert_ne!(seo.level, "low");
    }

    /// #1139: the conversion row needs a cause — controls that block use — and
    /// names it instead of restating the scores.
    #[test]
    fn blocking_controls_make_the_conversion_row_with_the_cause() {
        let mut report = make_report(vec![]);
        report.risk.blocking_issues = 3;
        let risks = build_management_risks(std::slice::from_ref(&report));
        let conversion = risks
            .iter()
            .find(|r| r.dimension == "Conversion / usability")
            .expect("conversion row");
        assert!(
            conversion
                .rationale
                .starts_with("3 controls without an accessible name or role"),
            "{}",
            conversion.rationale
        );
        assert!(
            !conversion.rationale.contains("/100"),
            "{}",
            conversion.rationale
        );
    }

    /// "Trust / brand" was a fixed sentence citing no measurement,
    /// while its level came from the accessibility score.
    #[test]
    fn trust_risk_names_the_data_that_set_it() {
        let mut finding = make_finding("names/required-missing", "");
        finding.occurrence_count = 15;
        let mut report = make_report(vec![finding]);
        report.severity_counts.high = 1;
        let risks = build_management_risks(std::slice::from_ref(&report));
        let trust = risks
            .iter()
            .find(|r| r.dimension == "Trust / brand")
            .expect("trust dimension");

        assert!(
            trust.rationale.contains("/100"),
            "rationale cites no score: {}",
            trust.rationale,
        );
        assert!(
            trust
                .rationale
                .contains("No trust or brand signal is measured"),
            "rationale does not disclose that nothing brand-related is measured: {}",
            trust.rationale,
        );
        assert_ne!(
            trust.rationale,
            "Accessibility barriers can reduce perceived reliability and inclusiveness.",
            "the constant sentence is back",
        );
    }

    /// The areas come from the taxonomy mapping now, so the whole
    /// class of prose-matching misfires is structurally gone. These cases are
    /// kept as the record of what used to break — each one is a real report
    /// that shipped with the wrong area.
    #[test]
    fn score_area_is_taken_from_the_taxonomy_not_from_prose() {
        // "Querformat" used to match `form`.
        assert_eq!(
            score_area_for_finding(&make_finding("orientation/content-hidden", "")),
            Some("Semantics"),
        );
        // "conformance" (in the contrast rule's evidence text) used to match `form`.
        assert_eq!(
            score_area_for_finding(&make_finding("contrast/text-insufficient", "")),
            Some("Semantics"),
        );
        // "div.alt-service-hero-card" used to match `alt`.
        assert_eq!(
            score_area_for_finding(&make_finding("text-spacing/clipped", "")),
            Some("Semantics"),
        );
        // The shared "Navigation & Operation" subcategory label used to route
        // click-target-size findings into Landmarks.
        assert_eq!(
            score_area_for_finding(&make_finding("targets/size", "")),
            Some("Keyboard"),
        );
        // A landmark rule whose description mentions role 'image' shipped under
        // "Images / alternative text" (a corporate site, 2026-09-19).
        assert_eq!(
            score_area_for_finding(&make_finding(
                "landmarks/content-outside",
                "Element with role 'image' is not contained within a landmark region",
            )),
            Some("Landmarks / page structure"),
        );
    }

    /// The genuinely-correct classifications must survive the rewrite.
    #[test]
    fn score_area_still_classifies_real_findings() {
        for (rule_id, expected) in [
            ("forms/label-missing", "Forms"),
            ("images/alt-missing", "Images / alternative text"),
            ("headings/none", "Landmarks / page structure"),
            ("landmarks/main-missing", "Landmarks / page structure"),
            ("headings/empty", "Heading structure"),
            ("keyboard/interactive-not-focusable", "Keyboard"),
            ("focus-visible", "Focus management"),
            ("aria/role-invalid", "ARIA"),
        ] {
            assert_eq!(
                score_area_for_finding(&make_finding(rule_id, "")),
                Some(expected),
                "{rule_id}",
            );
        }
    }

    /// `accessibility_score` counts WCAG violations only, so an SEO
    /// finding must not appear in its breakdown. `seo.headings.multiple_h1`
    /// was the `main_driver` of the "Heading structure" area in a shipped
    /// report (a corporate site, 2026-09-19).
    #[test]
    fn score_area_excludes_non_wcag_findings() {
        let mut seo = make_finding("seo.headings.multiple_h1", "Two H1 headings found.");
        seo.contract.domain = crate::audit::finding_contract::FindingDomain::Seo;
        assert_eq!(score_area_for_finding(&seo), None);
    }

    /// The driver of an area is counted over all reports and reads in the
    /// singular for one occurrence ("1 occurrences" next to five pages with
    /// the same finding, #1039).
    #[test]
    fn main_driver_counts_occurrences_across_reports() {
        let driver = |reports: &[crate::audit::normalized::NormalizedReport]| {
            build_accessibility_score_breakdown(reports, 90)
                .into_iter()
                .find(|a| a.area == "Forms")
                .unwrap()
                .main_driver
        };
        let mut finding = make_finding("forms/label-missing", "Field without a label.");
        finding.title = "Missing label".into();
        finding.occurrence_count = 1;
        let report = make_report(vec![finding]);
        assert_eq!(
            driver(std::slice::from_ref(&report)),
            "Missing label (1 occurrence)"
        );
        let reports = vec![report; 5];
        assert_eq!(driver(&reports), "Missing label (5 occurrences)");
    }

    #[test]
    fn seo_findings_do_not_reach_the_accessibility_breakdown() {
        let mut seo = make_finding("seo.headings.multiple_h1", "Two H1 headings found.");
        seo.contract.domain = crate::audit::finding_contract::FindingDomain::Seo;
        seo.occurrence_count = 40;
        let report = make_report(vec![seo]);

        let breakdown = build_accessibility_score_breakdown(std::slice::from_ref(&report), 100);
        for area in &breakdown {
            assert_eq!(area.estimated_lost_points, 0, "{}", area.area);
            assert_eq!(area.main_driver, "No detected driver", "{}", area.area);
        }
    }

    // Batch averages, outliers, extremes and the weight basis; each assertion kills a mutation in
    // tests/fixtures/mutation_contracts/batch_and_lint.toml.

    fn report_at(
        url: &str,
        score: u32,
        modules: &[(&str, u32, bool)],
    ) -> crate::audit::normalized::NormalizedReport {
        let mut report = make_report(vec![]);
        report.url = url.to_string();
        report.score = score;
        report.module_scores = modules
            .iter()
            .map(|(name, module_score, contributes)| {
                crate::audit::normalized::ModuleScoreEntry::new(
                    name,
                    *module_score,
                    "measured",
                    *contributes,
                )
            })
            .collect();
        report
    }

    #[test]
    fn batch_average_is_the_rounded_mean_of_the_page_scores() {
        assert_eq!(average_accessibility_score(&[]), 0);
        assert_eq!(
            average_accessibility_score(&[report_at("a", 100, &[])]),
            100
        );
        // 171 / 2 = 85.5 rounds to 86
        let pair = [report_at("a", 90, &[]), report_at("b", 81, &[])];
        assert_eq!(average_accessibility_score(&pair), 86);
        // 170 / 2 = 85 exactly; one page too many in the divisor would give 57
        let exact = [report_at("a", 90, &[]), report_at("b", 80, &[])];
        assert_eq!(average_accessibility_score(&exact), 85);
    }

    #[test]
    fn a_page_exactly_15_points_below_the_batch_average_is_an_outlier() {
        // average (90 + 60) / 2 = 75, delta of b is -15
        let at_edge =
            build_internal_comparison(&[report_at("a", 90, &[]), report_at("b", 60, &[])]);
        assert_eq!(at_edge.outlier_urls.len(), 1);
        assert_eq!(at_edge.outlier_urls[0].url, "b");
        assert_eq!(at_edge.outlier_urls[0].delta_points, -15);
        assert_eq!(at_edge.outlier_urls[0].batch_average, 75);
        // average (90 + 62) / 2 = 76, delta of b is -14
        let inside = build_internal_comparison(&[report_at("a", 90, &[]), report_at("b", 62, &[])]);
        assert!(inside.outlier_urls.is_empty());
    }

    #[test]
    fn module_extremes_name_the_best_and_the_worst_page() {
        let reports = [
            report_at("a", 90, &[("Performance", 80, true)]),
            report_at("b", 90, &[("Performance", 50, true), ("SEO", 70, true)]),
            report_at("c", 90, &[("Performance", 65, true)]),
        ];
        let comparison = build_internal_comparison(&reports);
        let performance = comparison
            .module_extremes
            .iter()
            .find(|e| e.module == "Performance")
            .expect("performance extreme");
        assert_eq!(
            (performance.best_url.as_str(), performance.best_score),
            ("a", 80)
        );
        assert_eq!(
            (performance.worst_url.as_str(), performance.worst_score),
            ("b", 50)
        );
        let seo = comparison
            .module_extremes
            .iter()
            .find(|e| e.module == "SEO")
            .expect("seo extreme");
        assert_eq!((seo.best_url.as_str(), seo.worst_url.as_str()), ("b", "b"));
    }

    #[test]
    fn weight_basis_is_the_lowest_contributing_basis_of_the_batch() {
        let both = [("Accessibility", 80, true), ("Performance", 50, true)];
        let only_a11y = [("Accessibility", 80, true)];
        let mixed = [report_at("a", 80, &both), report_at("b", 80, &only_a11y)];
        assert_eq!(site_quality_score_weight_basis(&mixed), 40);
        assert!(!weight_basis_is_uniform(&mixed));

        // Two neighbours that agree do not make a batch uniform when a third differs.
        let two_of_three = [
            report_at("a", 80, &both),
            report_at("b", 80, &both),
            report_at("c", 80, &only_a11y),
        ];
        assert!(!weight_basis_is_uniform(&two_of_three));

        let same = [report_at("a", 80, &both), report_at("b", 80, &both)];
        assert_eq!(site_quality_score_weight_basis(&same), 60);
        assert!(weight_basis_is_uniform(&same));

        // A module that did not contribute adds nothing, whatever weight it carries.
        let mut skipped = report_at("c", 80, &only_a11y);
        let mut ghost =
            crate::audit::normalized::ModuleScoreEntry::new("Performance", 50, "partial", false);
        ghost.weight_pct = 20;
        skipped.module_scores.push(ghost);
        assert_eq!(site_quality_score_weight_basis(&[skipped]), 40);
    }
}
