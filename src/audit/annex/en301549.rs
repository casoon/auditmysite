//! EN 301 549 clause roll-up over normalized findings (moved out of `wcag`,
//! WP6): the static clause table stays in [`crate::wcag::en301549`], the
//! derivation lives here because it reads `NormalizedFinding`.
//!
//! Produces technical evidence only — never a Barrierefreiheitserklärung.

use crate::audit::normalized::NormalizedFinding;
use crate::wcag::en301549::{En301549Clause, EN301549_WEB_CLAUSES};

/// Four-way scope status for one EN 301 549 clause. Exactly one of the first
/// three applies per clause (see `derive_annex`); the fourth "out of scope"
/// case is not a per-clause status at all — it is the static
/// `OUT_OF_SCOPE_CHAPTERS` list plus the out-of-standard-findings footnote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClauseStatus {
    /// At least one automated finding matched this clause.
    ViolationsFound,
    /// This clause is covered by an automated rule, and no finding matched it.
    /// Wording is deliberately "no violations found in automated scope", never
    /// "passed" or "conformant".
    NoViolationsAutomated,
    /// This clause fundamentally requires manual review (or falls into
    /// neither known list — the safe fallback is manual review, never
    /// silently "clean").
    ManualReviewRequired,
}

/// One violated rule contributing to a clause's `ViolationsFound` status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClauseFindingRef {
    pub rule_id: String,
    pub occurrences: usize,
}

/// Per-clause roll-up produced by `derive_annex`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClauseRollup {
    pub clause: En301549Clause,
    pub status: ClauseStatus,
    /// Populated only when `status == ViolationsFound`.
    pub findings: Vec<ClauseFindingRef>,
}

/// Derive a per-clause status roll-up over a page's findings — a pure
/// projection, no I/O, nothing stored in `NormalizedReport`. Priority order
/// per clause:
///   1. `ViolationsFound` — at least one `category == "wcag"` finding whose
///      `wcag_criterion` matches the clause.
///   2. `ManualReviewRequired` — clause is in `manual_review_criteria()`.
///   3. `NoViolationsAutomated` — clause is in `automated_criteria()`.
///   4. Fallback `ManualReviewRequired` for a clause in neither list (e.g. a
///      rule was removed) — never silently reads as "clean".
pub fn derive_annex(findings: &[NormalizedFinding]) -> Vec<ClauseRollup> {
    let automated = crate::wcag::coverage::automated_criteria();
    let manual = crate::wcag::coverage::manual_review_criteria();

    EN301549_WEB_CLAUSES
        .iter()
        .map(|clause| {
            let matching: Vec<&NormalizedFinding> = findings
                .iter()
                .filter(|f| f.category() == "wcag" && f.wcag_criterion == clause.wcag)
                .collect();

            if !matching.is_empty() {
                let mut by_rule: std::collections::BTreeMap<String, usize> =
                    std::collections::BTreeMap::new();
                for f in &matching {
                    *by_rule.entry(f.rule_id.clone()).or_insert(0) += f.occurrence_count;
                }
                let findings = by_rule
                    .into_iter()
                    .map(|(rule_id, occurrences)| ClauseFindingRef {
                        rule_id,
                        occurrences,
                    })
                    .collect();
                return ClauseRollup {
                    clause: *clause,
                    status: ClauseStatus::ViolationsFound,
                    findings,
                };
            }

            if manual.iter().any(|(id, _, _)| *id == clause.wcag) {
                return ClauseRollup {
                    clause: *clause,
                    status: ClauseStatus::ManualReviewRequired,
                    findings: Vec::new(),
                };
            }

            if automated.iter().any(|(id, _)| *id == clause.wcag) {
                return ClauseRollup {
                    clause: *clause,
                    status: ClauseStatus::NoViolationsAutomated,
                    findings: Vec::new(),
                };
            }

            // Fallback: a clause in neither manifest never silently reads as
            // clean — treat it as requiring manual review.
            ClauseRollup {
                clause: *clause,
                status: ClauseStatus::ManualReviewRequired,
                findings: Vec::new(),
            }
        })
        .collect()
}

/// One clause's worst status across a batch of pages, plus how many of those
/// pages have a confirmed violation for it. Used for the batch-only,
/// domain-wide roll-up (JSON `summary.en301549_rollup` and the batch PDF
/// annex) — single reports use the full per-page `derive_annex` instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchClauseRollup {
    pub clause: En301549Clause,
    pub status: ClauseStatus,
    pub affected_pages: usize,
}

fn status_rank(status: ClauseStatus) -> u8 {
    match status {
        ClauseStatus::NoViolationsAutomated => 0,
        ClauseStatus::ManualReviewRequired => 1,
        ClauseStatus::ViolationsFound => 2,
    }
}

/// Derive the domain-wide, per-clause roll-up across all pages in a batch:
/// the worst status observed for each clause (`ViolationsFound` >
/// `ManualReviewRequired` > `NoViolationsAutomated`), plus the count of pages
/// where that clause actually has `ViolationsFound`.
pub fn derive_batch_rollup<'a>(
    pages_findings: impl IntoIterator<Item = &'a [NormalizedFinding]>,
) -> Vec<BatchClauseRollup> {
    let per_page_rollups: Vec<Vec<ClauseRollup>> =
        pages_findings.into_iter().map(derive_annex).collect();

    EN301549_WEB_CLAUSES
        .iter()
        .enumerate()
        .map(|(idx, clause)| {
            let mut worst = ClauseStatus::NoViolationsAutomated;
            let mut affected_pages = 0usize;
            for page_rollup in &per_page_rollups {
                let status = page_rollup[idx].status;
                if matches!(status, ClauseStatus::ViolationsFound) {
                    affected_pages += 1;
                }
                if status_rank(status) > status_rank(worst) {
                    worst = status;
                }
            }
            BatchClauseRollup {
                clause: *clause,
                status: worst,
                affected_pages,
            }
        })
        .collect()
}

/// Number of WCAG findings (category `"wcag"`) whose criterion is not one of
/// the 55 clauses in `EN301549_WEB_CLAUSES` — in practice AAA findings (EN
/// 301 549 V4.1.1 clauses 9.1–9.4 cover WCAG 2.2 A/AA only; AAA appears just
/// in the informative clause 9.5). These are intentionally excluded from the
/// clause table but must not be silently dropped from the annex, hence this
/// footnote count.
pub fn out_of_standard_finding_count(findings: &[NormalizedFinding]) -> usize {
    findings
        .iter()
        .filter(|f| {
            f.category() == "wcag"
                && !EN301549_WEB_CLAUSES
                    .iter()
                    .any(|c| c.wcag == f.wcag_criterion)
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::normalized::{
        ComplexityKind, ExpectedImpactKind, ReportVisibilityData, ScoreEffect, ScoreImpactData,
    };
    use crate::taxonomy::Severity;
    use crate::wcag::en301549::OUT_OF_SCOPE_CHAPTERS;

    fn finding(wcag_criterion: &str, rule_id: &str, occurrence_count: usize) -> NormalizedFinding {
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
            wcag_criterion: wcag_criterion.into(),
            axe_id: None,
            wcag_level: "A".into(),
            dimension: "Accessibility".into(),
            subcategory: "Images".into(),
            issue_class: "Missing".into(),
            dimension_kind: crate::taxonomy::Dimension::Accessibility,
            subcategory_kind: crate::taxonomy::Subcategory::ContentAlternatives,
            issue_class_kind: crate::taxonomy::IssueClass::Missing,
            severity: Severity::Medium,
            user_impact: String::new(),
            technical_impact: String::new(),
            score_impact: ScoreImpactData {
                base_penalty: 5.0,
                max_penalty: 20.0,
                scaling: "Logarithmic".into(),
            },
            report_visibility: ReportVisibilityData::default(),
            aggregation_key: rule_id.into(),
            title: "Test finding".into(),
            description: String::new(),
            help_url: None,
            understanding_url: None,
            occurrence_count,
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
                occurrence_count,
                score_effect: ScoreEffect::Low,
                wcag_level: "A".into(),
                score_gain: None,
            },
            bfsg_relevance: "medium".into(),
            remediation_priority: "normal".into(),
            occurrences: vec![],
        }
    }

    #[test]
    fn table_has_exactly_55_entries_31_a_24_aa() {
        assert_eq!(EN301549_WEB_CLAUSES.len(), 55);
        let a = EN301549_WEB_CLAUSES
            .iter()
            .filter(|c| c.wcag_level == "A")
            .count();
        let aa = EN301549_WEB_CLAUSES
            .iter()
            .filter(|c| c.wcag_level == "AA")
            .count();
        assert_eq!(a, 31, "WCAG 2.2 has exactly 31 Level A criteria");
        assert_eq!(aa, 24, "WCAG 2.2 has exactly 24 Level AA criteria");
    }

    #[test]
    fn en_clause_is_always_9_prefixed_wcag_id() {
        for clause in EN301549_WEB_CLAUSES {
            assert_eq!(clause.en_clause, format!("9.{}", clause.wcag));
        }
    }

    #[test]
    fn no_duplicate_wcag_ids() {
        let mut seen = std::collections::HashSet::new();
        for clause in EN301549_WEB_CLAUSES {
            assert!(
                seen.insert(clause.wcag),
                "duplicate wcag id {}",
                clause.wcag
            );
        }
    }

    /// Partition guard: every one of the 55 clauses must land in exactly one
    /// of the three `ClauseStatus` values for a representative findings set
    /// (some violations, most clauses clean) — no clause is dropped, none
    /// duplicated, and a clause with a matching finding always wins over
    /// automated/manual classification.
    #[test]
    fn partition_covers_all_55_clauses_no_overlap_no_gap() {
        // Give at least one clause an actual violation.
        let findings = vec![finding("1.1.1", "images/alt-missing", 3)];
        let rollups = derive_annex(&findings);

        assert_eq!(rollups.len(), 55, "every clause must appear exactly once");

        let mut seen = std::collections::HashSet::new();
        for r in &rollups {
            assert!(
                seen.insert(r.clause.wcag),
                "clause {} appeared more than once",
                r.clause.wcag
            );
        }
        // 1:1 with the canonical table (no gap).
        for clause in EN301549_WEB_CLAUSES {
            assert!(
                rollups.iter().any(|r| r.clause.wcag == clause.wcag),
                "clause {} missing from roll-up",
                clause.wcag
            );
        }

        let violated = rollups
            .iter()
            .find(|r| r.clause.wcag == "1.1.1")
            .expect("1.1.1 present");
        assert!(matches!(violated.status, ClauseStatus::ViolationsFound));
        assert_eq!(violated.findings.len(), 1);
        assert_eq!(violated.findings[0].occurrences, 3);
    }

    #[test]
    fn violations_found_outranks_automated_and_manual_classification() {
        // Pick a clause this build currently considers "automated" and give
        // it a finding anyway — ViolationsFound must win.
        let automated = crate::wcag::coverage::automated_criteria();
        let Some((wcag_id, _)) = automated
            .iter()
            .find(|(id, _)| EN301549_WEB_CLAUSES.iter().any(|c| c.wcag == *id))
        else {
            return; // nothing automated maps onto the table right now
        };
        let findings = vec![finding(wcag_id, "some.rule", 1)];
        let rollups = derive_annex(&findings);
        let rollup = rollups
            .iter()
            .find(|r| r.clause.wcag == *wcag_id)
            .expect("clause present");
        assert!(matches!(rollup.status, ClauseStatus::ViolationsFound));
    }

    #[test]
    fn empty_findings_split_between_automated_and_manual_review() {
        let rollups = derive_annex(&[]);
        let automated = crate::wcag::coverage::automated_criteria();
        let manual = crate::wcag::coverage::manual_review_criteria();

        for r in &rollups {
            match r.status {
                ClauseStatus::ViolationsFound => panic!("no findings were given"),
                ClauseStatus::NoViolationsAutomated => {
                    assert!(automated.iter().any(|(id, _)| *id == r.clause.wcag));
                }
                ClauseStatus::ManualReviewRequired => {
                    // Either a genuine manual-review criterion, or the
                    // documented fallback for a clause in neither manifest.
                    let in_manual = manual.iter().any(|(id, _, _)| *id == r.clause.wcag);
                    let in_automated = automated.iter().any(|(id, _)| *id == r.clause.wcag);
                    assert!(in_manual || !in_automated);
                }
            }
        }
    }

    #[test]
    fn out_of_standard_findings_are_counted_not_dropped() {
        // 2.4.13 ("Focus Appearance") is Level AAA: EN 301 549 V4.1.1 lists it
        // only in the informative clause 9.5, so it has no clause in the table.
        let findings = vec![finding("2.4.13", "focus-appearance", 2)];
        assert_eq!(out_of_standard_finding_count(&findings), 1);
        // It must not silently appear as a violation against any clause.
        let rollups = derive_annex(&findings);
        assert!(!rollups
            .iter()
            .any(|r| matches!(r.status, ClauseStatus::ViolationsFound)));
    }

    /// The six WCAG 2.2 A/AA criteria map to the clause numbers printed in
    /// EN 301 549 V4.1.1 clause 9 (expected values read from the standard,
    /// not from this table).
    #[test]
    fn wcag22_criteria_map_to_the_published_v4_1_1_clauses() {
        for (wcag, clause) in [
            ("2.4.11", "9.2.4.11"),
            ("2.5.7", "9.2.5.7"),
            ("2.5.8", "9.2.5.8"),
            ("3.2.6", "9.3.2.6"),
            ("3.3.7", "9.3.3.7"),
            ("3.3.8", "9.3.3.8"),
        ] {
            let entry = EN301549_WEB_CLAUSES
                .iter()
                .find(|c| c.wcag == wcag)
                .unwrap_or_else(|| panic!("WCAG {wcag} has no EN 301 549 clause"));
            assert_eq!(entry.en_clause, clause);
        }
        // A finding on a new criterion is a violation of exactly its clause.
        let findings = vec![finding("2.5.8", "a11y.target_size.minimum", 2)];
        assert_eq!(out_of_standard_finding_count(&findings), 0);
        let violated: Vec<_> = derive_annex(&findings)
            .into_iter()
            .filter(|r| matches!(r.status, ClauseStatus::ViolationsFound))
            .map(|r| r.clause.en_clause)
            .collect();
        assert_eq!(violated, vec!["9.2.5.8"]);
    }

    /// The three WCAG 2.2 Level AAA criteria among the nine "new" ones have
    /// no normative clause in V4.1.1 (only the informative clause 9.5), and
    /// 4.1.1 Parsing is void (9.4.1.1): none may appear in the table.
    #[test]
    fn aaa_criteria_and_void_parsing_have_no_clause() {
        for wcag in ["2.4.12", "2.4.13", "3.3.9", "4.1.1"] {
            assert!(
                !EN301549_WEB_CLAUSES.iter().any(|c| c.wcag == wcag),
                "WCAG {wcag} must not be mapped to a normative clause"
            );
        }
        assert!(!EN301549_WEB_CLAUSES
            .iter()
            .any(|c| c.en_clause == "9.4.1.1"));
    }

    /// Every WCAG A/AA criterion this tool checks or lists for manual review
    /// has an EN 301 549 clause, so none silently drops out of the annex.
    #[test]
    fn every_checked_wcag_aa_criterion_has_a_clause() {
        let checked = crate::wcag::coverage::automated_criteria()
            .iter()
            .map(|(id, level)| (*id, *level))
            .chain(
                crate::wcag::coverage::manual_review_criteria()
                    .iter()
                    .map(|(id, level, _)| (*id, *level)),
            );
        for (id, level) in checked {
            if level == "A" || level == "AA" {
                assert!(
                    EN301549_WEB_CLAUSES.iter().any(|c| c.wcag == id),
                    "WCAG {id} ({level}) has no EN 301 549 clause"
                );
            }
        }
    }

    /// The table is exactly the WCAG 2.2 A/AA catalogue the coverage ratio is
    /// scoped to.
    #[test]
    fn table_size_matches_the_wcag22_aa_total() {
        assert_eq!(
            EN301549_WEB_CLAUSES.len(),
            crate::wcag::coverage::WCAG_AA_TOTAL
        );
    }

    #[test]
    fn batch_rollup_takes_worst_status_and_counts_affected_pages() {
        let clean_page: Vec<NormalizedFinding> = vec![];
        let violating_page = vec![finding("1.1.1", "images/alt-missing", 2)];
        let pages = [clean_page.as_slice(), violating_page.as_slice()];

        let rollup = derive_batch_rollup(pages);
        assert_eq!(rollup.len(), 55);

        let clause_111 = rollup
            .iter()
            .find(|r| r.clause.wcag == "1.1.1")
            .expect("1.1.1 present");
        assert!(matches!(clause_111.status, ClauseStatus::ViolationsFound));
        assert_eq!(
            clause_111.affected_pages, 1,
            "only one of the two pages actually violated 1.1.1"
        );
    }

    #[test]
    fn out_of_scope_chapters_exclude_web_chapter_9() {
        assert!(!OUT_OF_SCOPE_CHAPTERS.iter().any(|c| c.chapter == "9"));
        // Chapter 13 (relay/emergency services) exists in V4.1.1 and must be
        // named, not silently dropped after chapter 12.
        assert!(OUT_OF_SCOPE_CHAPTERS.iter().any(|c| c.chapter == "13"));
    }
}
