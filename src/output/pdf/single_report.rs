//! Single-report page-section renderers for `generate_pdf`.
//!
//! Each function takes ownership of the builder, appends its section's
//! components, and returns the builder for further chaining.

use crate::output::localized::is_english;
use fluent_bundle::FluentValue;
use renderreport::components::advanced::{
    ChecklistPanel, ChecklistRow, DevicePreview, DiagnosisPanel, DiagnosisRow, Divider,
    KeyValueList, List, MetricStrip, MetricStripItem, PageBreak, SectionHeaderSplit,
};
use renderreport::components::charts::{Chart, ChartType};
use renderreport::components::text::Label;
use renderreport::components::{AuditTable, CardDashboard, DashboardCard, Finding, TableColumn};
use renderreport::prelude::*;

use super::design;
use super::problem_profile::{build_problem_concentration_note, render_problem_profile};
use super::score_drivers::{
    render_accessibility_loss_breakdown, render_additional_score_drivers,
    render_score_driver_table, render_subcategory_breakdown,
};

use super::appendix::build_cli_snapshot_table;
use super::bik_guide::render_bik_guide_annex;
use super::detail_modules::{
    mobile_category_label, render_a11y_journey_findings, render_best_practices,
    render_budget_violations, render_html_conform, render_mobile, render_performance,
    render_privacy, render_screen_reader_section, render_search_experience, render_security,
    render_seo, render_tech_stack,
};
use super::diagnosis::render_diagnosis_section;
use super::en301549::render_en301549_annex;
use super::findings::render_finding_technical;
use super::helpers::{manual_recheck_instruction, map_severity, priority_label_i18n};
use super::wcag_coverage::render_wcag_coverage_section;
use crate::audit::AuditReport;
use crate::i18n::I18n;
use crate::model::{AnnexKind, ReportLevel};
use crate::output::module::active_report_modules;
use crate::output::report_model::*;

#[cfg(test)]
mod text_export;
#[cfg(test)]
mod text_guard;

/// Render a part divider — visually separates the three report parts (#246).
///
/// Each divider produces a page break, a strong level=1 section header tagged
/// with "TEIL N / 3" (or "PART N OF 3"), an audience callout, and a contents list.
/// Part 3 is visually reinforced by a thick rule before the technical appendix and
/// detailed evidence modules; its content follows on the same page.
pub(super) fn render_part_divider(
    mut builder: renderreport::engine::ReportBuilder,
    part_num: u8,
    title: &str,
    intro: &str,
    audience_title: &str,
    audience_body: &str,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    let eyebrow = if part_num == 3 {
        i18n.t("single-report-part-eyebrow-appendix")
    } else {
        i18n.t_args(
            "single-report-part-eyebrow",
            &[("part", i64::from(part_num))],
        )
    };
    if part_num > 1 {
        builder = builder.add_component(PageBreak::new());
    }
    builder = builder
        // Large chapter number — magazine-style opener.
        .add_component(
            Label::new(format!("{:02}", part_num))
                .with_size("72pt")
                .bold()
                .with_color(design::tokens::MUTED),
        )
        .add_component(
            SectionHeaderSplit::new(title, intro)
                .with_eyebrow(eyebrow)
                .with_level(1),
        )
        .add_component(
            Label::new(format!("{}: {}", audience_title, audience_body))
                .with_size("10.5pt")
                .with_color(design::tokens::NEUTRAL),
        );
    if part_num == 3 {
        // The part flows on after its divider: a page of its own held eight
        // lines (#1211).
        builder = builder.add_component(Divider::thick().with_color(design::tokens::MUTED));
    }
    builder
}

/// Scannable severity counter row for the executive dashboard — total findings
/// plus a critical/high/medium breakdown. Zero counts read as "all clear"
/// (green), non-zero counts carry their severity hue.
fn build_severity_counter_strip(vm: &ReportViewModel, i18n: &I18n) -> MetricStrip {
    let count_accent = |n: u32, hue: &'static str| {
        if n > 0 {
            hue
        } else {
            design::tokens::SUCCESS
        }
    };
    let items = vec![
        MetricStripItem::new(
            i18n.t("single-report-wcag-occurrences"),
            vm.severity.total.to_string(),
        )
        .with_accent(design::tokens::INK),
        MetricStripItem::new(
            i18n.t("severity-critical"),
            vm.severity.critical.to_string(),
        )
        .with_accent(count_accent(vm.severity.critical, design::tokens::DANGER)),
        MetricStripItem::new(i18n.t("severity-high"), vm.severity.high.to_string())
            .with_accent(count_accent(vm.severity.high, design::tokens::DANGER)),
        MetricStripItem::new(i18n.t("severity-medium"), vm.severity.medium.to_string())
            .with_accent(count_accent(vm.severity.medium, design::tokens::WARN_DEEP)),
    ];
    MetricStrip::new(items).compact()
}

/// Build a dashboard card for one module, aligned with the report's grade bands
/// (good ≥ 75, watch 40–74, problem < 40). Carries the same non-normative
/// name-suffix qualifier as the cover gauges and the technical modules
/// overview for Heuristic/Optional-tier modules (#577).
fn module_dashboard_card(module: &ModuleScore, i18n: &I18n) -> DashboardCard {
    DashboardCard {
        name: super::helpers::module_name_with_taxonomy_suffix(
            &module.name,
            &module.measurement_type,
            i18n,
        ),
        score: module.score,
        interpretation: if module.interpretation.is_empty() {
            format!("{}/100", module.score)
        } else {
            module.interpretation.clone()
        },
        good_threshold: 75,
        warn_threshold: 40,
    }
}

/// "What works well" vs "Where optimization pays off" — splits the module
/// scores into two card groups so an unbriefed reader sees strengths and
/// priorities at a glance.
fn render_module_split_dashboards(
    mut builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    // The
    // weighted, "measured" modules (Accessibility/Performance/Security/
    // Mobile/SEO) are now covered by the score-driver table above with more
    // detail (weight_pct + reasoning) — showing them a second time here as
    // strength/weakness cards was redundant. This dashboard now only covers
    // the composite/heuristic indicator modules (UX, Journey, Search
    // Experience, …) that the score-driver table deliberately excludes
    // (they don't feed the weighted site-quality score).
    let indicator_modules: Vec<&ModuleScore> = vm
        .modules
        .dashboard
        .iter()
        .filter(|m| m.measurement_type != "measured")
        .collect();
    let strong: Vec<DashboardCard> = indicator_modules
        .iter()
        .filter(|m| m.score >= 75)
        .map(|m| module_dashboard_card(m, i18n))
        .collect();
    let weak: Vec<DashboardCard> = indicator_modules
        .iter()
        .filter(|m| m.score < 75)
        .map(|m| module_dashboard_card(m, i18n))
        .collect();

    if !strong.is_empty() {
        builder = builder.add_component(
            CardDashboard::new(strong).with_title(i18n.t("single-report-dashboard-strong")),
        );
    }
    if !weak.is_empty() {
        builder = builder.add_component(
            CardDashboard::new(weak).with_title(i18n.t("single-report-dashboard-weak")),
        );
    } else if !indicator_modules.is_empty() {
        // Module *scores* (0-100 per module) are a different axis from the
        // verdict (which fails on blocking operability issues or legal flags
        // even when every module score is >= 75). An unconditional "all
        // good" claim here directly contradicted a failing verdict
        // (confirmed live in a shop site, 2026-08-31: verdict fail /
        // 4 blockers, right next to "no module needs prioritized
        // optimization"). Qualify the
        // message instead of suppressing it entirely, so the "module scores
        // are fine" observation stays but doesn't read as "nothing to fix".
        // Scoped to the indicator modules shown here — the weighted/measured
        // modules' status is the score-driver table's job, not this one's.
        let risk_gated = vm.summary.ci_verdict == crate::audit::verdict::Verdict::Fail;
        // Only modules that ran are named (#1435).
        let names: Vec<&str> = indicator_modules.iter().map(|m| m.name.as_str()).collect();
        let message = i18n.t_args(
            if risk_gated {
                "single-report-dashboard-good-but-gated"
            } else {
                "single-report-dashboard-all-good"
            },
            &[("modules", names.join(", "))],
        );
        builder = builder.add_component(Label::new(message).with_size("10.5pt").with_color(
            if risk_gated {
                design::tokens::WARN_DEEP
            } else {
                design::tokens::SUCCESS
            },
        ));
    }
    builder
}

/// One of the five fixed report dimensions (Usability / Legal / Business /
/// SEO / Performance), evaluated to a status ("bad"/"warn"/"good") and a
/// localized description. Pure data — no rendering, no `ReportViewModel`
/// dependency — so the bucketing logic below is directly unit-testable.
struct DimensionRow {
    label: String,
    description: String,
    status: &'static str,
}

/// The run's rating and CI verdict, with the reasons that drove it.
///
/// `verdict`/`verdict_reasons` appeared zero times in the rendered output, so
/// the CLI printed "FAIL — legal_flags: 5, blocking_issues: 36" while the
/// document said nothing.
///
/// Labelled "Einstufung Barrierefreiheit" / "Accessibility rating": the score band names a
/// range and certifies nothing, and this document cites BFSG and EN 301 549.
/// The certificate itself is gone (#911).
fn render_rating(
    mut builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    use crate::audit::verdict::Verdict;
    let en = is_english(i18n);

    let rating = crate::registry::SCORE_RANGE.label(vm.summary.score as f32, en);
    let verdict_word = i18n.t(match vm.summary.ci_verdict {
        Verdict::Pass => "batch-rating-verdict-pass",
        Verdict::Warn => "batch-rating-verdict-warn",
        Verdict::Fail => "batch-rating-verdict-fail",
    });

    let mut body = i18n.t_args(
        "single-report-rating-body",
        &[("rating", rating), ("verdict", verdict_word.as_str())],
    );

    // The partial-run reason is dropped here when the provisional sentence
    // below already carries it — otherwise the same fact is stated twice in
    // one paragraph.
    let reason_kinds: Vec<_> = vm
        .summary
        .ci_verdict_reasons
        .iter()
        .filter(|kind| {
            !(vm.summary.run_is_partial
                && **kind == crate::audit::verdict::VerdictReasonKind::AuditQualityNotComplete)
        })
        .collect();

    if !reason_kinds.is_empty() {
        let reasons = reason_kinds
            .iter()
            .map(|kind| kind.text(en))
            .collect::<Vec<_>>()
            .join(", ");
        body.push(' ');
        body.push_str(&i18n.t_args("batch-rating-reasons", &[("reasons", reasons)]));
    }

    if let Some(baseline) = &vm.summary.baseline {
        body.push(' ');
        body.push_str(&crate::audit::baseline::summary_text_with_occurrences(
            baseline.known,
            baseline.new,
            baseline.fixed,
            None,
            baseline.growth(),
            en,
        ));
    }

    // A run that did not complete may still state a rating, but not as a
    // settled one — and it has to say so here, not on page ~60.
    if vm.summary.run_is_partial {
        body.push(' ');
        body.push_str(&i18n.t("single-report-rating-provisional"));
    }

    let callout = match vm.summary.ci_verdict {
        Verdict::Fail => Callout::warning(&body),
        Verdict::Warn => Callout::info(&body),
        Verdict::Pass => Callout::success(&body),
    };
    builder = builder.add_component(callout.with_title(i18n.t("batch-rating-title")));
    builder.add_component(
        Label::new(i18n.t("single-report-rating-note"))
            .with_size("8.5pt")
            .with_color(design::tokens::MUTED),
    )
}

/// Renders the risks block (only "bad"/"warn" dimensions, 0..5 rows,
/// zero-risk empty state when all dimensions are "good") and, directly
/// below it, a separate strengths block for the "good" dimensions (#576).
/// Replaces the previous `build_top_risks_checklist`, which unconditionally
/// rendered all 5 dimensions — including positive ones — under a fixed
/// "Die 5 wichtigsten Risiken" title.
pub(super) fn render_risks_and_strengths(
    mut builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    let en = is_english(i18n);

    // The dimensions come from `audit::management_risk`, the same derivation
    // the JSON publishes as `summary.management_risks`. This used to be a
    // second heuristic (`compute_dimension_rows`) over severity counts and
    // three module scores: it carried different dimensions, graded them
    // differently, and the JSON's evidence-bearing rationales never reached
    // the PDF reader at all. On a corporate site the JSON held four
    // `high` risks while the panel showed three "bad" and two "warn", and two
    // `high` dimensions were missing entirely.
    //
    // The text is re-derived here in the run language from the same kind, so
    // the German PDF never shows the canonical English stored in the JSON
    // (#406).
    let dimensions: Vec<DimensionRow> = vm
        .management_risks
        .iter()
        // A module that was not run is neither a risk nor a strength, so it
        // belongs in neither panel. Without this an unrun module would be
        // partitioned into the risks bucket purely for not being "good".
        .filter(|kind| kind.tier() != crate::audit::management_risk::RiskTier::Unknown)
        .map(|kind| DimensionRow {
            label: kind.dimension(en),
            description: kind.rationale(en),
            status: kind.tier().status(),
        })
        .collect();

    let (mut risks, strengths): (Vec<DimensionRow>, Vec<DimensionRow>) =
        dimensions.into_iter().partition(|d| d.status != "good");
    // Within the risks block, "bad" outranks "warn" — a low-effort ordering
    // improvement by user impact without redesigning the dimension model.
    // `sort_by_key` is stable, so relative dimension order within each group
    // is preserved.
    risks.sort_by_key(|d| if d.status == "bad" { 0u8 } else { 1u8 });

    if risks.is_empty() {
        // Zero-risk empty state (#576) — reuses the same automated-scope
        // caveat mechanism/wording as the clean-run verdict callout (#572)
        // instead of inventing new phrasing.
        let (automated, total) = crate::wcag::coverage::coverage_stats();
        // The management report has no appendix: it points to the standard report.
        let none_key = if vm.meta.report_level.is_summary() {
            "single-report-risks-none-summary"
        } else {
            "single-report-risks-none"
        };
        let empty_state = i18n.t_args(
            none_key,
            &[("automated", automated as i64), ("total", total as i64)],
        );
        builder = builder.add_component(
            Callout::success(&empty_state).with_title(i18n.t("single-report-risks-title")),
        );
    } else {
        let title = i18n.count("single-report-risks-title-count", risks.len());
        let rows: Vec<ChecklistRow> = risks
            .into_iter()
            .map(|d| ChecklistRow::new(d.label, d.description).with_status(d.status))
            .collect();
        builder = builder.add_component(ChecklistPanel::new(rows).with_title(title));
    }

    if !strengths.is_empty() {
        let rows: Vec<ChecklistRow> = strengths
            .into_iter()
            .map(|d| ChecklistRow::new(d.label, d.description).with_status("good"))
            .collect();
        builder = builder.add_component(
            ChecklistPanel::new(rows).with_title(i18n.t("single-report-strengths-title")),
        );
    }

    builder
}

/// One entry of the management-summary measures list.
///
/// `module` is the localized module label, `title` the thing to fix and
/// `detail` the specific recommendation. Title and detail stay separate so
/// several findings that resolve into the same action — three CSP
/// misconfigurations are one "fix the CSP" — can be collapsed into one entry.
pub(super) struct TopMeasure {
    pub(super) module: String,
    pub(super) title: String,
    pub(super) detail: String,
    /// True for a WCAG/HTML finding group, which the action plan already
    /// carries as its own card; false for a module recommendation.
    pub(super) from_findings: bool,
    /// The finding behind an accessibility measure: what the decision level
    /// names in one line (id, title, reach, priority).
    pub(super) finding: Option<MeasureFinding>,
}

/// Id, reach and priority of the finding group a key measure stands for.
pub(super) struct MeasureFinding {
    pub(super) id: String,
    pub(super) rule_id: String,
    pub(super) occurrences: usize,
    pub(super) priority: Priority,
}

/// `rule — name`, with no dangling separator when the rule id is empty (a
/// finding outside the WCAG engine has no criterion; #902).
fn join_label(rule: &str, name: &str) -> String {
    match (rule.trim().is_empty(), name.trim().is_empty()) {
        (true, _) => name.to_string(),
        (false, true) => rule.to_string(),
        (false, false) => format!("{rule} — {name}"),
    }
}

/// " (+n more of the same kind)" for a measure that stands for `extra`
/// further findings, empty for none.
fn more_suffix(extra: usize, en: bool) -> String {
    match extra {
        0 => String::new(),
        n => format!(
            " {}",
            crate::i18n::count_text("single-report-measure-more", n, en)
        ),
    }
}

impl TopMeasure {
    /// Title and body of this measure as an action-plan card.
    pub(super) fn card_parts(&self, extra: usize, en: bool) -> (String, String) {
        let more = more_suffix(extra, en);
        if self.title.is_empty() {
            (self.module.clone(), format!("{}{more}", self.detail))
        } else {
            (
                format!("{} — {}", self.module, self.title),
                format!("{}{more}", self.detail),
            )
        }
    }

    /// What the first step names, as a phrase: the title with its reach, or
    /// the module and title of a module measure. A finding is named the way
    /// the decision-level line names it, so a component is only named where
    /// the selector evidence confirms it (#1170).
    fn subject(&self, en: bool) -> String {
        let Some(finding) = &self.finding else {
            return if self.title.is_empty() {
                format!(
                    "{} — {}",
                    self.module,
                    super::findings::first_sentence(&self.detail)
                )
            } else {
                format!("{} — {}", self.module, self.title)
            };
        };
        let reach_in_title = crate::audit::finding_titles::display_title_names_reach(
            &finding.rule_id,
            crate::audit::finding_titles::FindingReach {
                pages_affected: 1,
                pages_audited: 1,
                occurrences: finding.occurrences,
            },
        );
        if reach_in_title {
            self.title.clone()
        } else {
            format!(
                "{}, {}",
                self.title,
                crate::i18n::count_text("single-report-decision-reach", finding.occurrences, en)
            )
        }
    }

    /// The decision-level line: one line per measure, the text of the fix
    /// stays in the analysis level. A finding is named by id, title, reach
    /// and priority; a module measure by its module and title, and only a
    /// measure without a title by the first sentence of its text.
    fn render(&self, index: usize, extra: usize, en: bool) -> String {
        let more = more_suffix(extra, en);
        if let Some(finding) = &self.finding {
            let reach_in_title = crate::audit::finding_titles::display_title_names_reach(
                &finding.rule_id,
                crate::audit::finding_titles::FindingReach {
                    pages_affected: 1,
                    pages_audited: 1,
                    occurrences: finding.occurrences,
                },
            );
            return crate::i18n::text_args(
                if reach_in_title {
                    "single-report-decision-line-reach-in-title"
                } else {
                    "single-report-decision-line"
                },
                &[
                    ("index", FluentValue::from(index as i64)),
                    ("id", FluentValue::from(finding.id.clone())),
                    ("title", FluentValue::from(self.title.clone())),
                    (
                        "reach",
                        FluentValue::from(crate::i18n::count_text(
                            "single-report-decision-reach",
                            finding.occurrences,
                            en,
                        )),
                    ),
                    ("priority", FluentValue::from(finding.priority.label(en))),
                ],
                en,
            );
        }
        if self.title.is_empty() {
            format!(
                "{}. {} — {}{more}",
                index,
                self.module,
                super::findings::first_sentence(&self.detail)
            )
        } else {
            format!("{}. {} — {}{more}", index, self.module, self.title)
        }
    }
}

/// Measures from every module that is not accessibility, ordered by severity
/// first and by how many site-quality points the module currently costs second.
/// Each entry carries the number of further findings collapsed into it.
///
/// Without this the list was fed exclusively from WCAG finding groups, so a
/// page with no WCAG violations printed "no urgent actions required" although
/// the very same report documented performance, SEO and security work
/// further down. Everything here is already-localized view-model data; no new
/// analysis is derived at render time.
pub(super) fn cross_module_measures(vm: &ReportViewModel, i18n: &I18n) -> Vec<(TopMeasure, usize)> {
    ranked_module_measures(vm, i18n)
        .into_iter()
        .map(|ranked| (ranked.measure, ranked.extra))
        .collect()
}

/// 0 = critical … 3 = low: the order of the key-measures ranking.
fn severity_rank(severity: crate::wcag::Severity) -> u8 {
    use crate::wcag::Severity;
    match severity {
        Severity::Critical => 0,
        Severity::High => 1,
        Severity::Medium => 2,
        Severity::Low => 3,
    }
}

/// A module measure with what the cross-module ranking needs (#1133).
struct RankedModuleMeasure {
    /// 0 = critical … 3 = low.
    severity: u8,
    /// Points the module costs the site-quality score; the module's own lever.
    cost: u32,
    measure: TopMeasure,
    /// Further measures of the same kind collapsed into this one.
    extra: usize,
}

fn ranked_module_measures(vm: &ReportViewModel, i18n: &I18n) -> Vec<RankedModuleMeasure> {
    use crate::wcag::Severity;

    let details = &vm.module_details;
    let module_label = |key: &str| -> String {
        let translated = i18n.t(&format!("module-{key}"));
        if translated == format!("module-{key}") {
            key.to_string()
        } else {
            translated
        }
    };

    // Points this module currently costs the site-quality score — the tie-breaker
    // between modules whose issues share a severity.
    let cost_of = |name: &str| -> u32 {
        vm.modules
            .module_scores
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(name) && m.contributes_to_site_quality_score)
            .map(|m| (100u32.saturating_sub(m.score)) * m.weight_pct)
            .unwrap_or(0)
    };

    // (severity, module cost, measure)
    let mut ranked: Vec<(u8, u32, TopMeasure)> = Vec::new();

    if let Some(sec) = details.security.as_ref() {
        let cost = cost_of("Security");
        for (title, severity, message) in &sec.issues {
            ranked.push((
                severity_rank(*severity),
                cost,
                TopMeasure {
                    module: module_label("security"),
                    title: title.clone(),
                    detail: message.clone(),
                    from_findings: false,
                    finding: None,
                },
            ));
        }
    }
    if let Some(mobile) = details.mobile.as_ref() {
        let cost = cost_of("Mobile");
        for (category, severity, message) in &mobile.issues {
            ranked.push((
                severity_rank(*severity),
                cost,
                TopMeasure {
                    module: module_label("mobile"),
                    // Same localization the mobile module section uses — the
                    // raw snake_case category must not reach the report.
                    title: mobile_category_label(category, i18n),
                    detail: message.clone(),
                    from_findings: false,
                    finding: None,
                },
            ));
        }
    }
    if let Some(seo) = details.seo.as_ref() {
        let cost = cost_of("SEO");
        for (title, severity, message) in &seo.meta_issues {
            ranked.push((
                severity_rank(*severity),
                cost,
                TopMeasure {
                    module: module_label("seo"),
                    title: title.clone(),
                    detail: message.clone(),
                    from_findings: false,
                    finding: None,
                },
            ));
        }
        // Technical SEO issues carry a localized severity *label* rather than a
        // typed severity, so they rank below the typed ones as Medium.
        for (_issue_type, message, _severity_label) in &seo.technical_issues {
            ranked.push((
                severity_rank(Severity::Medium),
                cost,
                TopMeasure {
                    module: module_label("seo"),
                    title: String::new(),
                    detail: message.clone(),
                    from_findings: false,
                    finding: None,
                },
            ));
        }
    }
    // HTML conformance: one written measure per rule family (#899).
    if let Some(hc) = details.html_conform.as_ref() {
        let cost = cost_of("HTML Conformance");
        for (title, severity, fix) in &hc.measures {
            ranked.push((
                severity_rank(*severity),
                cost,
                TopMeasure {
                    module: module_label("html-conformance"),
                    title: title.clone(),
                    detail: fix.clone(),
                    // The same family is a finding group of its own, so the
                    // action plan already carries it as a card.
                    from_findings: true,
                    finding: None,
                },
            ));
        }
    }
    // Performance recommendations are already prioritized by their own module
    // and carry no per-item severity; they rank as Medium.
    if let Some(perf) = details.performance.as_ref() {
        let cost = cost_of("Performance");
        for recommendation in &perf.recommendations {
            ranked.push((
                severity_rank(Severity::Medium),
                cost,
                TopMeasure {
                    module: module_label("performance"),
                    title: String::new(),
                    detail: recommendation.clone(),
                    from_findings: false,
                    finding: None,
                },
            ));
        }
    }

    // The same defect is a key measure once, as its leading finding (#1437). A
    // module text may add a remark to the finding's own text.
    ranked.retain(|(_, _, measure)| {
        !vm.findings
            .merged_texts
            .iter()
            .any(|text| !text.is_empty() && measure.detail.contains(text))
    });

    ranked.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));

    // Collapse findings that resolve into the same action. Three separate CSP
    // misconfigurations are three findings but one measure — listing them
    // individually filled a five-slot management list with one topic.
    let mut collapsed: Vec<RankedModuleMeasure> = Vec::new();
    for (severity, cost, measure) in ranked {
        let same = |kept: &RankedModuleMeasure| {
            kept.measure.module == measure.module && kept.measure.title == measure.title
        };
        if !measure.title.is_empty() && collapsed.iter().any(same) {
            if let Some(entry) = collapsed.iter_mut().find(|kept| same(kept)) {
                entry.extra += 1;
            }
        } else {
            collapsed.push(RankedModuleMeasure {
                severity,
                cost,
                measure,
                extra: 0,
            });
        }
    }
    collapsed
}

/// Whether a finding group belongs to the accessibility module (a WCAG
/// engine rule id such as `images/alt-missing`, or `a11y_journey.*`), as
/// opposed to html_conform, security, seo, … which carry a `<module>.` prefix.
fn is_accessibility_rule(rule_id: &str) -> bool {
    !rule_id.contains('.') || rule_id.starts_with("a11y_journey.")
}

/// The measures the key-measures list names, in order, with the number of
/// further findings collapsed into each. The single source for that list and
/// for the action plan, which carries a card for every entry (#902-8).
pub(super) fn top_measures(vm: &ReportViewModel, i18n: &I18n) -> Vec<(TopMeasure, usize)> {
    use crate::audit::prioritization::is_mandatory;

    let accessibility = module_label_accessibility(i18n);
    let mut candidates: Vec<Candidate> = vm
        .findings
        .top_findings
        .iter()
        // Only accessibility groups carry the "Accessibility" label and a
        // written recommendation; HTML conformance, security and SEO
        // findings enter through `ranked_module_measures` under their own
        // module name. Labelling them "Barrierefreiheit — Unsafe inline
        // script: " (empty text) was a mislabel.
        .filter(|group| is_accessibility_rule(&group.finding.rule_id))
        .map(|group| Candidate {
            severity: severity_rank(group.finding.severity),
            optional: u8::from(!is_mandatory(
                group.finding.category(),
                &group.finding.wcag_level,
            )),
            reach: group.finding.occurrence_count,
            leverage: group.finding.priority_score,
            measure: TopMeasure {
                module: accessibility.clone(),
                title: group.title.clone(),
                detail: group.recommendation.clone(),
                from_findings: true,
                finding: Some(MeasureFinding {
                    id: group.finding.id.clone(),
                    rule_id: group.finding.rule_id.clone(),
                    occurrences: group.finding.occurrence_count,
                    priority: group.priority,
                }),
            },
            extra: 0,
        })
        .collect();
    candidates.extend(
        ranked_module_measures(vm, i18n)
            .into_iter()
            .map(|ranked| Candidate {
                severity: ranked.severity,
                optional: 1,
                reach: 1 + ranked.extra,
                leverage: ranked.cost as f32,
                measure: ranked.measure,
                extra: ranked.extra,
            }),
    );

    rank_measures(candidates)
}

/// One entry of the key-measures ranking; lower `severity` is more urgent.
struct Candidate {
    severity: u8,
    /// 0 for a WCAG A/AA obligation, 1 for everything else.
    optional: u8,
    reach: usize,
    leverage: f32,
    measure: TopMeasure,
    extra: usize,
}

/// One list for all modules (#1133): severity first, at equal severity the
/// WCAG A/AA obligations ahead of everything else, then reach, then leverage.
/// The sort is stable, so equal entries keep the order the accessibility
/// groups (`action_order`) and the module lists already have; a Low hint never
/// outranks a High finding of any module. The first five are the key measures.
fn rank_measures(mut candidates: Vec<Candidate>) -> Vec<(TopMeasure, usize)> {
    candidates.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then(a.optional.cmp(&b.optional))
            .then(b.reach.cmp(&a.reach))
            .then(b.leverage.total_cmp(&a.leverage))
    });
    candidates
        .into_iter()
        .take(5)
        .map(|candidate| (candidate.measure, candidate.extra))
        .collect()
}

/// Findings the quick report names; the key-measures list of the other levels
/// names up to five.
const QUICK_MEASURES: usize = 3;

pub(super) fn build_top_measures_list(vm: &ReportViewModel, limit: usize, i18n: &I18n) -> List {
    let en = is_english(i18n);
    let mut list = List::new().with_title(i18n.t("single-report-measures-title"));

    let measures: Vec<_> = top_measures(vm, i18n).into_iter().take(limit).collect();

    if measures.is_empty() {
        list = list.add_item(i18n.t("single-report-measures-none"));
        return list;
    }

    for (idx, (measure, extra)) in measures.iter().enumerate() {
        list = list.add_item(measure.render(idx + 1, *extra, en));
    }

    list
}

fn module_label_accessibility(i18n: &I18n) -> String {
    let translated = i18n.t("module-accessibility");
    if translated == "module-accessibility" {
        "Accessibility".to_string()
    } else {
        translated
    }
}

/// Scope line (#575): this report only ever covers exactly one audited URL,
/// checked with both desktop and mobile viewports (the pipeline always runs
/// both — see `pipeline.rs`'s unconditional dual-viewport pass), and never
/// crawls the rest of the site.
///
/// Shown on the cover *and* at the top of the management summary, from this
/// one source: a reader who only ever sees the cover would otherwise read
/// "Barrierefreiheit 100" as a statement about the whole site.
pub(super) fn audit_scope_line(en: bool) -> String {
    crate::i18n::text("single-report-scope-line", en)
}

/// Check status (#1229): the automated finding score and what it does not say,
/// in one compact block on the first summary page. The score counts confirmed
/// violations only; heuristic warnings and points to confirm by hand are
/// documented but not scored, and the criteria with automated approaches are
/// often covered only in parts. So a score of 100 next to 103 points to
/// confirm is read as what it is, and the closing line states that no
/// automated run demonstrates full WCAG conformance. Every number is already
/// in the report (`vm.summary.score`, the evidence classes, the criterion
/// states); nothing is derived here.
fn render_check_status(
    builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    let evidence = &vm.findings.evidence;
    let manual_only = crate::wcag::coverage::manual_review_criteria().len();
    let (supported, total) = crate::wcag::coverage::coverage_stats();
    let count = |value: u32| i64::from(value);
    // The short levels have no appendix: they point to the standard report.
    let manual_key = if vm.meta.report_level.is_summary() {
        "single-report-status-manual-value-summary"
    } else {
        "single-report-status-manual-value"
    };
    let list = KeyValueList::new()
        .with_title(i18n.t("single-report-status-title"))
        .add(
            i18n.t("single-report-status-score"),
            i18n.t_args(
                "single-report-status-score-value",
                &[("score", count(vm.summary.score))],
            ),
        )
        .add(
            i18n.t("single-report-status-violations"),
            i18n.t_args(
                "single-report-status-violations-value",
                &[("count", count(evidence.confirmed_violations))],
            ),
        )
        .add(
            i18n.t("single-report-status-warnings"),
            i18n.t_args(
                "single-report-status-warnings-value",
                &[("count", count(evidence.warnings))],
            ),
        )
        .add(
            i18n.t("single-report-status-manual"),
            i18n.t_args(
                manual_key,
                &[
                    ("count", count(evidence.manual_checks)),
                    ("manual_only", manual_only as i64),
                ],
            ),
        )
        .add(
            i18n.t("single-report-status-criteria"),
            i18n.t_args(
                "single-report-status-criteria-value",
                &[
                    ("checked", count(evidence.criteria_checked)),
                    ("supported", supported as i64),
                    ("total", total as i64),
                ],
            ),
        )
        .add(
            i18n.t("single-report-status-blind-spots"),
            i18n.t("single-report-status-blind-spots-value"),
        );
    builder.add_component(list).add_component(
        Label::new(i18n.t("single-report-status-conformance"))
            .with_size("9pt")
            .bold()
            .with_color(design::tokens::NEUTRAL),
    )
}

/// One sentence of result and first step (#1211): how many confirmed WCAG
/// occurrences the page has and how many of them are critical or high, then
/// the first key measure by name. Only measured counts and the title of the
/// first measure, nothing derived; no callout for a page without a measure.
fn render_first_step(
    builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    let en = is_english(i18n);
    let Some((measure, _)) = top_measures(vm, i18n).into_iter().next() else {
        return builder;
    };
    let result = if vm.severity.total == 0 {
        i18n.t("single-report-first-step-none")
    } else {
        i18n.t_args(
            "single-report-first-step-result",
            &[
                ("total", i64::from(vm.severity.total)),
                ("severe", i64::from(vm.severity.critical + vm.severity.high)),
            ],
        )
    };
    let action = i18n.t_args(
        "single-report-first-step-action",
        &[("subject", measure.subject(en))],
    );
    // Plain lines, not a card: the first page also holds verdict, rating and
    // problem profile, and the contents must still follow on page 3 (#1210).
    builder
        .add_component(
            Label::new(i18n.t("single-report-first-step-title"))
                .with_size("10.5pt")
                .bold()
                .with_color(design::tokens::NEUTRAL),
        )
        .add_component(Label::new(format!("{result} {action}")).with_size("10pt"))
}

pub(super) fn render_management_page(
    builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    render_management_rest(render_management_first_page(builder, vm, i18n), vm, i18n)
}

/// The first summary page: headline verdict, rating and problem profile. The
/// table of contents follows directly behind it (#1210); the rest of the
/// management summary (`render_management_rest`) comes after the contents.
pub(super) fn render_management_first_page(
    mut builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    builder = builder.add_component(
        SectionHeaderSplit::new(
            i18n.t("single-report-management-title"),
            i18n.t("single-report-management-intro"),
        )
        .with_eyebrow(i18n.t("single-report-management-eyebrow"))
        .with_level(1),
    );
    builder = render_first_page_facts(builder, vm, i18n);

    builder = render_rating(builder, vm, i18n);

    // Problem profile badge
    builder = render_problem_profile(builder, vm, i18n);

    render_audit_quality_note(builder, vm, i18n)
}

/// What every short summary opens with, in this order: scope line, severity
/// counters, check status, first step and the overall verdict. The one source
/// for the management summary and the quick report.
fn render_first_page_facts(
    mut builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    let en = is_english(i18n);
    builder = builder.add_component(
        Label::new(audit_scope_line(en))
            .with_size("10.5pt")
            .bold()
            .with_color(design::tokens::NEUTRAL),
    );

    // 1. Scannable severity counters — the 20-second top line
    builder = builder.add_component(build_severity_counter_strip(vm, i18n));
    // Short definition right at first use, so a reader doesn't have to reach
    // the methodology appendix to learn "Vorkommen" != "distinct rule" — the
    // full breakdown (finding groups vs. occurrences, all categories) still
    // lives only in the appendix, this is just the one-line pointer (#572).
    builder = builder.add_component(
        Label::new(i18n.t("single-report-occurrences-definition"))
            .with_size("8.5pt")
            .with_color(design::tokens::MUTED),
    );

    builder = render_check_status(builder, vm, i18n);

    builder = render_first_step(builder, vm, i18n);

    // 2. Overall verdict (the single core sentence)
    builder.add_component(
        Callout::info(&vm.summary.verdict).with_title(i18n.t("single-report-overall-verdict")),
    )
}

/// Surface a partial/insufficient audit run right here, not only in the
/// methodology appendix (#575-adjacent review finding, 2026-09-01): a
/// reader who never reaches the appendix must still see that the scores
/// above describe a downgraded run.
fn render_audit_quality_note(
    builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    let Some(note) = &vm.summary.audit_quality_note else {
        return builder;
    };
    // Insufficient (failed rule checks) is a genuine data-quality problem
    // and stays a warning; Partial (a stability/retry budget hit) is a
    // normal automated-audit coverage limitation and is framed calmer,
    // as "Coverage" rather than "Audit Quality" (feedback: a plain
    // "audit incomplete" warning next to a clean run read as if the
    // tool itself had failed, see `audit_quality_severe`).
    let callout = if vm.summary.audit_quality_severe {
        Callout::warning(note).with_title(i18n.t("single-report-audit-quality"))
    } else {
        Callout::info(note).with_title(i18n.t("single-report-coverage"))
    };
    builder.add_component(callout)
}

/// The quick report (first contact): the shared opening facts, the top
/// findings, the limits of automated testing and the way to the full reports.
/// Everything else stays out; the cover and this part are two to three pages.
pub(super) fn render_quick_report(
    mut builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    builder = builder.add_component(
        SectionHeaderSplit::new(
            i18n.t("single-report-quick-title"),
            i18n.t("single-report-quick-intro"),
        )
        .with_eyebrow(i18n.t("single-report-quick-eyebrow"))
        .with_level(1),
    );
    builder = render_first_page_facts(builder, vm, i18n);
    builder = render_audit_quality_note(builder, vm, i18n);
    builder = builder.add_component(build_top_measures_list(vm, QUICK_MEASURES, i18n));
    builder = builder.add_component(
        Callout::info(&vm.methodology.limitations).with_title(i18n.t("callout-limitations-title")),
    );
    builder.add_component(
        Callout::success(i18n.t("single-report-quick-next-step"))
            .with_title(i18n.t("single-report-quick-next-step-title")),
    )
}

/// Quality profile, score drivers, breakdowns, risks and measures: the rest of
/// the management summary behind the table of contents.
pub(super) fn render_management_rest(
    mut builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    let en = is_english(i18n);

    // 2b. Quality profile radar — balance across all dimensions at a glance.
    let radar_data: Vec<(String, f64)> = vm
        .modules
        .dashboard
        .iter()
        .map(|m| {
            let short = m
                .name
                .split([' ', '&'])
                .next()
                .unwrap_or(m.name.as_str())
                .trim()
                .to_string();
            (short, m.score as f64)
        })
        .collect();
    if radar_data.len() >= 3 {
        builder = builder.add_component(
            Chart::new(i18n.t("single-report-quality-profile"), ChartType::Radar)
                .add_series("scores", radar_data),
        );
    }

    // 2c. Score-driver table — the radar shows *balance*, this answers
    // "why is the site-quality score X": which modules pull it down vs.
    // stabilize it, and how much each one actually weighs.
    builder = render_score_driver_table(builder, vm, i18n);

    // 2d. Problem-concentration diagnosis — the bridge between the score
    // level above and the technical root-cause list on a later page: "how
    // concentrated are the occurrences on a few recurring causes".
    if let Some(note) = build_problem_concentration_note(vm, i18n) {
        builder = builder.add_component(Label::new(note).with_size("10.5pt"));
    }

    // 2d-bis. Additional score drivers beyond Accessibility — the note above
    // only explains the WCAG occurrences; on sites where Performance or
    // Security are equally significant drags on the site-quality score, they were
    // left unexplained next to their number in the table above (feedback:
    // management summary read as accessibility-only, e.g. "Performance 16"
    // and "Security 22" had no plain-language reason next to them).
    builder = render_additional_score_drivers(builder, vm, i18n);

    // 2e. Accessibility/Security sub-category breakdown — a low module
    // score explained at a finer grain than one number.
    let en_label = i18n.t("module-accessibility");
    // Same areas and numbers as the JSON `accessibility_score_breakdown`: the
    // points each area cost, adding up to `100 - accessibility score` (#902
    // item 10).
    let accessibility_entries: Vec<(String, u32)> = vm
        .modules
        .accessibility_score_areas
        .iter()
        .filter_map(|c| {
            let area = crate::taxonomy::ScoreArea::from_label(&c.area)?;
            Some((
                area.localized_label(en).to_string(),
                c.estimated_lost_points,
            ))
        })
        .collect();
    // Where each critical accessibility finding counts, from the findings'
    // own score area.
    let accessibility_critical: Vec<(String, String)> = vm
        .findings
        .all_findings
        .iter()
        .filter(|f| f.finding.severity == crate::taxonomy::Severity::Critical)
        .filter_map(|f| {
            let area = crate::taxonomy::score_area_for_rule(&f.finding.rule_id)?;
            Some((f.title.clone(), area.localized_label(en).to_string()))
        })
        .collect();
    builder = render_accessibility_loss_breakdown(
        builder,
        &en_label,
        vm.summary.score,
        &accessibility_entries,
        &accessibility_critical,
        i18n,
    );

    let security_label = i18n.t("module-security");
    let security_entries: Vec<(String, u32)> = vm
        .modules
        .security_category_scores
        .iter()
        .map(|s| (s.category_kind.label(en).to_string(), s.score))
        .collect();
    builder = render_subcategory_breakdown(builder, &security_label, &security_entries, &[], i18n);

    // 3. Strengths vs. priorities as card groups
    builder = render_module_split_dashboards(builder, vm, i18n);

    // 4. Risks & strengths
    builder = render_risks_and_strengths(builder, vm, i18n);

    // 4b. Deliberate operator settings / policies (#1269)
    builder = render_operator_policies(builder, &vm.policies, i18n);

    // 5. Measures
    builder = builder.add_component(build_top_measures_list(vm, 5, i18n));

    builder
}
/// Renders deliberate operator settings / policies in their own named panel
/// without score deduction (#1269). Empty when no policy findings exist.
pub(in crate::output::pdf) fn render_operator_policies(
    mut builder: renderreport::engine::ReportBuilder,
    policies: &[crate::output::report_model::PolicyNote],
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    if policies.is_empty() {
        return builder;
    }
    let rows: Vec<ChecklistRow> = policies
        .iter()
        .map(|p| ChecklistRow::new(&p.title, &p.detail).with_status("info"))
        .collect();
    builder = builder.add_component(ChecklistPanel::new(rows).with_title(i18n.t_args(
        "pdf-policies-title",
        &[("count", policies.len().to_string())],
    )));
    builder.add_component(
        Label::new(i18n.t("pdf-policies-note"))
            .with_size("8.5pt")
            .with_color(design::tokens::MUTED),
    )
}

/// Sections 5b + 6+ — diagnosis, findings by severity tier, module metrics, appendix.
pub(super) fn render_tech_details(
    mut builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    report: &AuditReport,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    // Technical modules overview DiagnosisPanel
    if !vm.modules.dashboard.is_empty() {
        let diag_rows: Vec<DiagnosisRow> = vm
            .modules
            .dashboard
            .iter()
            .map(|module| {
                // Security's colour follows the same finding-corrected band as
                // its label (#902-2), not the bare score.
                let status_score = match vm.module_details.security.as_ref() {
                    Some(sec)
                        if module.score == sec.score
                            && (module.name == i18n.t("module-security")
                                || module.name == "Security") =>
                    {
                        sec.band_score
                    }
                    _ => module.score,
                };
                let status = if status_score >= 80 {
                    "good"
                } else if status_score >= 50 {
                    "warn"
                } else {
                    "bad"
                };
                let display_name = super::helpers::module_name_with_taxonomy_suffix(
                    &module.name,
                    &module.measurement_type,
                    i18n,
                );
                DiagnosisRow::new(&display_name, format!("{}/100", module.score))
                    .with_status(status)
            })
            .collect();
        builder = builder.add_component(
            DiagnosisPanel::new(diag_rows).with_title(i18n.t("panel-modules-overview")),
        );
    }

    if vm.severity.has_issues {
        builder = render_diagnosis_section(builder, &vm.diagnosis, i18n);
    }
    // Element-evidence crop temp files are named `ams-evidence-{ts}-{n}.png`,
    // keyed off the report timestamp (matches `cleanup_screenshot_temps`'s
    // desktop/mobile naming) plus a per-report sequence number.
    let report_ts = report.timestamp.timestamp_nanos_opt().unwrap_or(0);
    let mut evidence_seq: usize = 0;
    let mut acronyms_expanded = false;
    builder = render_findings_section(
        builder,
        vm,
        i18n,
        report_ts,
        &mut evidence_seq,
        &mut acronyms_expanded,
    );

    // Interactive Accessibility-Journey findings (Phase 2+)
    if !report.interactive_findings.is_empty() {
        builder = render_a11y_journey_findings(
            builder,
            &report.interactive_findings,
            report.accessibility_journey.as_ref(),
            i18n,
        );
    }

    // Screen-reader reading-order audit (#411)
    if let Some(sr) = report.screen_reader_audit.as_ref() {
        builder = render_screen_reader_section(
            builder,
            sr,
            report.patterns.as_ref(),
            super::detail_modules::bfsg_relevant_wcag_findings(&vm.findings.all_findings),
            i18n,
        );
        builder = super::annotations::render_reading_flow_annotations(
            builder,
            vm.annotations.as_ref(),
            i18n,
        );
    }

    if let Some(resolved) = vm.annotations.as_ref() {
        builder = super::annotations::render_assessments_section(builder, resolved, false, i18n);
    }

    builder
}

pub(super) fn render_appendix_full(
    mut builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    report: &AuditReport,
    findings: &[crate::audit::normalized::NormalizedFinding],
    config: &ReportConfig,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    let en = is_english(i18n);
    builder = builder.add_component(PageBreak::new()).add_component(
        SectionHeaderSplit::new(
            i18n.t("single-report-appendix-title"),
            i18n.t("single-report-appendix-intro"),
        )
        .with_eyebrow(i18n.t("single-report-appendix-eyebrow"))
        .with_level(1),
    );

    // WCAG Coverage (issue #37)
    if !vm.meta.report_level.is_summary() {
        builder = render_wcag_coverage_section(builder, report, i18n);
        builder = render_manual_only_criteria_note(builder, i18n);

        // EN 301 549 clause annex — opt-in only (see `--annex en301549`).
        if config.annex == Some(AnnexKind::En301549) {
            builder = render_en301549_annex(
                builder,
                findings,
                &report.accessibility.wcag_results.rule_outcomes,
                i18n,
            );
        }

        // BIK-für-Alle guide chapter mapping — opt-in only (see `--annex bik`).
        if config.annex == Some(AnnexKind::Bik) {
            let seo_technical_issues: Vec<crate::seo::SeoIssue> = report
                .discoverability
                .seo
                .as_ref()
                .map(|s| crate::seo::collect_seo_issues(s, en).technical)
                .unwrap_or_default();
            let easy_language_detected = report
                .patterns
                .as_ref()
                .is_some_and(|p| p.recognized.iter().any(|r| r.pattern == "EasyLanguage"));
            let screen_reader_issues: &[crate::screen_reader::SrAuditIssue] = report
                .screen_reader_audit
                .as_ref()
                .map(|sr| sr.issues.as_slice())
                .unwrap_or(&[]);
            let accessibility_assessments =
                crate::audit::normalized::normalize_assessments(&report.accessibility.wcag_results);
            builder = render_bik_guide_annex(
                builder,
                findings,
                &report.interactive_findings,
                screen_reader_issues,
                &seo_technical_issues,
                easy_language_detected,
                &accessibility_assessments,
                i18n,
            );
        }
    }

    builder = render_assessment_and_execution_notes(builder, report, i18n);

    // Methodology / disclaimer text blocks
    let limitations_title = i18n.t("callout-limitations-title");
    let limitations_text = format!("{}: {}", limitations_title, vm.methodology.limitations);
    builder = builder.add_component(
        Label::new(&limitations_text)
            .with_size("10.5pt")
            .with_color("#475569"),
    );

    let disclaimer_title = i18n.t("callout-note-title");
    let disclaimer_text = format!("{}: {}", disclaimer_title, vm.methodology.disclaimer);
    builder = builder.add_component(
        Label::new(&disclaimer_text)
            .with_size("10.5pt")
            .with_color("#475569"),
    );

    // Complete violations list
    builder = render_appendix_section(builder, vm, i18n);

    builder
}

/// Fixed list of WCAG A/AA criteria that stay outside automated
/// testing on structural grounds, not merely "not yet implemented" — the
/// contentual sensibleness of a focus order (2.4.3), the intelligibility of
/// an error message (3.3.1), the practical usability of 400% zoom (1.4.4/
/// 1.4.10), the factual correctness of an alt text (1.1.1) or a video's
/// caption/transcript summary (1.2.1/1.2.2) can never be judged from markup
/// alone, however good the tool. Deliberately not derived from this page's
/// findings (unlike the EN 301 549/BIK annexes) — a 0-finding report would
/// otherwise leave this fully invisible, which is exactly the transparency
/// gap this section closes. Renders unconditionally (no `--annex` flag),
/// same report-level gate as the WCAG coverage section it follows.
fn render_manual_only_criteria_note(
    builder: renderreport::engine::ReportBuilder,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    let rows = [
        (
            "single-report-manual-only-focus-order",
            "single-report-manual-only-focus-order-text",
        ),
        (
            "single-report-manual-only-error-identification",
            "single-report-manual-only-error-identification-text",
        ),
        (
            "single-report-manual-only-reflow",
            "single-report-manual-only-reflow-text",
        ),
        (
            "single-report-manual-only-non-text",
            "single-report-manual-only-non-text-text",
        ),
        (
            "single-report-manual-only-media",
            "single-report-manual-only-media-text",
        ),
    ]
    .into_iter()
    .map(|(label, text)| ChecklistRow::new(i18n.t(label), i18n.t(text)))
    .collect();
    builder.add_component(
        ChecklistPanel::new(rows).with_title(i18n.t("single-report-manual-only-title")),
    )
}

/// One row per distinct (label, hint) pair, in first-seen order, with the
/// number of occurrences ("1.4.3 · Manuelle Prüfung · 4×"): the same fix
/// sentence is shown once instead of once per element (#952). At most `cap`
/// rows are returned.
fn grouped_checklist_rows(entries: Vec<(String, String)>, cap: usize) -> Vec<ChecklistRow> {
    let mut groups: Vec<(String, String, usize)> = Vec::new();
    for (label, text) in entries {
        match groups
            .iter_mut()
            .find(|(l, t, _)| *l == label && *t == text)
        {
            Some(group) => group.2 += 1,
            None => groups.push((label, text, 1)),
        }
    }
    groups
        .into_iter()
        .take(cap)
        .map(|(label, text, count)| {
            let label = if count > 1 {
                format!("{label} · {count}\u{d7}")
            } else {
                label
            };
            ChecklistRow::new(label, text).with_status("warn")
        })
        .collect()
}

fn render_assessment_and_execution_notes(
    mut builder: renderreport::engine::ReportBuilder,
    report: &AuditReport,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    let en = is_english(i18n);
    let wcag = &report.accessibility.wcag_results;
    if !wcag.warnings.is_empty() || !wcag.not_testables.is_empty() {
        let mut entries: Vec<(String, String)> = Vec::new();
        for finding in wcag.not_testables.iter() {
            let mut recommendation = finding
                .rule_id
                .as_deref()
                .and_then(crate::output::explanations::get_explanation)
                .or_else(|| crate::output::explanations::get_explanation(&finding.rule))
                .map(|explanation| explanation.recommendation(en))
                .unwrap_or_else(|| i18n.t("single-report-manual-review-fallback"));
            if let Some(instruction) = manual_recheck_instruction(&finding.rule, en) {
                recommendation.push(' ');
                recommendation.push_str(&instruction);
            }
            entries.push((
                format!(
                    "{} · {}",
                    finding.rule,
                    i18n.t("single-report-manual-review")
                ),
                recommendation,
            ));
        }
        for finding in wcag.warnings.iter() {
            let mut text = finding
                .rule_id
                .as_deref()
                .and_then(crate::output::explanations::get_explanation)
                .or_else(|| crate::output::explanations::get_explanation(&finding.rule))
                .map(|explanation| explanation.recommendation(en))
                .unwrap_or_else(|| i18n.t("single-report-warning-fallback"));
            if let Some(instruction) = manual_recheck_instruction(&finding.rule, en) {
                text.push(' ');
                text.push_str(&instruction);
            }
            entries.push((
                format!("{} · {}", finding.rule, i18n.t("single-report-warning")),
                text,
            ));
        }
        let rows = grouped_checklist_rows(entries, 20);
        builder = builder.add_component(
            ChecklistPanel::new(rows)
                .with_title(i18n.t("single-report-manual-and-heuristic-title")),
        );
    }

    if let Some(journey) = report.accessibility_journey.as_ref() {
        let execution = &journey.execution;
        let budget = if execution.budget_exhausted {
            i18n.t("single-report-journey-budget-exhausted")
        } else {
            String::new()
        };
        let text = i18n.t_args(
            "single-report-journey-coverage",
            &[
                ("completed", FluentValue::from(execution.completed as i64)),
                ("attempted", FluentValue::from(execution.attempted as i64)),
                ("failed", FluentValue::from(execution.failed as i64)),
                ("skipped", FluentValue::from(execution.skipped as i64)),
                ("budget", FluentValue::from(budget)),
            ],
        );
        builder = builder.add_component(Label::new(text).with_size("10.5pt").with_color("#475569"));
    }

    builder
}

fn render_findings_section(
    mut builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    i18n: &I18n,
    report_ts: i64,
    evidence_seq: &mut usize,
    acronyms_expanded: &mut bool,
) -> renderreport::engine::ReportBuilder {
    if vm.severity.has_issues {
        builder = builder.add_component(PageBreak::new()).add_component(
            SectionHeaderSplit::new(
                i18n.t("single-report-findings-title"),
                i18n.t("single-report-findings-intro"),
            )
            .with_eyebrow(i18n.t("single-report-findings-eyebrow"))
            .with_level(2),
        );

        let all_findings = &vm.findings.all_findings;

        let systemic_mandatory: Vec<&FindingGroup> = all_findings
            .iter()
            .filter(|f| f.is_component_issue && f.criticality_tier == CriticalityTier::Mandatory)
            .collect();

        let systemic_optimization: Vec<&FindingGroup> = all_findings
            .iter()
            .filter(|f| f.is_component_issue && f.criticality_tier == CriticalityTier::Optimization)
            .collect();

        let local_mandatory: Vec<&FindingGroup> = all_findings
            .iter()
            .filter(|f| !f.is_component_issue && f.criticality_tier == CriticalityTier::Mandatory)
            .collect();

        let local_optimization: Vec<&FindingGroup> = all_findings
            .iter()
            .filter(|f| {
                !f.is_component_issue && f.criticality_tier == CriticalityTier::Optimization
            })
            .collect();

        // Overview row so the classification header carries substance instead of
        // sitting alone on an otherwise blank page. One tile per rendered
        // category below (rather than two combined totals) so each number
        // maps 1:1 to the heading it belongs to — a combined "Einzelfälle"
        // total previously hid the fact that its optimization share is
        // rendered chapters later under a differently-named heading (#local
        // vs. #systemic classification page).
        builder = builder.add_component(
            MetricStrip::new(vec![
                MetricStripItem::new(
                    i18n.t("single-report-strip-systemic-mandatory"),
                    systemic_mandatory.len().to_string(),
                )
                .with_accent(if !systemic_mandatory.is_empty() {
                    design::tokens::INFO
                } else {
                    design::tokens::SUCCESS
                }),
                MetricStripItem::new(
                    i18n.t("single-report-strip-systemic-optimization"),
                    systemic_optimization.len().to_string(),
                )
                .with_accent(design::tokens::NEUTRAL),
                MetricStripItem::new(
                    i18n.t("single-report-strip-local-mandatory"),
                    local_mandatory.len().to_string(),
                )
                .with_accent(if !local_mandatory.is_empty() {
                    design::tokens::INFO
                } else {
                    design::tokens::SUCCESS
                }),
                MetricStripItem::new(
                    i18n.t("single-report-strip-local-optimization"),
                    local_optimization.len().to_string(),
                )
                .with_accent(design::tokens::NEUTRAL),
            ])
            .compact(),
        );

        // Findings matrix (#570): a single compact table listing every finding
        // group across all four buckets, sorted worst-first, so a reader can
        // prioritize and locate a specific finding without paging through the
        // full set of detail cards that follow below. Purely additive — does
        // not replace or alter the per-category cards rendered afterward.
        const FINDINGS_MATRIX_MAX_ROWS: usize = 30;

        // In the shared finding order, like the JSON.
        let matrix_findings: Vec<&FindingGroup> = all_findings.iter().collect();

        if !matrix_findings.is_empty() {
            builder = builder.add_component(
                Label::new(i18n.t("single-report-matrix-intro")).with_size("10.5pt"),
            );

            // Four columns with the full finding title: six narrow ones cut
            // titles at 48 and actions at 72 characters. The action and the
            // owner are in the detail card below.
            let mut table = AuditTable::new(vec![
                TableColumn::new(i18n.t("batch-col-priority")).with_width("13%"),
                TableColumn::new(i18n.t("single-report-matrix-col-finding")).with_width("55%"),
                TableColumn::new(i18n.t("batch-col-occurrences")).with_width("16%"),
                TableColumn::new(i18n.t("label-effort")).with_width("16%"),
            ])
            .with_title(i18n.t("single-report-matrix-title"));

            for group in matrix_findings.iter().take(FINDINGS_MATRIX_MAX_ROWS) {
                let finding = if group.finding.wcag_criterion.is_empty() {
                    group.title.clone()
                } else if group.finding.wcag_level.is_empty() {
                    format!("{} · WCAG {}", group.title, group.finding.wcag_criterion)
                } else {
                    format!(
                        "{} · WCAG {} ({})",
                        group.title, group.finding.wcag_criterion, group.finding.wcag_level
                    )
                };
                let scope = i18n.count(
                    if group.is_component_issue {
                        "single-report-matrix-systemic"
                    } else {
                        "single-report-matrix-local"
                    },
                    group.finding.occurrence_count,
                );
                table = table.add_row(vec![
                    priority_label_i18n(group.priority, i18n),
                    finding,
                    scope,
                    super::helpers::effort_label_i18n(group.effort, i18n),
                ]);
            }
            builder = builder.add_component(table);

            let remaining = matrix_findings
                .len()
                .saturating_sub(FINDINGS_MATRIX_MAX_ROWS);
            if remaining > 0 {
                let note = i18n.count_with(
                    "single-report-matrix-more",
                    remaining,
                    &[("more", i18n.count("count-more-findings", remaining))],
                );
                builder = builder.add_component(
                    Label::new(note)
                        .with_size("9pt")
                        .with_color(design::tokens::NEUTRAL),
                );
            }
        }

        // The first rendered category flows directly under the classification
        // header; only later categories start on a fresh page.
        let mut rendered_categories = 0usize;

        // 1. Systemic Mandatory
        if !systemic_mandatory.is_empty() {
            if rendered_categories > 0 {
                builder = builder.add_component(PageBreak::new());
            }
            rendered_categories += 1;
            builder = builder.add_component(
                SectionHeaderSplit::new(
                    i18n.t("single-report-systemic-mandatory-title"),
                    i18n.t("single-report-systemic-mandatory-intro"),
                )
                .with_eyebrow(i18n.t("single-report-systemic-mandatory-eyebrow"))
                .with_level(2),
            );
            for group in systemic_mandatory {
                builder = render_finding_technical(
                    builder,
                    group,
                    i18n,
                    report_ts,
                    evidence_seq,
                    acronyms_expanded,
                );
                builder = super::annotations::render_finding_annotations(
                    builder,
                    vm.annotations.as_ref(),
                    &group.finding.id,
                    i18n,
                );
            }
        }

        // 2. Systemic Optimization
        if !systemic_optimization.is_empty() {
            if rendered_categories > 0 {
                builder = builder.add_component(PageBreak::new());
            }
            rendered_categories += 1;
            builder = builder.add_component(
                SectionHeaderSplit::new(
                    i18n.t("single-report-systemic-optimization-title"),
                    i18n.t("single-report-systemic-optimization-intro"),
                )
                .with_eyebrow(i18n.t("single-report-systemic-optimization-eyebrow"))
                .with_level(2),
            );
            for group in systemic_optimization {
                builder = render_finding_technical(
                    builder,
                    group,
                    i18n,
                    report_ts,
                    evidence_seq,
                    acronyms_expanded,
                );
                builder = super::annotations::render_finding_annotations(
                    builder,
                    vm.annotations.as_ref(),
                    &group.finding.id,
                    i18n,
                );
            }
        }

        // 3. Local Mandatory
        if !local_mandatory.is_empty() {
            if rendered_categories > 0 {
                builder = builder.add_component(PageBreak::new());
            }
            rendered_categories += 1;
            builder = builder.add_component(
                SectionHeaderSplit::new(
                    i18n.t("single-report-local-mandatory-title"),
                    i18n.t("single-report-local-mandatory-intro"),
                )
                .with_eyebrow(i18n.t("single-report-local-mandatory-eyebrow"))
                .with_level(2),
            );
            for group in local_mandatory {
                builder = render_finding_technical(
                    builder,
                    group,
                    i18n,
                    report_ts,
                    evidence_seq,
                    acronyms_expanded,
                );
                builder = super::annotations::render_finding_annotations(
                    builder,
                    vm.annotations.as_ref(),
                    &group.finding.id,
                    i18n,
                );
            }
        }

        // 4. Local Optimization
        if !local_optimization.is_empty() {
            if rendered_categories > 0 {
                builder = builder.add_component(PageBreak::new());
            }
            rendered_categories += 1;
            builder = builder.add_component(
                SectionHeaderSplit::new(
                    i18n.t("single-report-local-optimization-title"),
                    i18n.t("single-report-local-optimization-intro"),
                )
                .with_eyebrow(i18n.t("single-report-local-optimization-eyebrow"))
                .with_level(2),
            );
            for group in local_optimization {
                builder = render_finding_technical(
                    builder,
                    group,
                    i18n,
                    report_ts,
                    evidence_seq,
                    acronyms_expanded,
                );
                builder = super::annotations::render_finding_annotations(
                    builder,
                    vm.annotations.as_ref(),
                    &group.finding.id,
                    i18n,
                );
            }
        }
        let _ = rendered_categories; // last write is intentional; silence dead-store lint
    }
    builder
}

fn render_appendix_section(
    mut builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    // Appendix — audit data, and at the technical level the full violations
    // list, conclusion of Part 2 (#246). Only render the section header when
    // there are violations to list; otherwise it promises a list that never
    // appears (#364). Below the technical level the findings live in their
    // cards and in the JSON, not in a list of their own.
    if vm.appendix.has_violations {
        let technical = vm.meta.report_level == ReportLevel::Technical;
        builder = builder.add_component(PageBreak::new()).add_component(
            SectionHeaderSplit::new(
                i18n.t(if technical {
                    "single-report-findings-list-title"
                } else {
                    "single-report-audit-data-title"
                }),
                i18n.t(if technical {
                    "single-report-findings-list-intro"
                } else {
                    "single-report-audit-data-intro"
                }),
            )
            .with_eyebrow(i18n.t("single-report-appendix-eyebrow"))
            .with_level(2),
        );

        builder = builder.add_component(build_cli_snapshot_table(vm, i18n));

        // JSON hint in appendix (#219)
        builder = builder.add_component(
            Callout::info(i18n.t("single-report-json-note"))
                .with_title(i18n.t("single-report-json-note-title")),
        );

        if vm.meta.report_level == ReportLevel::Technical {
            for v in &vm.appendix.violations {
                let mut desc = v.message.clone();
                if let Some(ref fix) = v.fix_suggestion {
                    desc.push_str(&format!("\n\nFix: {}", fix));
                }
                desc.push_str("\n\n");
                desc.push_str(&i18n.count(
                    "single-report-appendix-elements-affected",
                    v.affected_elements.len(),
                ));
                let useful_selectors: Vec<&str> = v
                    .affected_elements
                    .iter()
                    .map(|e| e.selector.as_str())
                    .filter(|s| {
                        s.contains('.')
                            || s.contains('#')
                            || s.contains('[')
                            || s.contains('>')
                            || s.contains(' ')
                    })
                    .collect();
                if !useful_selectors.is_empty() {
                    desc.push('\n');
                    desc.push_str(&i18n.t_args(
                        "single-report-appendix-selectors",
                        &[("list", useful_selectors.join(", "))],
                    ));
                }
                builder = builder.add_component(Finding::new(
                    join_label(&v.rule, &v.rule_name),
                    map_severity(&v.severity),
                    &desc,
                ));
            }
        }
    }
    builder
}

fn render_positive_signals_section(
    mut builder: renderreport::engine::ReportBuilder,
    signals: &[PositiveSignal],
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    if signals.is_empty() {
        return builder;
    }

    // A short panel follows the previous chapter under its own heading
    // instead of opening a page for a few rows.
    builder =
        builder.add_component(Section::new(i18n.t("single-report-patterns-title")).with_level(2));
    let mut rows = Vec::new();
    for signal in signals {
        let status = i18n.t(if signal.strong {
            "single-report-pattern-strong"
        } else {
            "single-report-pattern-present"
        });
        rows.push(
            ChecklistRow::new(&signal.title, format!("{}: {}", status, signal.description))
                .with_status(if signal.strong { "good" } else { "info" }),
        );
    }

    builder.add_component(
        ChecklistPanel::new(rows).with_title(i18n.t("single-report-patterns-panel-title")),
    )
}

fn render_dual_viewport_summary_section(
    mut builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    report: &AuditReport,
    is_first: bool,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    let has_scores = vm.cover.desktop_score.is_some() && vm.cover.mobile_score.is_some();
    let has_screenshot_status = report.page_screenshots.is_some()
        || matches!(
            report.screenshot_status,
            crate::audit::ScreenshotStatus::Failed(_)
        );
    if !has_scores && !has_screenshot_status {
        return builder;
    }

    if !is_first {
        builder = builder.add_component(PageBreak::new());
    }

    let en = is_english(i18n);
    if report.page_screenshots.is_some() {
        builder = builder.add_component(
            DevicePreview::new(
                super::PAGE_DESKTOP_SCREENSHOT_ASSET,
                super::PAGE_MOBILE_SCREENSHOT_ASSET,
            )
            .with_height(210.0)
            .with_alt_text(
                i18n.t_args(
                    "pdf-screenshot-alt-desktop",
                    &[("url", report.url.as_str())],
                ),
                i18n.t_args("pdf-screenshot-alt-mobile", &[("url", report.url.as_str())]),
            ),
        );
    }

    // A bordered panel here reads as its own boxed widget that then trails
    // into the blank rest of the (short) divider page — a compact strip
    // reads as part of the divider's own content instead, and names the
    // metric ("Accessibility-Score", not a bare "93/100") so it doesn't need
    // a caller to already know what dual-viewport scoring means.
    builder = builder.add_component(
        Label::new(i18n.t("single-report-dual-title"))
            .bold()
            .with_size("10.5pt"),
    );

    let capped_from = report
        .viewport_scores
        .as_ref()
        .map(|vs| vs.weighted_accessibility())
        .filter(|weighted| *weighted > vm.summary.score);
    let mut items = Vec::new();
    if let (Some(desktop), Some(mobile)) = (vm.cover.desktop_score, vm.cover.mobile_score) {
        items.push(
            MetricStripItem::new(
                i18n.t("single-report-dual-desktop"),
                format!("{desktop} / 100"),
            )
            .with_unit(score_range_label(desktop, en))
            .with_accent(design::score_color(desktop as u8)),
        );
        items.push(
            MetricStripItem::new(
                i18n.t("single-report-dual-mobile"),
                format!("{mobile} / 100"),
            )
            .with_unit(score_range_label(mobile, en))
            .with_accent(design::score_color(mobile as u8)),
        );
        // The overall value is the weighted blend after the score cap; when the
        // cap lowered it, the blend and the cap are named instead of calling
        // 44 next to 88 and 88 "weighted".
        let weighted_unit = match capped_from {
            Some(weighted) => i18n.t_args(
                "single-report-dual-weighted-capped",
                &[("weighted", i64::from(weighted))],
            ),
            None => i18n.t("single-report-dual-weighted"),
        };
        items.push(
            MetricStripItem::new(
                i18n.t("single-report-dual-overall"),
                format!("{} / 100", vm.summary.score),
            )
            .with_unit(weighted_unit)
            .with_accent(design::score_color(vm.summary.score as u8)),
        );
    }
    if !has_scores
        && matches!(
            report.screenshot_status,
            crate::audit::ScreenshotStatus::Captured
        )
    {
        items.push(
            MetricStripItem::new(
                i18n.t("single-report-preview"),
                i18n.t("single-report-preview-captured"),
            )
            .with_accent(design::tokens::SUCCESS),
        );
    }
    if !items.is_empty() {
        builder = builder.add_component(MetricStrip::new(items).compact());
    }

    if let crate::audit::ScreenshotStatus::Failed(reason) = &report.screenshot_status {
        builder = builder.add_component(Callout::warning(i18n.t_args(
            "single-report-screenshot-failed",
            &[("reason", reason.as_str())],
        )));
    }

    let occurrence_context = report
        .dual_viewport
        .as_ref()
        .map(|dual| {
            // Counted over the same violations the viewport score is computed
            // from, which include the shared page rules that run once, on the
            // mobile pass: otherwise two equal scores sit next to "1 on
            // desktop and 2 on mobile" (#902-11).
            let desktop = crate::audit::shared_page_rule_refs(
                dual.desktop.wcag_results.violations.iter(),
                dual.mobile.wcag_results.violations.iter(),
            )
            .len();
            let mobile = dual.mobile.wcag_results.violations.len();
            let combined = vm.severity.total;
            let context = i18n.t_args(
                "single-report-dual-occurrences",
                &[
                    ("desktop", desktop as i64),
                    ("mobile", mobile as i64),
                    ("combined", i64::from(combined)),
                ],
            );
            // The sentence that follows it in the explanation starts after
            // this space.
            format!("{context} ")
        })
        .unwrap_or_default();
    let cap_note = capped_from
        .map(|weighted| {
            format!(
                "{} ",
                i18n.t_args(
                    "single-report-dual-cap-note",
                    &[
                        ("weighted", i64::from(weighted)),
                        ("score", i64::from(vm.summary.score)),
                    ],
                )
            )
        })
        .unwrap_or_default();
    let explanation = i18n.t_args(
        "single-report-dual-explanation",
        &[
            ("occurrence_context", occurrence_context),
            ("cap_note", cap_note),
        ],
    );

    builder.add_component(
        Label::new(explanation)
            .with_size("9pt")
            .with_color(design::tokens::MUTED),
    )
}

fn score_range_label(score: u32, en: bool) -> &'static str {
    crate::registry::SCORE_RANGE.label(score as f32, en)
}

pub(super) fn render_module_sections(
    mut builder: renderreport::engine::ReportBuilder,
    vm: &ReportViewModel,
    report: &AuditReport,
    i18n: &I18n,
) -> renderreport::engine::ReportBuilder {
    let mut is_first = true;
    let has_dual_viewport_scores =
        vm.cover.desktop_score.is_some() && vm.cover.mobile_score.is_some();
    let has_screenshot_status = report.page_screenshots.is_some()
        || matches!(
            report.screenshot_status,
            crate::audit::ScreenshotStatus::Failed(_)
        );
    if has_dual_viewport_scores || has_screenshot_status {
        builder = render_dual_viewport_summary_section(builder, vm, report, is_first, i18n);
        is_first = false;
    }
    if let Some(ref sx) = vm.module_details.search_experience {
        builder = render_search_experience(builder, sx, is_first, i18n);
        is_first = false;
    }

    for module in active_report_modules(report) {
        let key = module.module_key();
        let (next_builder, rendered) =
            render_active_module_section(builder, key, vm, report, is_first, i18n);
        builder = next_builder;
        if rendered {
            is_first = false;
        }
    }

    builder
}

fn render_active_module_section(
    mut builder: renderreport::engine::ReportBuilder,
    module_key: &str,
    vm: &ReportViewModel,
    report: &AuditReport,
    is_first: bool,
    i18n: &I18n,
) -> (renderreport::engine::ReportBuilder, bool) {
    match module_key {
        "performance" => {
            if let Some(ref perf) = vm.module_details.performance {
                builder = render_performance(builder, perf, is_first, i18n);
                if !report.experience.budget_violations.is_empty() {
                    builder = render_budget_violations(
                        builder,
                        &report.experience.budget_violations,
                        i18n,
                    );
                }
                return (builder, true);
            }
        }
        "seo" => {
            if let Some(ref seo) = vm.module_details.seo {
                return (render_seo(builder, seo, is_first, i18n), true);
            }
        }
        "security" => {
            if let Some(ref sec) = vm.module_details.security {
                return (render_security(builder, sec, is_first, i18n), true);
            }
        }
        "html_conform" => {
            if let Some(ref hc) = vm.module_details.html_conform {
                return (render_html_conform(builder, hc, is_first, i18n), true);
            }
        }
        "mobile" => {
            if let Some(ref mobile) = vm.module_details.mobile {
                return (render_mobile(builder, mobile, is_first, i18n), true);
            }
        }
        "privacy" => {
            if let Some(ref p) = vm.module_details.privacy {
                return (render_privacy(builder, p, is_first, i18n), true);
            }
        }
        "best_practices" => {
            if let Some(ref bp) = vm.module_details.best_practices {
                return (render_best_practices(builder, bp, is_first, i18n), true);
            }
        }
        "tech_stack" => {
            // Nothing detected: no chapter — a page for
            // "nothing to report". The JSON keeps the module.
            if let Some(ts) = vm
                .module_details
                .tech_stack
                .as_ref()
                .filter(|ts| !ts.detected.is_empty())
            {
                return (render_tech_stack(builder, ts, is_first, i18n), true);
            }
        }
        "patterns" if !vm.positive_signals.is_empty() => {
            return (
                render_positive_signals_section(builder, &vm.positive_signals, i18n),
                true,
            );
        }
        _ => {}
    }

    (builder, false)
}

#[cfg(test)]
mod grouped_rows_tests {
    use super::*;

    /// #952: the same manual-check hint is shown once, with a count.
    #[test]
    fn repeated_manual_checks_collapse_into_one_counted_row() {
        let entry = |label: &str, text: &str| (label.to_string(), text.to_string());
        let rows = grouped_checklist_rows(
            vec![
                entry("2.1.2 · Manuelle Prüfung", "A"),
                entry("1.4.3 · Manuelle Prüfung", "B"),
                entry("1.4.3 · Manuelle Prüfung", "B"),
                entry("1.4.3 · Manuelle Prüfung", "B"),
                entry("1.4.3 · Manuelle Prüfung", "C"),
            ],
            20,
        );
        let labels: Vec<_> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "2.1.2 · Manuelle Prüfung",
                "1.4.3 · Manuelle Prüfung · 3\u{d7}",
                "1.4.3 · Manuelle Prüfung"
            ]
        );
    }
}

#[cfg(test)]
mod top_measure_tests {
    use super::*;

    fn measure(module: &str, title: &str, detail: &str) -> TopMeasure {
        TopMeasure {
            module: module.to_string(),
            title: title.to_string(),
            detail: detail.to_string(),
            from_findings: false,
            finding: None,
        }
    }

    /// Only accessibility groups may carry the accessibility label in the
    /// key-measures list; security, SEO and HTML conformance enter under
    /// their own module name.
    #[test]
    fn only_accessibility_rules_are_labelled_accessibility() {
        for id in [
            "contrast/text-insufficient",
            "html-content-model",
            "a11y_journey.link_text_duplicate",
        ] {
            assert!(is_accessibility_rule(id), "{id}");
        }
        for id in [
            "html_conform.schema.html5",
            "security.headers.unsafe_inline_script",
            "seo.page_health.excessive_dom",
            "mobile.small_targets",
            "ux.heading_skips",
        ] {
            assert!(!is_accessibility_rule(id), "{id}");
        }
    }

    fn candidate(module: &str, severity: u8, optional: u8, reach: usize) -> Candidate {
        Candidate {
            severity,
            optional,
            reach,
            leverage: 0.0,
            measure: measure(module, "", ""),
            extra: 0,
        }
    }

    fn order(candidates: Vec<Candidate>) -> Vec<String> {
        rank_measures(candidates)
            .into_iter()
            .map(|(m, _)| m.module)
            .collect()
    }

    /// #1133: a Low accessibility hint sat at position 2 ahead of missing
    /// CSP and HSTS because the accessibility findings were taken first.
    #[test]
    fn a_low_hint_never_outranks_a_high_finding_of_another_module() {
        let ranked = order(vec![
            candidate("a11y-low-hint", 3, 1, 40),
            candidate("a11y-high", 1, 0, 2),
            candidate("security-csp", 1, 1, 1),
            candidate("security-hsts", 1, 1, 1),
        ]);
        assert_eq!(
            ranked,
            [
                "a11y-high",
                "security-csp",
                "security-hsts",
                "a11y-low-hint"
            ]
        );
    }

    #[test]
    fn at_equal_severity_a_wcag_obligation_comes_before_other_modules() {
        let ranked = order(vec![
            candidate("seo", 2, 1, 50),
            candidate("a11y-aa", 2, 0, 1),
        ]);
        assert_eq!(ranked, ["a11y-aa", "seo"]);
    }

    #[test]
    fn reach_breaks_a_tie_and_only_five_measures_are_kept() {
        let mut candidates: Vec<Candidate> = (1..=7)
            .map(|reach| candidate(&format!("m{reach}"), 2, 1, reach))
            .collect();
        candidates.push(candidate("critical", 0, 1, 1));
        let ranked = order(candidates);
        assert_eq!(ranked, ["critical", "m7", "m6", "m5", "m4"]);
    }

    #[test]
    fn collapsed_measure_reports_how_many_it_stands_for() {
        let rendered =
            measure("Sicherheit", "Content-Security-Policy", "unsafe-inline").render(1, 2, false);
        assert_eq!(
            rendered,
            "1. Sicherheit — Content-Security-Policy (+2 weitere gleicher Art)"
        );
    }

    #[test]
    fn single_measure_has_no_collapse_suffix() {
        let rendered =
            measure("Security", "Content-Security-Policy", "unsafe-inline").render(3, 0, true);
        assert_eq!(rendered, "3. Security — Content-Security-Policy");
    }

    /// Performance and technical-SEO measures carry no separate title; the
    /// recommendation is the whole text and must not gain a stray colon.
    #[test]
    fn titleless_measure_renders_without_separator() {
        let rendered = measure("Performance", "", "DOM-Struktur verschlanken.").render(2, 0, false);
        assert_eq!(rendered, "2. Performance — DOM-Struktur verschlanken.");
    }
}

#[cfg(test)]
pub(super) mod risk_and_strength_tests {
    use super::*;

    use crate::audit::management_risk::ManagementRiskKind;

    fn rows(kinds: &[ManagementRiskKind], en: bool) -> Vec<DimensionRow> {
        kinds
            .iter()
            .map(|kind| DimensionRow {
                label: kind.dimension(en),
                description: kind.rationale(en),
                status: kind.tier().status(),
            })
            .collect()
    }

    /// #576 acceptance scenario 1, carried over to the shared risk
    /// dimensions: a mixed report must keep genuinely good
    /// dimensions out of the risks bucket. The cited bug was a positive SEO
    /// line ("Sehr gute Auffindbarkeit …") rendered under "Wichtigste Risiken".
    #[test]
    fn mixed_report_buckets_bad_dimensions_as_risks_and_good_ones_as_strengths() {
        let kinds = [
            ManagementRiskKind::Legal {
                legal_flags: 2,
                severe_legal_flags: 2,
                critical: 2,
                high: 1,
                blocking_issues: 0,
                keyboard_blocking: 0,
            },
            ManagementRiskKind::Conversion {
                accessibility: 45,
                performance: Some(95),
                mobile: Some(95),
                blocking_issues: 0,
                keyboard_blocking: 0,
            },
            ManagementRiskKind::Project {
                count: 0,
                severe_wide: 0,
                pages: None,
            },
            ManagementRiskKind::PerformanceMobile {
                performance: Some(95),
                mobile: Some(95),
                high_findings: 0,
            },
        ];
        let dimensions = rows(&kinds, false);

        let risks: Vec<&DimensionRow> = dimensions.iter().filter(|d| d.status != "good").collect();
        let strengths: Vec<&DimensionRow> =
            dimensions.iter().filter(|d| d.status == "good").collect();

        assert_eq!(risks.len(), 2, "legal and conversion should be risks");
        assert!(
            risks.iter().all(|d| d.label
                != ManagementRiskKind::Project {
                    count: 0,
                    severe_wide: 0,
                    pages: None
                }
                .dimension(false)),
            "a good dimension must never appear in the risks bucket",
        );
        assert_eq!(
            strengths.len(),
            2,
            "project and performance/mobile should be strengths",
        );
    }

    /// #576 acceptance scenario 2: a report where nothing is a risk must be
    /// reachable — every dimension needs a reachable "good" branch, otherwise
    /// the zero-risk empty state could never render.
    #[test]
    fn clean_report_puts_every_dimension_in_strengths() {
        let kinds = [
            ManagementRiskKind::Legal {
                legal_flags: 0,
                severe_legal_flags: 0,
                critical: 0,
                high: 0,
                blocking_issues: 0,
                keyboard_blocking: 0,
            },
            ManagementRiskKind::AssistiveTechnology {
                critical: 0,
                high: 0,
                blocking_issues: 0,
                keyboard_blocking: 0,
                captcha_count: 0,
            },
            ManagementRiskKind::Conversion {
                accessibility: 95,
                performance: Some(95),
                mobile: Some(95),
                blocking_issues: 0,
                keyboard_blocking: 0,
            },
            ManagementRiskKind::PerformanceMobile {
                performance: Some(95),
                mobile: Some(95),
                high_findings: 0,
            },
            ManagementRiskKind::Trust {
                accessibility: 95,
                critical: 0,
                high: 0,
            },
            ManagementRiskKind::Project {
                count: 0,
                severe_wide: 0,
                pages: None,
            },
        ];
        let dimensions = rows(&kinds, false);
        assert!(
            dimensions.iter().all(|d| d.status == "good"),
            "all dimensions should be good, got: {:?}",
            dimensions
                .iter()
                .map(|d| (&d.label, d.status))
                .collect::<Vec<_>>(),
        );
    }

    /// Ordering: "bad" sorts before "warn", stably within each group.
    #[test]
    fn risks_partition_sorts_bad_before_warn_stably() {
        let kinds = [
            ManagementRiskKind::Legal {
                legal_flags: 1,
                severe_legal_flags: 1,
                critical: 0,
                high: 0,
                blocking_issues: 0,
                keyboard_blocking: 0,
            },
            ManagementRiskKind::AssistiveTechnology {
                critical: 0,
                high: 1,
                blocking_issues: 0,
                keyboard_blocking: 0,
                captcha_count: 0,
            },
            ManagementRiskKind::Seo {
                score: Some(50),
                findings: 2,
            },
            ManagementRiskKind::PerformanceMobile {
                performance: Some(70),
                mobile: Some(95),
                high_findings: 0,
            },
        ];
        let (mut risks, _strengths): (Vec<DimensionRow>, Vec<DimensionRow>) = rows(&kinds, true)
            .into_iter()
            .partition(|d| d.status != "good");
        risks.sort_by_key(|d| if d.status == "bad" { 0u8 } else { 1u8 });

        let statuses: Vec<&str> = risks.iter().map(|d| d.status).collect();
        assert_eq!(statuses, vec!["bad", "bad", "warn", "warn"]);
        // Stable within "bad": Legal came before SEO in the input order.
        assert_eq!(risks[0].label, "Legal / BFSG-EAA");
        assert_eq!(risks[1].label, "SEO / visibility");
    }

    /// #952-2: one open 1.4.3 finding of relevance Medium is ONE legal flag on
    /// every surface that shows a count (`risk.legal_flags`, the management
    /// card, the screen-reader callout and finding rows), whatever its
    /// severity. What a flag causes (verdict, risk score and level, card tier)
    /// reads only the High/Critical ones, and the number the verdict reason
    /// names is the number the card prints.
    #[test]
    fn legal_flag_count_is_one_everywhere_and_only_severe_ones_have_consequences() {
        use crate::audit::baseline::{BaselineFinding, PageBaseline};
        use crate::audit::management_risk::RiskTier;
        use crate::audit::normalized::RiskLevel;
        use crate::audit::verdict::{Verdict, VerdictReasonKind};

        let report = |severity: crate::wcag::Severity, baseline: Option<PageBaseline>| {
            let mut results = crate::wcag::WcagResults::new();
            results.add_violation(
                crate::wcag::Violation::new(
                    "1.4.3",
                    "Contrast (Minimum)",
                    crate::model::WcagLevel::AA,
                    severity,
                    "low contrast",
                    "node-p",
                )
                .with_selector("p.x")
                .with_rule_id("contrast/text-insufficient"),
            );
            let mut report = AuditReport::new(
                "https://example.com".into(),
                crate::model::WcagLevel::AA,
                results,
                100,
            );
            if let Some(baseline) = baseline {
                report.run_context.baseline = Some(baseline);
                report.run_context.decision_profile.set_baseline_digest("d");
            }
            report
        };
        let card = |normalized: &crate::audit::normalized::NormalizedReport| {
            match crate::audit::management_risk::build_management_risk_kinds(std::slice::from_ref(
                normalized,
            ))
            .into_iter()
            .next()
            .unwrap()
            {
                kind @ ManagementRiskKind::Legal { .. } => {
                    let ManagementRiskKind::Legal { legal_flags, .. } = kind else {
                        unreachable!()
                    };
                    (legal_flags, kind.tier())
                }
                other => panic!("first dimension is not the legal one: {other:?}"),
            }
        };
        let callout = |ctx: &crate::audit::normalized::AuditContext<'_>| {
            let vm = crate::output::builder::build_view_model(ctx, &ReportConfig::default());
            crate::output::pdf::detail_modules::bfsg_relevant_wcag_findings(
                &vm.findings.all_findings,
            )
        };
        let legal_reason = |n: &crate::audit::normalized::NormalizedReport| {
            n.decision.reason_kinds.iter().find_map(|k| match k {
                VerdictReasonKind::LegalFlags(count) => Some(*count),
                _ => None,
            })
        };

        // Medium severity, relevance medium: counted and shown, no consequence.
        let medium = report(crate::wcag::Severity::Medium, None);
        let ctx = crate::audit::normalized::normalize(&medium);
        let n = &ctx.normalized;
        assert_eq!(n.findings.len(), 1);
        assert_eq!(n.findings[0].bfsg_relevance, "medium");
        assert_eq!(n.risk.legal_flags, 1);
        assert_eq!(n.risk.severe_legal_flags, 0);
        assert_eq!(card(n), (1, RiskTier::Medium));
        assert_eq!(callout(&ctx), 1);
        assert_eq!(legal_reason(n), None);
        assert_ne!(n.decision.verdict, Verdict::Fail);
        assert_eq!(n.risk.level, RiskLevel::Low);
        assert_eq!(n.risk.score, 0);

        // High severity: the same count, and now the verdict fails on it with
        // the number the card prints.
        let high = report(crate::wcag::Severity::High, None);
        let ctx = crate::audit::normalized::normalize(&high);
        let n = &ctx.normalized;
        assert_eq!(n.risk.legal_flags, 1);
        assert_eq!(n.risk.severe_legal_flags, 1);
        assert_eq!(card(n), (1, RiskTier::High));
        assert_eq!(callout(&ctx), 1);
        assert_eq!(n.decision.verdict, Verdict::Fail);
        assert_eq!(legal_reason(n), Some(1));
        assert_eq!(n.decision.reasons, ["legal_flags: 1"]);
        assert_eq!(n.risk.level, RiskLevel::Medium);
        // 20 for the flag, 3 for the High occurrence.
        assert_eq!(n.risk.score, 23);

        // Baselined: the finding is known, so the gate has none and the
        // verdict is not failed by it; the measured counts stay as the
        // baseline contract says (a gating filter, not a suppression).
        let id = n.findings[0].id.clone();
        let baseline = PageBaseline {
            listed: true,
            findings: vec![BaselineFinding {
                id,
                rule: "contrast/text-insufficient".into(),
                patterns: None,
                occurrences: None,
            }],
            counts_recorded: false,
        };
        let known = report(crate::wcag::Severity::High, Some(baseline));
        let ctx = crate::audit::normalized::normalize(&known);
        let n = &ctx.normalized;
        assert!(n.findings[0].known);
        let gate = &n.baseline.as_ref().unwrap().gate;
        assert_eq!((gate.legal_flags, gate.severe_legal_flags), (0, 0));
        assert_eq!(legal_reason(n), None);
        assert_ne!(n.decision.verdict, Verdict::Fail);
        assert_eq!(n.risk.legal_flags, 1);
    }

    pub(in crate::output::pdf) fn test_report_view_model() -> ReportViewModel {
        let mut results = crate::wcag::WcagResults::new();
        results.nodes_checked = 50;
        results.passes = 10;
        results.add_violation(
            crate::wcag::Violation::new(
                "1.1.1",
                "Non-text Content",
                crate::model::WcagLevel::A,
                crate::wcag::Severity::High,
                "Image missing alt",
                "node-img",
            )
            .with_selector("img.hero")
            .with_html_snippet("<img class=\"hero\">")
            .with_fix("Add alt"),
        );
        let report = AuditReport::new(
            "https://example.com".into(),
            crate::model::WcagLevel::AA,
            results,
            100,
        );
        let normalized = crate::audit::normalized::normalize(&report);
        let config = ReportConfig::default();
        crate::output::builder::build_view_model(&normalized, &config)
    }

    #[test]
    fn appendix_table_does_not_duplicate_interpretation_when_card_context_matches() {
        // Search
        // Experience's dashboard card falls back to `card_context ==
        // interpretation` when it has no distinct short blurb (no derived
        // warning) — the appendix row must then print the sentence once,
        // not as "score / 100 — sentence. sentence".
        let mut vm = test_report_view_model();
        vm.modules.dashboard = vec![crate::output::report_model::ModuleScore {
            name: "Technische Auffindbarkeit und Inhaltsstruktur".into(),
            score: 56,
            measurement_type: "composite".into(),
            interpretation:
                "Eingeschränkte technische Auffindbarkeit und Inhaltsstruktur: Die Seite ist nicht ausreichend strukturiert."
                    .into(),
            card_context:
                "Eingeschränkte technische Auffindbarkeit und Inhaltsstruktur: Die Seite ist nicht ausreichend strukturiert."
                    .into(),
            score_context: String::new(),
            key_lever: String::new(),
            good_threshold: 75,
            warn_threshold: 50,
        }];
        let i18n = I18n::new("de").unwrap();

        let table = build_cli_snapshot_table(&vm, &i18n);
        let row = table
            .rows
            .iter()
            .find(|r| {
                r.get(1).and_then(|v| v.as_str())
                    == Some("Technische Auffindbarkeit und Inhaltsstruktur")
            })
            .expect("search experience row must be present");
        let value = row[2].as_str().unwrap();

        assert_eq!(
            value
                .matches("Eingeschränkte technische Auffindbarkeit und Inhaltsstruktur")
                .count(),
            1,
            "interpretation sentence must appear exactly once, got: {value}"
        );
    }

    #[test]
    fn part_divider_part_1_and_2_do_not_have_trailing_break() {
        let i18n = I18n::new("de").unwrap();
        let b1 = renderreport::engine::ReportBuilder::new("single");
        let r1 = render_part_divider(b1, 1, "T1", "I1", "Z1", "B1", &i18n).build();
        assert_eq!(r1.components.len(), 3);

        let b2 = renderreport::engine::ReportBuilder::new("single");
        let r2 = render_part_divider(b2, 2, "T2", "I2", "Z2", "B2", &i18n).build();
        assert_eq!(r2.components.len(), 4);
    }

    #[test]
    fn part_divider_part_3_is_a_rule_not_a_page_of_its_own() {
        let i18n = I18n::new("de").unwrap();
        let b3 = renderreport::engine::ReportBuilder::new("single");
        let r3 = render_part_divider(b3, 3, "T3", "I3", "Z3", "B3", &i18n).build();
        // Page break, number, header, audience, rule: no break after the rule.
        assert_eq!(r3.components.len(), 5);
        let json = serde_json::to_string(&r3.components).unwrap();
        assert!(json.contains("TECHNISCHER ANHANG"));
        assert!(json.contains("divider"));
    }

    #[test]
    fn part_divider_part_3_english_eyebrow() {
        let i18n = I18n::new("en").unwrap();
        let b3 = renderreport::engine::ReportBuilder::new("single");
        let r3 = render_part_divider(b3, 3, "T3", "I3", "Z3", "B3", &i18n).build();
        let json = serde_json::to_string(&r3.components).unwrap();
        assert!(json.contains("TECHNICAL APPENDIX"));
    }
}

/// #902 item 10: the management page prints the same component numbers as the
/// JSON, and they add up to the headline accessibility score.
#[cfg(test)]
mod one_score_axis_tests {
    use super::*;
    use crate::audit::normalized::normalize;
    use crate::audit::AuditReport;
    use crate::model::WcagLevel;
    use crate::output::builder::build_view_model;
    use crate::wcag::{Severity, Violation, WcagResults};

    #[test]
    fn pdf_prints_the_json_lost_points_and_the_headline_they_add_up_to() {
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
        let json = serde_json::to_value(
            crate::output::json::UnifiedReport::single_from_normalized(&normalized.normalized),
        )
        .unwrap();
        let headline = json["summary"]["accessibility_score"].as_u64().unwrap();
        let components = json["summary"]["accessibility_score_breakdown"]
            .as_array()
            .unwrap();
        let lost_total: u64 = components
            .iter()
            .map(|c| c["estimated_lost_points"].as_u64().unwrap())
            .sum();
        assert_eq!(100 - lost_total, headline);

        for lang in ["en", "de"] {
            let en = lang == "en";
            let vm = build_view_model(
                &normalized,
                &crate::output::report_model::ReportConfig {
                    locale: lang.to_string(),
                    ..Default::default()
                },
            );
            let i18n = I18n::new(lang).unwrap();
            let text = serde_json::to_string(
                &render_management_page(
                    renderreport::engine::ReportBuilder::new("single"),
                    &vm,
                    &i18n,
                )
                .build()
                .components,
            )
            .unwrap();
            assert!(
                text.contains(&format!("100 − {lost_total} = {headline}")),
                "{lang}: the callout states the arithmetic"
            );
            for c in components {
                let lost = c["estimated_lost_points"].as_u64().unwrap();
                let area =
                    crate::taxonomy::ScoreArea::from_label(c["area"].as_str().unwrap()).unwrap();
                let label = area.localized_label(en);
                if lost > 0 {
                    assert!(
                        text.contains(&format!("{label} −{lost}")),
                        "{lang}: {label} −{lost} missing from the PDF text"
                    );
                } else {
                    assert!(
                        !text.contains(&format!("{label} −")),
                        "{lang}: {label} lost nothing"
                    );
                }
            }
        }
    }
}
