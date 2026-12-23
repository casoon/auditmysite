//! Findings baseline for CI gating (#930): `--write-baseline` records the
//! finding ids of a run, `--baseline` makes the findings of a later run whose
//! id is in the file `known`, so only new findings reach the exit code.
//!
//! A baseline is a gating filter, not a suppression: scores and the finding
//! list are untouched. The classification is data of the report
//! ([`RunContext::baseline`](crate::audit::RunContext)), so `normalize`, the
//! stored decision, `validate` and every output derive the same result, and
//! the verdict profile carries the file's digest.
//!
//! Identity: a finding id is `F-` plus a hash of the rule id alone
//! (`a11y_report::FindingId`), so a baseline entry means "this rule is
//! reported on this page" — see "Finding id stability" in
//! `docs/OUTPUT_CONTRACT.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::audit::normalized::{NormalizedFinding, NormalizedReport};
use crate::audit::report::{AuditReport, BatchReport};
use crate::error::{AuditError, Result};
use crate::i18n::text_args;
use fluent_bundle::FluentValue;

/// Contract of the baseline file.
pub const BASELINE_CONTRACT: &str = "auditmysite.baseline/1";

/// Version of the finding id derivation a baseline relies on. Bump it (and
/// say so in the changelog) when ids of unchanged findings change, e.g. when
/// `a11y_report::FindingId` changes its key; old baseline files are then
/// refused instead of reading as "everything is new".
pub const FINDING_ID_SCHEME: u32 = 1;

/// The id of the finding of `rule_id`: the one derivation both the
/// normalization and the baseline file use.
pub fn finding_id_of(rule_id: &str) -> String {
    a11y_report::FindingId::new(rule_id, std::iter::empty()).to_string()
}

/// One recorded finding: its id and the rule it was derived from. The rule
/// makes the file reviewable in a diff and lets the reader verify the id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BaselineFinding {
    pub id: String,
    pub rule: String,
    /// Pattern ids (`findings[].patterns[].id`, `RC-…`) of the finding when
    /// the baseline was written, sorted. Absent in files written before the
    /// field existed: for them no new occurrences are counted. At most
    /// `MAX_PATTERNS` per finding are recorded, as the report stores no more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patterns: Option<Vec<String>>,
    /// Elements the finding was reported at (`findings[].occurrence_count`,
    /// not capped). Absent in files written before the field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrences: Option<usize>,
}

/// The findings recorded for one page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselinePage {
    pub url: String,
    pub findings: Vec<BaselineFinding>,
}

/// The baseline file (`--write-baseline`, `--baseline`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineFile {
    pub contract: String,
    pub id_scheme: u32,
    pub tool_version: String,
    pub created_at: DateTime<Utc>,
    pub pages: Vec<BaselinePage>,
}

/// A loaded baseline: the file plus its digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Baseline {
    file: BaselineFile,
    digest: String,
}

/// What the run knows of the baseline for one page; stored in the page's
/// `run_context`, so a stored report reproduces its classification.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PageBaseline {
    /// Whether the baseline lists this URL at all. A page it does not list
    /// has no known findings.
    pub listed: bool,
    pub findings: Vec<BaselineFinding>,
    /// Whether the baseline file recorded occurrence counts and pattern ids
    /// (every entry has both). Without them growth is not counted, which is
    /// not the same as zero.
    #[serde(default)]
    pub counts_recorded: bool,
}

/// The inputs of a page's verdict that are left after the known findings are
/// removed. The score thresholds are not baselined: the score is unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BaselineGate {
    /// Legally relevant findings that are not known (the count shown).
    pub legal_flags: usize,
    /// The subset at High or Critical severity: what the verdict gates on.
    #[serde(default)]
    pub severe_legal_flags: usize,
    pub blocking_issues: usize,
    pub keyboard_blocking_issues: usize,
    pub technical_blockers: usize,
    /// WCAG findings that are not known.
    pub open_findings: usize,
}

/// How one page relates to the baseline (`baseline` of the page, JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BaselineStatus {
    /// Digest of the baseline file (also in `decision.profile.baseline_digest`).
    pub digest: String,
    /// Whether the baseline lists this URL.
    pub page_listed: bool,
    /// Findings of this run whose id is in the baseline.
    pub known: usize,
    /// Findings of this run whose id is not.
    pub new: usize,
    /// Baseline entries of this page without a finding in this run — fixed,
    /// or from a module that did not run. Never dropped silently.
    pub fixed: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixed_ids: Vec<String>,
    /// Elements the known findings gained over the recorded counts, summed
    /// (a finding that lost elements does not offset another). Absent for a
    /// page the baseline does not list and for a baseline file without
    /// counts. Report only: no gate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more_occurrences: Option<usize>,
    /// The rules behind `more_occurrences`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grown_rules: Vec<String>,
    /// Pattern ids of known findings that the baseline did not record; same
    /// absence rule as `more_occurrences`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_patterns: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub new_pattern_ids: Vec<String>,
    pub gate: BaselineGate,
}

/// The batch inputs of the verdict left after the known findings are removed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BatchBaselineGate {
    pub legal_flags: usize,
    #[serde(default)]
    pub severe_legal_flags: usize,
    pub blocking_issues: usize,
    pub technical_blockers: usize,
    /// WCAG occurrences of findings that are not known.
    pub open_violations: usize,
}

/// The baseline in a batch summary (`summary.baseline`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BatchBaselineSummary {
    pub digest: String,
    pub known: usize,
    pub new: usize,
    pub fixed: usize,
    /// Pages the baseline lists that are not part of this run.
    pub unmatched_pages: usize,
    /// Sum of the pages' `more_occurrences`; absent when no page has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more_occurrences: Option<usize>,
    /// Union of the pages' `grown_rules`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grown_rules: Vec<String>,
    /// Sum of the pages' `new_patterns`; absent when no page has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_patterns: Option<usize>,
    pub gate: BatchBaselineGate,
}

/// The compact line the table and the PDF show for a baseline-gated run.
/// The only text source: `en` selects the language, the JSON stays English.
pub fn summary_text(
    known: usize,
    new: usize,
    fixed: usize,
    unmatched_pages: Option<usize>,
    en: bool,
) -> String {
    summary_text_with_occurrences(known, new, fixed, unmatched_pages, None, en)
}

/// How far the known findings of a page or batch grew.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Growth<'a> {
    pub more_occurrences: usize,
    pub grown_rules: &'a [String],
    pub new_patterns: usize,
}

impl BaselineStatus {
    /// `None` when the baseline cannot say (no counts, unlisted page).
    pub fn growth(&self) -> Option<Growth<'_>> {
        Some(Growth {
            more_occurrences: self.more_occurrences?,
            grown_rules: &self.grown_rules,
            new_patterns: self.new_patterns?,
        })
    }
}

impl BatchBaselineSummary {
    /// `None` when no page of the batch has counts.
    pub fn growth(&self) -> Option<Growth<'_>> {
        Some(Growth {
            more_occurrences: self.more_occurrences?,
            grown_rules: &self.grown_rules,
            new_patterns: self.new_patterns?,
        })
    }
}

/// [`summary_text`] plus the growth of the known findings; `None` adds
/// nothing.
pub fn summary_text_with_occurrences(
    known: usize,
    new: usize,
    fixed: usize,
    unmatched_pages: Option<usize>,
    growth: Option<Growth<'_>>,
    en: bool,
) -> String {
    let unmatched = unmatched_pages.filter(|n| *n > 0);
    let number = |n: usize| FluentValue::from(n.to_string());
    let mut text = text_args(
        "audit-interpretation-baseline-summary",
        &[
            ("known", number(known)),
            ("new", number(new)),
            ("fixed", number(fixed)),
        ],
        en,
    );
    if let Some(growth) = growth {
        let rules = if growth.grown_rules.is_empty() {
            String::new()
        } else {
            format!(" ({})", growth.grown_rules.join(", "))
        };
        text.push(' ');
        text.push_str(&text_args(
            "audit-interpretation-baseline-growth",
            &[
                ("occurrences", number(growth.more_occurrences)),
                ("rules", FluentValue::from(rules)),
                ("patterns", number(growth.new_patterns)),
            ],
            en,
        ));
    }
    if let Some(n) = unmatched {
        text.push(' ');
        text.push_str(&text_args(
            "audit-interpretation-baseline-unmatched",
            &[("count", number(n))],
            en,
        ));
    }
    text
}

fn bad(message: impl std::fmt::Display) -> AuditError {
    AuditError::ConfigError(format!("baseline: {message}"))
}

impl Baseline {
    /// Records the findings of `reports`, one page per URL.
    pub fn from_reports<'a>(
        reports: impl IntoIterator<Item = &'a NormalizedReport>,
        created_at: DateTime<Utc>,
    ) -> Self {
        let mut pages: BTreeMap<String, BTreeMap<String, BaselineFinding>> = BTreeMap::new();
        for report in reports {
            let page = pages.entry(report.url.clone()).or_default();
            for f in &report.findings {
                let entry = page.entry(f.id.clone()).or_insert_with(|| BaselineFinding {
                    id: f.id.clone(),
                    rule: f.rule_id.clone(),
                    patterns: Some(Vec::new()),
                    occurrences: Some(0),
                });
                // A URL audited twice in a batch: the larger count.
                entry.occurrences = entry.occurrences.max(Some(f.occurrence_count));
                let patterns = entry.patterns.get_or_insert_with(Vec::new);
                patterns.extend(f.patterns.iter().map(|p| p.id.clone()));
                patterns.sort();
                patterns.dedup();
            }
        }
        Self::from_file(BaselineFile {
            contract: BASELINE_CONTRACT.to_string(),
            id_scheme: FINDING_ID_SCHEME,
            tool_version: env!("CARGO_PKG_VERSION").to_string(),
            created_at,
            pages: pages
                .into_iter()
                .map(|(url, findings)| BaselinePage {
                    url,
                    findings: findings.into_values().collect(),
                })
                .collect(),
        })
    }

    fn from_file(file: BaselineFile) -> Self {
        // Over the recorded identity only, in a fixed order: metadata such as
        // the creation time never changes the digest.
        let mut lines: Vec<String> = file
            .pages
            .iter()
            .flat_map(|p| p.findings.iter().map(|f| format!("{}\t{}", p.url, f.id)))
            .collect();
        lines.sort();
        let mut hasher = Sha256::new();
        hasher.update(format!("{BASELINE_CONTRACT}\n{}\n", file.id_scheme));
        for line in &lines {
            hasher.update(line);
            hasher.update("\n");
        }
        let digest = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Self { file, digest }
    }

    /// Parses and checks a baseline file. A file that is not one, or whose
    /// ids this tool would not derive, is an error, never an empty baseline.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let file: BaselineFile = serde_json::from_slice(bytes).map_err(|e| {
            bad(format!(
                "not a baseline file (expected contract, id_scheme, pages[]): line {}, column {}",
                e.line(),
                e.column()
            ))
        })?;
        if file.contract != BASELINE_CONTRACT {
            return Err(bad(format!(
                "contract {} is not {BASELINE_CONTRACT}",
                file.contract
            )));
        }
        if file.id_scheme != FINDING_ID_SCHEME {
            return Err(bad(format!(
                "written with finding id scheme {}, this tool uses {FINDING_ID_SCHEME}; \
                 write a new baseline with --write-baseline",
                file.id_scheme
            )));
        }
        let mut urls = BTreeSet::new();
        for page in &file.pages {
            if !urls.insert(page.url.as_str()) {
                return Err(bad(format!("page {} is listed twice", page.url)));
            }
            for finding in &page.findings {
                // The id must be what this tool derives from the rule: a
                // hand-edited id or a changed derivation is not a match.
                if finding.id != finding_id_of(&finding.rule) {
                    return Err(bad(format!(
                        "finding id {} does not belong to rule {} under finding id scheme \
                         {FINDING_ID_SCHEME}; write a new baseline with --write-baseline",
                        finding.id, finding.rule
                    )));
                }
            }
        }
        Ok(Self::from_file(file))
    }

    pub fn read(path: &Path) -> Result<Self> {
        let bytes =
            std::fs::read(path).map_err(|e| bad(format!("cannot read {}: {e}", path.display())))?;
        Self::parse(&bytes)
    }

    pub fn to_json(&self) -> String {
        let mut json = serde_json::to_string_pretty(&self.file)
            .expect("a baseline file is plain data and always serializes");
        json.push('\n');
        json
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        std::fs::write(path, self.to_json())
            .map_err(|e| bad(format!("cannot write {}: {e}", path.display())))
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub fn file(&self) -> &BaselineFile {
        &self.file
    }

    pub fn finding_count(&self) -> usize {
        self.file.pages.iter().map(|p| p.findings.len()).sum()
    }

    /// What the baseline says about `url`.
    pub fn page(&self, url: &str) -> PageBaseline {
        let counts_recorded = self.finding_count() > 0
            && self
                .file
                .pages
                .iter()
                .flat_map(|p| p.findings.iter())
                .all(|f| f.patterns.is_some() && f.occurrences.is_some());
        match self.file.pages.iter().find(|p| p.url == url) {
            Some(page) => PageBaseline {
                listed: true,
                findings: page.findings.clone(),
                counts_recorded,
            },
            None => PageBaseline {
                counts_recorded,
                ..PageBaseline::default()
            },
        }
    }

    /// Gates `report` against this baseline: its normalization marks the
    /// known findings and decides under a profile that names the digest.
    pub fn apply(&self, report: &mut AuditReport) {
        report.run_context.baseline = Some(self.page(&report.url));
        report
            .run_context
            .decision_profile
            .set_baseline_digest(&self.digest);
    }
}

/// Marks the known findings of a page and computes the status and the
/// verdict inputs without them. `gate` computes the risk of the open
/// findings; it is the one place the risk derivation is reused.
pub(crate) fn classify(
    page: &PageBaseline,
    digest: &str,
    findings: &mut [NormalizedFinding],
    gate: impl FnOnce(&[NormalizedFinding]) -> (usize, usize, usize, usize),
) -> BaselineStatus {
    let recorded: BTreeSet<&str> = page.findings.iter().map(|f| f.id.as_str()).collect();
    for finding in findings.iter_mut() {
        finding.known = recorded.contains(finding.id.as_str());
    }
    let present: BTreeSet<&str> = findings.iter().map(|f| f.id.as_str()).collect();
    let fixed_ids: Vec<String> = page
        .findings
        .iter()
        .filter(|f| !present.contains(f.id.as_str()))
        .map(|f| f.id.clone())
        .collect();
    // How the known findings grew. Only for a listed page of a file with
    // counts: anything else has nothing to compare with.
    let comparable = page.listed && page.counts_recorded;
    let mut more_occurrences = 0;
    let mut grown_rules = BTreeSet::new();
    let mut new_pattern_ids = BTreeSet::new();
    if comparable {
        for finding in findings.iter().filter(|f| f.known) {
            let Some(recorded) = page.findings.iter().find(|r| r.id == finding.id) else {
                continue;
            };
            let more = finding
                .occurrence_count
                .saturating_sub(recorded.occurrences.unwrap_or_default());
            if more > 0 {
                more_occurrences += more;
                grown_rules.insert(finding.rule_id.clone());
            }
            let patterns: BTreeSet<&str> = recorded
                .patterns
                .iter()
                .flatten()
                .map(String::as_str)
                .collect();
            new_pattern_ids.extend(
                finding
                    .patterns
                    .iter()
                    .filter(|p| !patterns.contains(p.id.as_str()))
                    .map(|p| p.id.clone()),
            );
        }
    }
    let known = findings.iter().filter(|f| f.known).count();
    let open: Vec<NormalizedFinding> = findings.iter().filter(|f| !f.known).cloned().collect();
    let (legal_flags, severe_legal_flags, blocking_issues, keyboard_blocking_issues) = gate(&open);
    BaselineStatus {
        digest: digest.to_string(),
        page_listed: page.listed,
        known,
        new: findings.len() - known,
        fixed: fixed_ids.len(),
        fixed_ids,
        more_occurrences: comparable.then_some(more_occurrences),
        grown_rules: grown_rules.into_iter().collect(),
        new_patterns: comparable.then_some(new_pattern_ids.len()),
        new_pattern_ids: new_pattern_ids.into_iter().collect(),
        gate: BaselineGate {
            legal_flags,
            severe_legal_flags,
            blocking_issues,
            keyboard_blocking_issues,
            technical_blockers: open
                .iter()
                .filter(|f| {
                    f.contract.scoring.effect == crate::audit::finding_contract::ScoringEffect::Gate
                })
                .count(),
            open_findings: open.iter().filter(|f| f.category() == "wcag").count(),
        },
    }
}

/// The batch summary of the baseline, from the pages' statuses. `None` when
/// the run was not gated.
pub(crate) fn summarize_batch(reports: &[NormalizedReport]) -> Option<BatchBaselineSummary> {
    let statuses: Vec<(&NormalizedReport, &BaselineStatus)> = reports
        .iter()
        .filter_map(|r| r.baseline.as_ref().map(|b| (r, b)))
        .collect();
    let digest = statuses.first()?.1.digest.clone();

    // Distinct rules, as the batch's own `legal_flags` counts them; the
    // screen-reader signal has no rule of its own and stays one member.
    // `severe` is the subset at High/Critical severity that the verdict gates on.
    let distinct = |severe: bool| -> usize {
        let counts = |f: &&NormalizedFinding| {
            !f.known
                && if severe {
                    f.is_severe_legal_flag()
                } else {
                    f.is_bfsg_relevant()
                }
        };
        let mut rules: BTreeSet<&str> = statuses
            .iter()
            .flat_map(|(r, _)| r.findings.iter())
            .filter(counts)
            .map(|f| f.rule_id.as_str())
            .collect();
        let sr_only = statuses.iter().any(|(r, b)| {
            let gate = if severe {
                b.gate.severe_legal_flags
            } else {
                b.gate.legal_flags
            };
            gate > r.findings.iter().filter(counts).count()
        });
        if sr_only {
            rules.insert("screen_reader.bfsg_noncompliant");
        }
        rules.len()
    };

    Some(BatchBaselineSummary {
        digest,
        known: statuses.iter().map(|(_, b)| b.known).sum(),
        new: statuses.iter().map(|(_, b)| b.new).sum(),
        fixed: statuses.iter().map(|(_, b)| b.fixed).sum(),
        unmatched_pages: 0,
        more_occurrences: statuses
            .iter()
            .filter_map(|(_, b)| b.more_occurrences)
            .reduce(|a, b| a + b),
        grown_rules: statuses
            .iter()
            .flat_map(|(_, b)| b.grown_rules.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
        new_patterns: statuses
            .iter()
            .filter_map(|(_, b)| b.new_patterns)
            .reduce(|a, b| a + b),
        gate: BatchBaselineGate {
            legal_flags: distinct(false),
            severe_legal_flags: distinct(true),
            blocking_issues: statuses.iter().map(|(_, b)| b.gate.blocking_issues).sum(),
            technical_blockers: statuses
                .iter()
                .map(|(_, b)| b.gate.technical_blockers)
                .sum(),
            open_violations: statuses
                .iter()
                .flat_map(|(r, _)| r.findings.iter())
                .filter(|f| !f.known && f.category() == "wcag")
                .map(|f| f.occurrence_count)
                .sum(),
        },
    })
}

impl BatchReport {
    /// Gates every page against `baseline`. The batch is built again from the
    /// gated pages, so the pages' decisions, the counts and the batch decision
    /// all follow from the same classification.
    pub fn with_baseline(self, baseline: &Baseline) -> Self {
        let Self {
            mut reports,
            errors,
            total_duration_ms,
            ..
        } = self;
        for report in &mut reports {
            baseline.apply(report);
        }
        let audited: BTreeSet<&str> = reports.iter().map(|r| r.url.as_str()).collect();
        let unmatched_pages = baseline
            .file
            .pages
            .iter()
            .filter(|p| !audited.contains(p.url.as_str()))
            .count();
        let mut batch = Self::from_reports(reports, errors, total_duration_ms);
        if let Some(summary) = batch.summary.baseline.as_mut() {
            summary.unmatched_pages = unmatched_pages;
        } else {
            // No page produced a report: the baseline still names the run.
            batch
                .summary
                .decision
                .profile
                .set_baseline_digest(&baseline.digest);
            batch.summary.baseline = Some(BatchBaselineSummary {
                digest: baseline.digest.clone(),
                known: 0,
                new: 0,
                fixed: 0,
                unmatched_pages,
                more_occurrences: None,
                grown_rules: Vec::new(),
                new_patterns: None,
                gate: BatchBaselineGate::default(),
            });
        }
        batch
    }
}
