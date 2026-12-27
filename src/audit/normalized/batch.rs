//! Cross-page aggregation of findings for batch reports: which findings of a
//! page count as batch actions and how one rule's findings merge over pages.

use std::collections::{HashMap, HashSet};

use crate::audit::finding_derive::{
    calculate_priority_score, complexity_text, derive_bfsg_relevance, derive_complexity,
    derive_expected_impact, derive_remediation_priority, expected_impact_text,
};
use crate::audit::scoring::{ScoreGain, ScoreGainBasis};
use crate::model::FindingOrigin;

use super::findings::set_score_gain;
use super::{NormalizedFinding, NormalizedReport};

/// How many of the aggregated batch findings are the batch's top actions:
/// `summary.top_actions` in the JSON, the PDF's top-actions table and its
/// action plan list the same ones (#1039).
pub const BATCH_TOP_ACTION_COUNT: usize = 8;

/// The findings of one page that count as actions of a batch: primary
/// findings. References and derived indicator findings stay on the page, not
/// in the batch action list (#780). A reference whose cause no primary finding
/// of the page carries is the page's only record of that cause and is listed:
/// the Mobile 44 px touch-target measurement when WCAG 2.5.8 (24 px) did not
/// fire (#1039).
pub(crate) fn batch_listed_findings(report: &NormalizedReport) -> Vec<&NormalizedFinding> {
    let charged: HashSet<&str> = report
        .findings
        .iter()
        .filter(|f| f.contract.is_primary())
        .map(|f| f.contract.cause.as_str())
        .collect();
    report
        .findings
        .iter()
        .filter(|f| {
            f.contract.is_primary()
                || (f.contract.scoring.effect
                    == crate::audit::finding_contract::ScoringEffect::Reference
                    && !charged.contains(f.contract.cause.as_str()))
        })
        .collect()
}

/// Aggregates the findings of a batch per rule, in `action_order` — the one
/// source for `top_actions` in the batch JSON and the top actions, finding
/// list and action plan in the batch PDF.
///
/// Each entry is the rule's finding with batch-wide `occurrence_count`,
/// `severity` and everything derived from them (priority, complexity,
/// expected impact), and the pages the rule occurs on, in batch order.
///
/// Severity is the highest any page reported, as within a page (#288). The
/// count-dependent fields are re-derived from the batch-wide count, so the
/// expected impact no longer quotes one page's count next to the batch reach.
/// A WCAG rule and an SEO check reporting the same defect under one title
/// appear once, as the WCAG finding, as in the single report.
pub fn aggregate_batch_findings(
    reports: &[NormalizedReport],
) -> Vec<(NormalizedFinding, Vec<String>)> {
    let mut aggregated: Vec<(NormalizedFinding, Vec<String>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for report in reports {
        for finding in batch_listed_findings(report) {
            match index.get(&finding.aggregation_key) {
                Some(&i) => {
                    let (entry, urls) = &mut aggregated[i];
                    entry.occurrence_count += finding.occurrence_count;
                    entry.severity = entry.severity.max(finding.severity);
                    entry.origin = FindingOrigin::of_occurrences([entry.origin, finding.origin]);
                    for provider in &finding.providers {
                        if !entry.providers.contains(provider) {
                            entry.providers.push(provider.clone());
                        }
                    }
                    entry.providers.sort();
                    for (role, count) in &finding.observed_roles {
                        *entry.observed_roles.entry(role.clone()).or_insert(0) += count;
                    }
                    entry.urgent_occurrences = entry
                        .urgent_occurrences
                        .zip(finding.urgent_occurrences)
                        .map(|(a, b)| a + b);
                    if !urls.contains(&report.url) {
                        urls.push(report.url.clone());
                    }
                }
                None => {
                    index.insert(finding.aggregation_key.clone(), aggregated.len());
                    aggregated.push((finding.clone(), vec![report.url.clone()]));
                }
            }
        }
    }

    let wcag_titles: HashSet<String> = aggregated
        .iter()
        .filter(|(f, _)| f.category() == "wcag")
        .map(|(f, _)| f.title.trim().to_lowercase())
        .collect();
    aggregated.retain(|(f, _)| {
        f.category() == "wcag" || !wcag_titles.contains(&f.title.trim().to_lowercase())
    });

    for (finding, _) in &mut aggregated {
        rederive_count_dependent_fields(finding);
        let gain = batch_score_gain(reports, &finding.aggregation_key);
        set_score_gain(finding, gain);
    }
    aggregated.sort_by(|(a, _), (b, _)| crate::audit::prioritization::action_order(a, b));
    aggregated
}

/// The simulated gain of fixing a rule on every page of `reports` (#1169):
/// each page's score with its simulated gain for the rule (0 where the rule
/// does not occur), averaged and rounded the way the batch average is,
/// against the batch average. One page keeps its own gain. `None` when a
/// page carrying the rule has no simulated gain.
fn batch_score_gain(reports: &[NormalizedReport], aggregation_key: &str) -> Option<ScoreGain> {
    let mut page_gains = Vec::with_capacity(reports.len());
    for report in reports {
        let gain = match report
            .findings
            .iter()
            .find(|f| f.aggregation_key == aggregation_key)
        {
            None => None,
            Some(finding) => Some(*finding.expected_impact_kind.score_gain()?),
        };
        page_gains.push((report.score, gain));
    }
    if let [(_, gain)] = page_gains.as_slice() {
        return *gain;
    }
    let pages = page_gains.len() as f64;
    let mean = |with_gain: bool| -> u32 {
        let sum: f64 = page_gains
            .iter()
            .map(|(score, gain)| {
                let points = gain.filter(|_| with_gain).map_or(0, |g| g.accessibility);
                f64::from(score + points)
            })
            .sum();
        (sum / pages).round() as u32
    };
    Some(ScoreGain {
        accessibility: mean(true).saturating_sub(mean(false)),
        basis: ScoreGainBasis::SimulatedMean,
        capped_at: None,
    })
}

/// Re-derives what `build_wcag_findings`/`aggregate_seo_findings` compute
/// from severity and occurrence count, after both changed in aggregation.
fn rederive_count_dependent_fields(f: &mut NormalizedFinding) {
    let count = f.occurrence_count;
    let issue_class_de = if f.category() == "wcag" {
        f.issue_class_kind.label(false)
    } else {
        "issue".to_string()
    };
    f.priority_score = calculate_priority_score(f.severity, count, &f.rule_id);
    let (complexity, complexity_kind) = derive_complexity(count, &f.rule_id, &issue_class_de);
    f.complexity_reason = complexity_text(complexity_kind, true);
    f.complexity = complexity;
    f.complexity_kind = complexity_kind;
    f.expected_impact_kind = derive_expected_impact(f.severity, count, f.category(), &f.wcag_level);
    f.expected_impact = expected_impact_text(&f.expected_impact_kind, true);
    f.remediation_priority = derive_remediation_priority(f.severity, count, &f.complexity);
    f.bfsg_relevance = derive_bfsg_relevance(
        &f.rule_id,
        f.category(),
        &f.wcag_criterion,
        &f.wcag_level,
        f.severity,
    );
}
