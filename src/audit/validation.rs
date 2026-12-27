//! Format-independent contracts for data handed to report consumers.

use std::collections::HashSet;
use std::fmt;

use serde::Serialize;

use super::{AccessibilityScorer, AuditQualityStatus, ExecutionStatus};

pub(crate) struct CaptureGaps {
    pub stability_fallbacks: usize,
    pub uninspected_frames: usize,
    /// Audited frames whose DOM did not catch up with their AX tree (#1180).
    pub unsettled_frames: usize,
    pub exhausted_stability_budgets: usize,
}

/// Intentional exclusions and invisible frames are outside the measured
/// scope. A visible frame that could not be inspected is a coverage gap.
pub(crate) fn capture_gaps(execution: &super::AuditExecution) -> CaptureGaps {
    use super::frames::FrameSkipReason;
    use crate::interaction::stability::StabilityStatus;
    CaptureGaps {
        stability_fallbacks: execution
            .navigation
            .stability
            .iter()
            .filter(|s| s.status == StabilityStatus::Fallback)
            .count(),
        exhausted_stability_budgets: execution
            .navigation
            .stability
            .iter()
            .filter(|s| s.status == StabilityStatus::BudgetExhausted)
            .count(),
        uninspected_frames: execution
            .frames
            .iter()
            .flat_map(|frames| &frames.skipped)
            .filter(|frame| {
                !matches!(
                    frame.reason,
                    Some(FrameSkipReason::Hidden | FrameSkipReason::Excluded)
                )
            })
            .count(),
        unsettled_frames: execution
            .frames
            .iter()
            .flat_map(|frames| &frames.audited)
            .filter(|frame| frame.gap.is_some())
            .count(),
    }
}
use super::{AuditContext, AuditReport, BatchReport, NormalizedReport};

/// Every machine-readable code a [`ContractViolation`] can carry (#778).
/// Consumers match on these strings; `docs/OUTPUT_CONTRACT.md` explains
/// them. The test below keeps the list and the checks in step.
pub const CONTRACT_CODES: &[&str] = &[
    "accessibility_module",
    "audit_quality",
    "average_score",
    "baseline",
    "batch_aggregation",
    "browser_provenance",
    "cause_charged_twice",
    "collection_gap_completed",
    "collection_gap_scored",
    "collection_state_unexplained",
    "collector_unknown",
    "decision",
    "decision_contract",
    "decision_profile",
    "execution_completeness",
    "failed_rule_checks",
    "finding_identity",
    "finding_inventory",
    "finding_occurrences",
    "frame_rule_outcome_above_level",
    "frame_rule_outcome_duplicate",
    "frame_rule_outcome_missing",
    "frame_rule_outcome_unexpected",
    "gate_score_cap",
    "grade",
    "measurement_profile_accept_language",
    "measurement_profile_journeys",
    "measurement_profile_read_only",
    "module_grade",
    "module_identity",
    "module_weight",
    "occurrence_counts",
    "passed",
    "quality_qualification",
    "requested_execution",
    "requested_rule_outcome",
    "requested_subcheck_outcome",
    "rule_findings_preserved",
    "rule_outcome_above_level",
    "rule_outcome_duplicate",
    "rule_outcome_filtered",
    "sample_strata",
    "score_method",
    "score_range",
    "semantic_score_cap",
    "severity_counts",
    "site_quality_score",
    "total_urls",
    "viewport_score",
    "weighted_measurement",
];

#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
pub struct ContractViolation {
    pub code: &'static str,
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
pub struct ReportContractError {
    pub violations: Vec<ContractViolation>,
}

impl fmt::Display for ReportContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, violation) in self.violations.iter().enumerate() {
            if i > 0 {
                write!(f, "; ")?;
            }
            write!(
                f,
                "{} at {}: {}",
                violation.code, violation.path, violation.message
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for ReportContractError {}

impl From<ReportContractError> for crate::error::AuditError {
    fn from(error: ReportContractError) -> Self {
        Self::ReportGenerationFailed {
            reason: format!("Audit contract violation: {error}"),
        }
    }
}

impl NormalizedReport {
    /// Check domain facts before choosing an output format. A qualified,
    /// partial audit is valid data; contradictory claims are not.
    pub fn validate(&self) -> Result<(), ReportContractError> {
        self.validate_with(false)
    }

    /// The check the pipeline runs inside `audit_page`, before the opt-in
    /// extra-reload checks (third-party isolation, SSR gap) have recorded:
    /// their outcomes cannot exist yet, so `requested_subcheck_outcome` waits
    /// for the validation after them (#778).
    pub(crate) fn validate_before_extra_checks(&self) -> Result<(), ReportContractError> {
        self.validate_with(true)
    }

    fn validate_with(&self, extra_checks_pending: bool) -> Result<(), ReportContractError> {
        let mut violations = Vec::new();
        let mut check = |valid: bool, code, path: String, message: String| {
            if !valid {
                violations.push(ContractViolation {
                    code,
                    path,
                    message,
                });
            }
        };
        check(
            self.score <= 100 && self.site_quality_score <= 100,
            "score_range",
            "scores".into(),
            "scores must be between 0 and 100".into(),
        );
        check(
            self.grade == AccessibilityScorer::calculate_grade(self.score as f32),
            "grade",
            "grade".into(),
            "grade must describe the accessibility score".into(),
        );
        if let Some(viewports) = &self.viewport_scores {
            // Caps only lower the weighted viewport value, never raise it.
            check(
                self.score <= viewports.weighted_accessibility(),
                "viewport_score",
                "score".into(),
                "score must not exceed the 70/30 mobile/desktop accessibility value".into(),
            );
        }
        let mut finding_counts = [0usize; 5];
        let mut occurrence_counts = [0usize; 5];
        for finding in self.findings.iter().filter(|f| f.category() == "wcag") {
            let index = match finding.severity {
                crate::taxonomy::Severity::Critical => 0,
                crate::taxonomy::Severity::High => 1,
                crate::taxonomy::Severity::Medium => 2,
                crate::taxonomy::Severity::Low => 3,
            };
            finding_counts[index] += 1;
            finding_counts[4] += 1;
            occurrence_counts[index] =
                occurrence_counts[index].saturating_add(finding.occurrence_count);
            occurrence_counts[4] = occurrence_counts[4].saturating_add(finding.occurrence_count);
        }
        let c = &self.severity_counts;
        check(
            [c.critical, c.high, c.medium, c.low, c.total] == finding_counts,
            "severity_counts",
            "severity_counts".into(),
            "counts must match WCAG finding groups".into(),
        );
        let c = &self.occurrence_counts;
        check(
            [c.critical, c.high, c.medium, c.low, c.total] == occurrence_counts,
            "occurrence_counts",
            "occurrence_counts".into(),
            "counts must match WCAG occurrences".into(),
        );
        // The scorer counts the urgent occurrences, not every occurrence of a
        // finding whose highest severity is urgent: one High next to four
        // Medium of the same rule is one. Where a finding does not carry the
        // count, at least the occurrence that set its severity is urgent.
        let urgent = |level_a_only: bool| {
            self.findings
                .iter()
                .filter(|f| {
                    f.category() == "wcag"
                        && (!level_a_only || f.wcag_level == "A")
                        && matches!(
                            f.severity,
                            crate::taxonomy::Severity::Critical | crate::taxonomy::Severity::High
                        )
                })
                .map(|f| f.urgent_occurrences.unwrap_or(1))
                .fold(0usize, usize::saturating_add)
        };
        let limit = super::scoring::semantic_cap(occurrence_counts[0], urgent(false), urgent(true));
        check(
            self.score as f32 <= limit,
            "semantic_score_cap",
            "score".into(),
            format!("retained findings bound accessibility at {limit}"),
        );

        let mut names = HashSet::new();
        let mut weighted = 0u64;
        let mut weight = 0u64;
        for module in &self.module_scores {
            let path = format!("module_scores[{}]", module.name);
            check(
                names.insert(module.name.as_str()),
                "module_identity",
                path.clone(),
                "module scores must be unique".into(),
            );
            check(
                module.score <= 100,
                "score_range",
                path.clone(),
                "module score must be between 0 and 100".into(),
            );
            let expected = if module.contributes_to_site_quality_score {
                crate::taxonomy::module_weight(&module.name)
            } else {
                0
            };
            check(
                module.weight_pct == expected
                    && (!module.contributes_to_site_quality_score || expected > 0),
                "module_weight",
                path.clone(),
                "weight must match the canonical contributing-module policy".into(),
            );
            check(
                !module.contributes_to_site_quality_score || module.measurement_type == "measured",
                "weighted_measurement",
                path.clone(),
                "only measured modules may contribute to the site-quality score".into(),
            );
            check(
                module.grade.as_deref()
                    == module
                        .contributes_to_site_quality_score
                        .then(|| AccessibilityScorer::calculate_grade(module.score as f32)),
                "module_grade",
                path,
                "an unweighted indicator must not carry a letter grade".into(),
            );
            if module.name == "Accessibility" {
                check(
                    module.score == self.score && module.contributes_to_site_quality_score,
                    "accessibility_module",
                    "module_scores[Accessibility]".into(),
                    "accessibility module must match the primary score".into(),
                );
            }
            if module.contributes_to_site_quality_score {
                weighted =
                    weighted.saturating_add(u64::from(module.score) * u64::from(module.weight_pct));
                weight = weight.saturating_add(u64::from(module.weight_pct));
            }
        }
        check(
            names.contains("Accessibility"),
            "accessibility_module",
            "module_scores".into(),
            "primary accessibility module is required".into(),
        );
        check(
            self.score_calculation_method == "module_weighted",
            "score_method",
            "score_calculation_method".into(),
            "legacy score methods require explicit migration before presentation".into(),
        );
        if weight > 0 {
            let expected = (weighted as f64 / weight as f64).round() as u32;
            check(
                self.site_quality_score == expected,
                "site_quality_score",
                "site_quality_score".into(),
                format!(
                    "published module weights reconstruct {expected}, not {}",
                    self.site_quality_score
                ),
            );
        }
        for requested in &self.execution.scope.requested_modules {
            let matching: Vec<_> = self
                .execution
                .module_runs
                .iter()
                .filter(|run| &run.module == requested)
                .collect();
            check(
                matching.len() == 1 && matching[0].status != ExecutionStatus::NotRequested,
                "requested_execution",
                format!("execution.module_runs[{requested}]"),
                "each requested module needs exactly one explicit execution outcome".into(),
            );
        }
        // The measurement profile and the requested interaction depth tell
        // one story: a read-only profile lists no state-changing journey, and
        // a run that lists one says so (#787).
        let profile = &self.execution.scope.measurement_profile;
        if profile.version > 0 {
            check(
                profile.read_only == profile.state_changing_journeys.is_empty(),
                "measurement_profile_read_only",
                "execution.scope.measurement_profile".into(),
                "read_only must match the listed state-changing journeys".into(),
            );
            let expected = crate::model::InteractiveMode::from_scope_name(
                &self.execution.scope.interactive_mode,
            )
            .map(|mode| {
                crate::a11y_journey::state_changing_journeys(
                    mode,
                    !profile.state_changing_journeys.is_empty(),
                )
            });
            if let Some(expected) = expected {
                // The add-to-cart and quantity-stepper journeys belong to the
                // experimental commerce indicator (#916) and are listed only
                // when it ran; the other state-changing journeys always are.
                let without_commerce: Vec<&str> = expected
                    .iter()
                    .copied()
                    .filter(|id| !matches!(*id, "add_to_cart" | "quantity_stepper"))
                    .collect();
                check(
                    profile.state_changing_journeys == expected
                        || profile.state_changing_journeys == without_commerce,
                    "measurement_profile_journeys",
                    "execution.scope.measurement_profile".into(),
                    format!(
                        "interactive mode `{}` permits {expected:?} (commerce journeys only with the experimental commerce indicator)",
                        self.execution.scope.interactive_mode
                    ),
                );
            }
        }
        // From profile version 4 on a measurement names the languages the
        // browser was launched with (#1110).
        if profile.version >= 4 {
            let problem = match profile.accept_language.as_deref() {
                None => Some("a measurement names the languages its browser sends".to_string()),
                Some(languages) => crate::browser::validate_accept_language(languages).err(),
            };
            check(
                problem.is_none(),
                "measurement_profile_accept_language",
                "execution.scope.measurement_profile.accept_language".into(),
                problem.unwrap_or_default(),
            );
        }
        // From profile version 3 on a live measurement names the browser
        // that took it, and the record agrees with itself, the platform
        // contract and the execution environment (#787).
        if profile.version >= 3 {
            match &profile.browser {
                None => check(
                    false,
                    "browser_provenance",
                    "execution.scope.measurement_profile.browser".into(),
                    "a measurement names the browser that took it".into(),
                ),
                Some(browser) => {
                    for problem in browser.inconsistencies() {
                        check(
                            false,
                            "browser_provenance",
                            "execution.scope.measurement_profile.browser".into(),
                            problem,
                        );
                    }
                    let environment = &self.execution.environment;
                    check(
                        environment.headless == browser.headless_mode.is_headless(),
                        "browser_provenance",
                        "execution.environment.headless".into(),
                        "the execution environment and the browser provenance disagree on headless mode"
                            .into(),
                    );
                    check(
                        environment.browser_version.is_none()
                            || environment.browser_version == browser.version,
                        "browser_provenance",
                        "execution.environment.browser_version".into(),
                        "the execution environment and the browser provenance disagree on the version"
                            .into(),
                    );
                }
            }
        }
        // Every requested rule has exactly one outcome per viewport it was
        // requested in; a missing one is a gap, not a pass (#778). An outcome
        // without a viewport (reports from before the field) counts for all.
        for rule in &self.execution.scope.requested_rules {
            for viewport in &rule.viewports {
                let outcomes = self
                    .rule_outcomes
                    .iter()
                    .filter(|run| {
                        run.rule_id == rule.rule_id
                            && run.viewport.as_deref().is_none_or(|v| v == viewport)
                    })
                    .count();
                check(
                    outcomes >= 1,
                    "requested_rule_outcome",
                    format!("rule_outcomes[{}@{viewport}]", rule.rule_id),
                    "each requested rule needs an explicit execution outcome".into(),
                );
            }
        }
        // ... and not more than one: a doubled outcome counts one execution
        // twice.
        let mut seen: HashSet<(&str, Option<&str>)> = HashSet::new();
        for run in &self.rule_outcomes {
            check(
                seen.insert((run.rule_id.as_str(), run.viewport.as_deref())),
                "rule_outcome_duplicate",
                format!("rule_outcomes[{}]", run.rule_id),
                "a rule has one outcome per viewport".into(),
            );
        }
        // A rule above the configured level did not run.
        let level = match self.execution.scope.wcag_level.as_str() {
            "A" => Some(crate::model::WcagLevel::A),
            "AA" => Some(crate::model::WcagLevel::AA),
            "AAA" => Some(crate::model::WcagLevel::AAA),
            _ => None,
        };
        if let Some(level) = level {
            for run in self.rule_outcomes.iter().filter(|r| r.not_run.is_none()) {
                check(
                    crate::wcag::expectation::registered_min_level(&run.rule_id)
                        .is_none_or(|min| min <= level),
                    "rule_outcome_above_level",
                    format!("rule_outcomes[{}]", run.rule_id),
                    format!("rule ran above the configured level {level}"),
                );
            }
        }
        // A rule the recorded `[rules]` filter removed did not run (#778).
        if let Some(filter) = &self.execution.scope.rule_filter {
            for run in self.rule_outcomes.iter().filter(|r| r.not_run.is_none()) {
                check(
                    !crate::wcag::expectation::is_filter_gated(&run.rule_id)
                        || filter.allows(&run.rule_id),
                    "rule_outcome_filtered",
                    format!("rule_outcomes[{}]", run.rule_id),
                    "rule ran although the recorded rule filter removes it".into(),
                );
            }
        }
        // Every audited iframe accounts for each frame rule with exactly one
        // outcome per viewport it was audited in (#778). A skipped frame has
        // none; reports from before the field list no frame rules.
        let scope = &self.execution.scope;
        if !scope.frame_rules.is_empty() {
            for frame in self.execution.frames.iter().flat_map(|f| &f.audited) {
                for viewport in &frame.viewports {
                    for rule_id in &scope.frame_rules {
                        let outcomes = frame
                            .outcomes
                            .iter()
                            .filter(|run| {
                                run.rule_id == *rule_id
                                    && run.viewport.as_deref().is_none_or(|v| v == viewport)
                            })
                            .count();
                        let path =
                            format!("frames[{}].outcomes[{rule_id}@{viewport}]", frame.selector);
                        check(
                            outcomes >= 1,
                            "frame_rule_outcome_missing",
                            path.clone(),
                            "each frame rule needs an explicit outcome in every audited viewport"
                                .into(),
                        );
                        check(
                            outcomes <= 1,
                            "frame_rule_outcome_duplicate",
                            path,
                            "a frame rule has one outcome per viewport".into(),
                        );
                    }
                }
                for run in &frame.outcomes {
                    let path = format!("frames[{}].outcomes[{}]", frame.selector, run.rule_id);
                    check(
                        scope.frame_rules.contains(&run.rule_id),
                        "frame_rule_outcome_unexpected",
                        path.clone(),
                        "the outcome belongs to no rule the frames were scoped to".into(),
                    );
                    if let Some(level) = level {
                        check(
                            run.not_run.is_some()
                                || crate::wcag::expectation::registered_min_level(&run.rule_id)
                                    .is_none_or(|min| min <= level),
                            "frame_rule_outcome_above_level",
                            path,
                            format!("frame rule ran above the configured level {level}"),
                        );
                    }
                }
            }
        }
        // Every requested sub-check reports at least one collection (#778).
        // The extra-reload checks record after `audit_page`; until then the
        // outcome is not owed yet.
        if !extra_checks_pending {
            for requested in &scope.requested_subchecks {
                check(
                    self.execution
                        .module_runs
                        .iter()
                        .flat_map(|run| &run.subchecks)
                        .any(|sub| &sub.subcheck == requested),
                    "requested_subcheck_outcome",
                    format!("execution.scope.requested_subchecks[{requested}]"),
                    "each requested sub-check needs an explicit execution outcome".into(),
                );
            }
        }
        // A module that lost a scoring collection was not fully measured: its
        // run is not `Completed` and its score neither claims a measurement
        // nor feeds the site-quality score (#777).
        for run in &self.execution.module_runs {
            // Every collection a run reports is one the inventory knows, and
            // a state without data explains itself in machine-readable form.
            for sub in run.subchecks.iter().filter(|s| s.state.is_some()) {
                let path = format!(
                    "execution.module_runs[{}].subchecks[{}]",
                    run.module, sub.subcheck
                );
                check(
                    super::collection::collector(&sub.subcheck).is_some(),
                    "collector_unknown",
                    path.clone(),
                    "the collection is not part of the collector inventory".into(),
                );
                let explained = match sub.state {
                    Some(super::collection::CollectionState::Partial) => !sub.gaps.is_empty(),
                    Some(
                        super::collection::CollectionState::Failed
                        | super::collection::CollectionState::Unsupported
                        | super::collection::CollectionState::NotApplicable,
                    ) => sub.reason_code.is_some(),
                    _ => true,
                };
                check(
                    explained,
                    "collection_state_unexplained",
                    path,
                    "a partial, failed, unsupported or not applicable collection needs gaps or a reason code".into(),
                );
            }
            let Some(gap) = run.subchecks.iter().find(|s| s.is_scoring_gap()) else {
                continue;
            };
            let path = format!("execution.module_runs[{}]", run.module);
            check(
                run.status != ExecutionStatus::Completed,
                "collection_gap_completed",
                path.clone(),
                format!("collector {} lost its measurement", gap.subcheck),
            );
            // The module score the run feeds, by its name in `module_scores`.
            // Modules without an entry (tech stack, …) show
            // no score a lost collection could inflate.
            let score_name = match run.module.as_str() {
                "seo" => "SEO",
                "security" => "Security",
                "mobile" => "Mobile",
                "performance" => "Performance",
                "best_practices" => "Best Practices",
                "html_conform" => "HTML Conformance",
                _ => continue,
            };
            if let Some(module) = self.module_scores.iter().find(|m| m.name == score_name) {
                check(
                    !module.contributes_to_site_quality_score
                        && module.measurement_type != "measured",
                    "collection_gap_scored",
                    path,
                    format!(
                        "collector {} lost its measurement, so {score_name} is no measured score",
                        gap.subcheck
                    ),
                );
            }
        }
        // Counts are lower bounds per viewport, not a sum across reloads.
        // Reviews and explicit exclusions are accounted outcomes too.
        for run in &self.rule_outcomes {
            if run.not_run.is_some() || run.findings == 0 {
                continue;
            }
            let retained: usize = self
                .findings
                .iter()
                .filter(|finding| finding.rule_id == run.rule_id)
                .map(|finding| finding.occurrence_count)
                .fold(0usize, usize::saturating_add);
            let assessments = self
                .accessibility_assessments
                .iter()
                .filter(|finding| finding.rule_id == run.rule_id)
                .count();
            let excluded: usize = self
                .execution
                .exclusions
                .iter()
                .flat_map(|exclusions| &exclusions.rules)
                .filter(|rule| rule.rule_id == run.rule_id)
                .map(|rule| rule.occurrences)
                .fold(0usize, usize::saturating_add);
            let accounted = retained
                .saturating_add(assessments)
                .saturating_add(excluded);
            check(
                accounted >= run.findings,
                "rule_findings_preserved",
                format!("rule_outcomes[{}]", run.rule_id),
                format!(
                    "{} reported occurrences, but only {accounted} retained/reviewed/excluded",
                    run.findings
                ),
            );
        }
        // The decision is the contract's result under its own stored
        // profile (#781); another value means a projection changed it.
        check(
            self.decision.contract == super::DECISION_CONTRACT,
            "decision_contract",
            "decision.contract".into(),
            format!(
                "decision contract {} is not {}",
                self.decision.contract,
                super::DECISION_CONTRACT
            ),
        );
        let expected = super::compute_verdict(self, &self.decision.profile);
        check(
            expected.verdict == self.decision.verdict && expected.reasons == self.decision.reasons,
            "decision",
            "decision".into(),
            format!(
                "profile {} decides {:?} ({}), stored {:?} ({})",
                self.decision.profile.name,
                expected.verdict,
                expected.reasons.join(", "),
                self.decision.verdict,
                self.decision.reasons.join(", ")
            ),
        );

        // A baseline-gated page (#930): the known findings, the counts and
        // the digest of the profile describe one classification.
        let known = self.findings.iter().filter(|f| f.known).count();
        match &self.baseline {
            Some(baseline) => check(
                baseline.known == known
                    && baseline.known + baseline.new == self.findings.len()
                    && baseline.fixed == baseline.fixed_ids.len()
                    && self.decision.profile.baseline_digest.as_deref()
                        == Some(baseline.digest.as_str()),
                "baseline",
                "baseline".into(),
                format!(
                    "{} known and {} new findings do not match {} findings ({known} marked \
                     known) or the profile's baseline digest",
                    baseline.known,
                    baseline.new,
                    self.findings.len()
                ),
            ),
            None => check(
                known == 0 && self.decision.profile.baseline_digest.is_none(),
                "baseline",
                "baseline".into(),
                "known findings or a baseline digest without a baseline status".into(),
            ),
        }

        // Every collected problem has one representation (#780).
        let mut finding_ids = HashSet::new();
        for finding in &self.findings {
            check(
                finding_ids.insert(finding.id.as_str()),
                "finding_identity",
                format!("findings[{}]", finding.rule_id),
                "finding ids must be unique on a page".into(),
            );
            check(
                finding.occurrence_count > 0,
                "finding_occurrences",
                format!("findings[{}]", finding.rule_id),
                "a finding must retain at least one occurrence".into(),
            );
        }
        for entry in &self.finding_inventory {
            let path = format!("finding_inventory[{}.{}]", entry.source, entry.check);
            match &entry.disposition {
                super::finding_contract::Disposition::Finding { finding_id } => {
                    let finding = self.findings.iter().find(|f| &f.id == finding_id);
                    check(
                        finding.is_some_and(|f| {
                            f.occurrence_count == entry.collected
                                && f.contract.source == entry.source
                                && f.contract.check == entry.check
                        }),
                        "finding_inventory",
                        path,
                        format!(
                            "{} collected problems are not represented by finding {finding_id}",
                            entry.collected
                        ),
                    );
                }
                super::finding_contract::Disposition::Excluded { .. } => check(
                    entry.collected > 0,
                    "finding_inventory",
                    path,
                    "an exclusion must account for collected problems".into(),
                ),
            }
        }
        for finding in self.findings.iter().filter(|f| f.category() != "wcag") {
            check(
                self.finding_inventory.iter().any(|entry| {
                    matches!(&entry.disposition,
                        super::finding_contract::Disposition::Finding { finding_id }
                            if finding_id == &finding.id)
                }),
                "finding_inventory",
                format!("findings[{}]", finding.rule_id),
                "a finding without inventory entry has no traceable source".into(),
            );
        }
        // One score charges a cause once: grouping by cause is separate from
        // scoring, and a second charging finding must be a reference.
        let mut charged: HashSet<(&str, &str)> = HashSet::new();
        for finding in &self.findings {
            let scoring = &finding.contract.scoring;
            if !scoring.charges() {
                continue;
            }
            let owner = scoring.owner.as_deref().unwrap_or("");
            check(
                charged.insert((owner, finding.contract.cause.as_str())),
                "cause_charged_twice",
                format!("findings[{}].contract.scoring", finding.rule_id),
                format!(
                    "cause {} is already charged in {owner}",
                    finding.contract.cause
                ),
            );
        }
        // A gate caps its owner's score; a published score above the cap
        // contradicts the finding.
        if self.findings.iter().any(|f| {
            f.contract.scoring.effect == super::finding_contract::ScoringEffect::Gate
                && f.contract.scoring.owner.as_deref() == Some("SEO")
        }) {
            if let Some(seo) = self.module_scores.iter().find(|m| m.name == "SEO") {
                check(
                    seo.score <= crate::seo::INDEXABILITY_BLOCKER_CAP,
                    "gate_score_cap",
                    "module_scores[SEO]".into(),
                    format!(
                        "a technical blocker caps SEO at {}",
                        crate::seo::INDEXABILITY_BLOCKER_CAP
                    ),
                );
            }
        }

        let q = &self.execution.quality;
        let gaps = capture_gaps(&self.execution);
        check(
            q.qualified_results == (q.status != AuditQualityStatus::Complete),
            "quality_qualification",
            "execution.quality".into(),
            "qualification must match completeness".into(),
        );
        let incomplete = self.execution.module_runs.iter().any(|run| {
            matches!(
                run.status,
                ExecutionStatus::Partial | ExecutionStatus::Failed
            ) || run.subchecks.iter().any(|subcheck| {
                matches!(
                    subcheck.status,
                    ExecutionStatus::Partial | ExecutionStatus::Failed
                ) && !super::collection::is_side_check(&subcheck.subcheck)
            })
        }) || self.rule_outcomes.iter().any(|run| {
            matches!(
                run.not_run,
                Some(crate::wcag::NotRun::Errored | crate::wcag::NotRun::CapabilityMissing)
            )
        });
        let errored = crate::wcag::expectation::count_checks(
            &self.rule_outcomes,
            crate::wcag::rule_run_errored,
        );
        check(
            q.failed_rule_checks == errored,
            "failed_rule_checks",
            "execution.quality.failed_rule_checks".into(),
            format!(
                "quality counts {} failed rule checks, outcomes show {errored}",
                q.failed_rule_checks
            ),
        );
        check(
            !(incomplete
                || gaps.stability_fallbacks > 0
                || gaps.exhausted_stability_budgets > 0
                || gaps.uninspected_frames > 0
                || gaps.unsettled_frames > 0)
                || q.status != AuditQualityStatus::Complete,
            "execution_completeness",
            "execution.quality".into(),
            "incomplete checks cannot produce a complete audit".into(),
        );
        finish(violations)
    }
}

pub fn normalize_checked(report: &AuditReport) -> Result<AuditContext<'_>, ReportContractError> {
    let context = super::normalized::normalize(report);
    context.normalized.validate()?;
    Ok(context)
}

/// [`normalize_checked`] for the report as `audit_page` returns it, before the
/// opt-in extra-reload checks recorded (#778).
pub(crate) fn normalize_checked_before_extra_checks(
    report: &AuditReport,
) -> Result<AuditContext<'_>, ReportContractError> {
    let context = super::normalized::normalize(report);
    context.normalized.validate_before_extra_checks()?;
    Ok(context)
}

pub fn validate_batch(batch: &BatchReport) -> Result<(), ReportContractError> {
    let mut violations = Vec::new();
    let mut total = 0u64;
    let mut passed = 0usize;
    let mut failing = 0usize;
    let mut pages = Vec::with_capacity(batch.reports.len());
    for (index, report) in batch.reports.iter().enumerate() {
        let context = super::normalized::normalize(report);
        pages.push(context.normalized.clone());
        if let Err(error) = context.normalized.validate() {
            violations.extend(error.violations.into_iter().map(|mut v| {
                v.path = format!("reports[{index}].{}", v.path);
                v
            }));
        }
        total += u64::from(context.normalized.score);
        passed += usize::from(context.normalized.decision.verdict == super::Verdict::Pass);
        failing += usize::from(context.normalized.decision.verdict == super::Verdict::Fail);
        if &context.normalized.decision.profile != summary_profile(batch) {
            violations.push(ContractViolation {
                code: "decision_profile",
                path: format!("reports[{index}].run_context.decision_profile"),
                message: "every page of a batch is decided under the batch's profile".into(),
            });
        }
    }
    let count = batch.reports.len();
    // The batch's baseline block (#930) is the sum of its pages' statuses;
    // `unmatched_pages` needs the file and is not checked here.
    let baseline_matches = match (
        &batch.summary.baseline,
        super::baseline::summarize_batch(&pages),
    ) {
        (None, None) => true,
        (Some(stored), Some(expected)) => {
            stored.digest == expected.digest
                && stored.known == expected.known
                && stored.new == expected.new
                && stored.fixed == expected.fixed
                && stored.more_occurrences == expected.more_occurrences
                && stored.grown_rules == expected.grown_rules
                && stored.new_patterns == expected.new_patterns
                && stored.gate == expected.gate
        }
        (Some(_), None) => count == 0,
        (None, Some(_)) => false,
    };
    if !baseline_matches {
        violations.push(ContractViolation {
            code: "baseline",
            path: "summary.baseline".into(),
            message: "the batch baseline block must be the sum of its pages' baseline statuses"
                .into(),
        });
    }
    let expected_average = (count > 0).then(|| total as f64 / count as f64);
    let summary = &batch.summary;
    for (valid, path, message) in [
        (
            summary.total_urls == count,
            "total_urls",
            "successful URL count must match measured pages",
        ),
        (
            summary.passed == passed
                && summary.failed == count - passed
                && summary.fail_urls == failing
                && summary.warn_urls == count - passed - failing,
            "passed",
            "pass/fail/warn counts must follow the canonical verdict",
        ),
        (
            summary.decision.contract == super::DECISION_CONTRACT
                && summary.decision
                    == super::compute_batch_verdict(summary, &summary.decision.profile),
            "decision",
            "the stored batch decision must follow from its own profile",
        ),
        (
            match (summary.average_score, expected_average) {
                (None, None) => true,
                (Some(a), Some(e)) => a.is_finite() && (a - e).abs() < 1e-6,
                _ => false,
            } && summary.average_over == count,
            "average_score",
            "average must use the measured accessibility scores and their actual denominator",
        ),
        (
            batch.errors.is_empty() || summary.audit_quality.status != AuditQualityStatus::Complete,
            "audit_quality",
            "failed requested URLs must qualify the batch",
        ),
        (
            count > 0 || summary.audit_quality.status == AuditQualityStatus::Insufficient,
            "audit_quality",
            "a batch without measured pages is insufficient",
        ),
    ] {
        if !valid {
            violations.push(ContractViolation {
                code: "batch_aggregation",
                path: format!("summary.{path}"),
                message: message.into(),
            });
        }
    }
    if summary.measurement_browsers != super::BrowserPages::from_reports(&batch.reports) {
        violations.push(ContractViolation {
            code: "batch_aggregation",
            path: "summary.measurement_browsers".into(),
            message: "the batch lists every distinct browser provenance of its pages with the page counts"
                .into(),
        });
    }
    if let Some(sample) = batch.sample.as_ref().filter(|s| !s.strata.is_empty()) {
        let selected: usize = sample.strata.iter().map(|stratum| stratum.selected).sum();
        if selected != sample.audited {
            violations.push(ContractViolation {
                code: "sample_strata",
                path: "sample.strata".into(),
                message: format!(
                    "strata select {selected} URLs but the sample audited {}",
                    sample.audited
                ),
            });
        }
    }
    finish(violations)
}

fn summary_profile(batch: &BatchReport) -> &super::DecisionProfile {
    &batch.summary.decision.profile
}

fn finish(violations: Vec<ContractViolation>) -> Result<(), ReportContractError> {
    if violations.is_empty() {
        Ok(())
    } else {
        Err(ReportContractError { violations })
    }
}

#[cfg(test)]
mod tests {
    use super::CONTRACT_CODES;
    use std::collections::BTreeSet;

    /// The smallest report whose measurement profile passes the contract:
    /// the given interactive mode and listed state-changing journeys, and
    /// `read_only` as the list implies.
    fn report_with_journeys(mode: &str, journeys: &[&str]) -> crate::audit::AuditReport {
        let mut report = crate::audit::AuditReport::new(
            "https://example.com".to_string(),
            crate::model::WcagLevel::AA,
            crate::wcag::WcagResults::new(),
            10,
        );
        report.accessibility.execution.scope.interactive_mode = mode.to_string();
        report.accessibility.execution.environment.headless = true;
        let profile = &mut report.accessibility.execution.scope.measurement_profile;
        profile.version = crate::audit::MEASUREMENT_PROFILE_VERSION;
        profile.accept_language = Some("en-US,en".to_string());
        profile.read_only = journeys.is_empty();
        profile.state_changing_journeys = journeys.iter().map(|id| id.to_string()).collect();
        profile.browser = Some(crate::browser::BrowserProvenance {
            product: crate::browser::BrowserProduct::Chrome,
            version: Some("131.0.6778.85".into()),
            origin: crate::browser::BrowserOrigin::System,
            os: crate::browser::PlatformOs::Macos,
            arch: crate::browser::PlatformArch::Aarch64,
            headless_mode: crate::browser::HeadlessModeKind::New,
            failover: false,
            discarded_candidates: 0,
        });
        report
    }

    fn violation_codes(report: &crate::audit::AuditReport) -> Vec<&'static str> {
        match crate::audit::normalize_checked(report) {
            Ok(_) => Vec::new(),
            Err(error) => error.violations.iter().map(|v| v.code).collect(),
        }
    }

    /// The scorer caps at 92 from five urgent occurrences on. A rule that
    /// reports one High and four Medium has one, so its page may score higher
    /// and must not be refused (it ended as a technical error).
    #[test]
    fn milder_occurrences_of_a_high_finding_do_not_bind_the_cap() {
        let report = |severities: [crate::taxonomy::Severity; 5]| {
            let mut results = crate::wcag::WcagResults::new();
            for (index, severity) in severities.into_iter().enumerate() {
                results.add_violation(
                    crate::wcag::Violation::new(
                        "4.1.3",
                        "Status Messages",
                        crate::model::WcagLevel::AA,
                        severity,
                        "message",
                        format!("node-{index}"),
                    )
                    .with_rule_id("status/live-overridden")
                    .with_selector(format!("#status-{index}")),
                );
            }
            let mut report = report_with_journeys("full", &["form_error_submit"]);
            report.accessibility.score =
                crate::audit::AccessibilityScorer::calculate_score(&results.violations);
            report.accessibility.wcag_results = results;
            report
        };
        use crate::taxonomy::Severity::{High, Medium};
        let mixed = report([High, Medium, Medium, Medium, Medium]);
        assert!(mixed.accessibility.score > 92.0);
        assert_eq!(violation_codes(&mixed), Vec::<&str>::new());

        let all_high = report([High; 5]);
        assert!(all_high.accessibility.score <= 92.0);
        assert_eq!(violation_codes(&all_high), Vec::<&str>::new());
    }

    /// `--interactive full --allow-state-changes` without the experimental
    /// commerce indicator lists only the journeys that do not belong to it.
    #[test]
    fn a_full_run_without_commerce_lists_only_the_form_journey() {
        let report = report_with_journeys("full", &["form_error_submit"]);
        assert_eq!(violation_codes(&report), Vec::<&str>::new());
    }

    #[test]
    fn a_full_run_with_commerce_lists_all_three_journeys() {
        let report = report_with_journeys(
            "full",
            &["form_error_submit", "add_to_cart", "quantity_stepper"],
        );
        assert_eq!(violation_codes(&report), Vec::<&str>::new());
    }

    #[test]
    fn a_commerce_journey_without_the_form_journey_is_rejected() {
        let report = report_with_journeys("full", &["add_to_cart"]);
        assert_eq!(violation_codes(&report), ["measurement_profile_journeys"]);
    }

    #[test]
    fn read_only_modes_list_no_state_changing_journey() {
        let report = report_with_journeys("basic", &["form_error_submit"]);
        assert_eq!(violation_codes(&report), ["measurement_profile_journeys"]);
        for mode in ["off", "basic"] {
            let report = report_with_journeys(mode, &[]);
            assert_eq!(violation_codes(&report), Vec::<&str>::new(), "{mode}");
        }
    }

    #[test]
    fn read_only_must_match_the_listed_journeys() {
        let mut report = report_with_journeys("full", &["form_error_submit"]);
        report
            .accessibility
            .execution
            .scope
            .measurement_profile
            .read_only = true;
        assert_eq!(violation_codes(&report), ["measurement_profile_read_only"]);
    }

    /// A measurement of profile version 4 names a plain list of language
    /// tags; one with a quality value or none at all is refused (#1110).
    #[test]
    fn a_measurement_names_the_languages_its_browser_sends() {
        let mut report = report_with_journeys("off", &[]);
        for languages in ["de-DE,de", "en-US"] {
            report
                .accessibility
                .execution
                .scope
                .measurement_profile
                .accept_language = Some(languages.to_string());
            assert_eq!(violation_codes(&report), Vec::<&str>::new(), "{languages}");
        }
        for languages in [None, Some("en-US,en;q=0.9"), Some("en-US, en"), Some("")] {
            report
                .accessibility
                .execution
                .scope
                .measurement_profile
                .accept_language = languages.map(str::to_string);
            assert_eq!(
                violation_codes(&report),
                ["measurement_profile_accept_language"],
                "{languages:?}"
            );
        }
    }

    /// Every code the checks above can emit is listed, and every listed code
    /// is emitted: a new check without an entry (or a dead entry) fails.
    #[test]
    fn the_code_list_is_the_set_of_codes_the_checks_emit() {
        let source = include_str!("validation.rs");
        let production = source.split("#[cfg(test)]\nmod tests").next().unwrap();
        let start = production.find("pub struct ContractViolation").unwrap();
        let after_list = &production[start..];
        let mut emitted = BTreeSet::new();
        for line in after_list.lines() {
            let line = line.trim();
            if let Some(code) = line
                .strip_prefix('"')
                .and_then(|l| l.strip_suffix("\","))
                .filter(|c| c.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_'))
            {
                emitted.insert(code.to_string());
            }
            if let Some(rest) = line.strip_prefix("code: \"") {
                emitted.insert(rest.trim_end_matches("\",").to_string());
            }
        }
        let listed: BTreeSet<String> = CONTRACT_CODES.iter().map(|c| c.to_string()).collect();
        assert_eq!(emitted, listed);
        assert!(
            CONTRACT_CODES.windows(2).all(|w| w[0] < w[1]),
            "keep the list sorted and free of duplicates"
        );
    }

    #[test]
    fn the_output_contract_documents_every_code() {
        let doc = include_str!("../../docs/OUTPUT_CONTRACT.md");
        for code in CONTRACT_CODES {
            assert!(doc.contains(&format!("`{code}`")), "{code} is undocumented");
        }
    }
}
