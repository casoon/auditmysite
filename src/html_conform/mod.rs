//! HTML5 spec-conformance checking via the `html-conform` crate.
//!
//! Wraps `html_conform::check` (browser-style HTML5 tree construction, full
//! RelaxNG schema validation, Schematron co-constraints, import-map/
//! speculation-rules JSON validation, CSP enforcement). It is the only HTML
//! validator: the SEO view's former html5ever parse-error count of the same
//! serialized DOM was a subset of this check and is gone (#724).
//!
//! `rule_id`/`message` are stored as canonical-English payload. Schema
//! findings additionally carry their structured arguments
//! ([`message::SchemaDetail`], the #406 kind-enum pattern), from which the PDF
//! writes the run-language text; see [`message`].

pub(crate) mod message;
pub(crate) mod recommendation;

use chromiumoxide::Page;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::error::Result;

/// Complete HTML5 conformance analysis for a single page.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HtmlConformAnalysis {
    /// Conformance score (0-100). Only meaningful when `checked` is true.
    pub score: u32,
    /// Whether the check actually ran (HTML extraction + `html_conform::check`
    /// both succeeded). `false` means "not measured" — excluded from the
    /// weighted site-quality score, not counted as a score of 0.
    pub checked: bool,
    pub error_count: u32,
    pub warning_count: u32,
    pub info_count: u32,
    /// How many *distinct* defects the counts above represent (see
    /// `defect_key`). One bad component in a template emits one finding
    /// per render, so `error_count` alone reads as a much larger problem
    /// than it is; this is the number of things actually to fix, and what
    /// the score is charged against.
    pub distinct_defect_count: u32,
    pub findings: Vec<HtmlConformFinding>,
    /// The raw document HTML the check ran against, kept for the
    /// `html_content_model` WCAG rule (#579) to re-scan for enclosing tag
    /// context — `html-conform`'s content-model findings carry no parent
    /// element info, only a source location. Not serialized: it's derived
    /// at analysis time and would bloat the JSON report for no reader
    /// benefit, the same rationale as skipping raw screenshot bytes
    /// elsewhere in this codebase.
    #[serde(skip)]
    pub raw_html: Option<String>,
}

/// A single HTML5 conformance finding, taken from `html_conform::CheckReport::to_report`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HtmlConformFinding {
    /// Stable rule identifier from the checker (e.g. "schema.html5", "parser.html5").
    pub rule_id: String,
    /// Lowercased severity: "error" / "warning" / "info". "info" is a note on
    /// something the checker did not evaluate, see [`Self::is_defect`].
    pub severity: String,
    /// Human-readable, canonical-English explanation authored by the checker.
    pub message: String,
    /// "line:column" source location, when the checker could establish one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// Zero-based byte offset into the checked HTML, when the checker could
    /// establish one. Used by the `html_content_model` WCAG rule (#579) to
    /// locate the finding's enclosing tag stack; not exposed via `location`
    /// (a formatted "line:column" string) since that would require
    /// re-parsing text back into a number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub byte_offset: Option<usize>,
    /// Structured arguments of a schema finding (#902), the source of the
    /// run-language text of the PDF and the table. Not serialized: the
    /// JSON keeps the checker's canonical English `message`; a report read
    /// back from JSON falls back to parsing that message.
    #[serde(skip)]
    pub detail: Option<message::SchemaDetail>,
}

impl HtmlConformFinding {
    /// Whether the checker found something wrong. An "info" finding says that
    /// something was not evaluated (the hashes of a CSP, say): neither a
    /// failure nor a deduction (#1396).
    pub fn is_defect(&self) -> bool {
        self.severity != "info"
    }
}

/// The checker's assertion against `role="list"` on `ul`/`ol`. It reads the
/// markup alone and also reports lists with `list-style: none`, where the role
/// restores the list for VoiceOver. `lists/role-redundant` judges the same
/// pair with the computed style, so this one is dropped (#1407).
const UNNECESSARY_LIST_ROLE: &str = "assertion.roles.unnecessary-list";

/// Runs `html_conform::check` against the live page's rendered HTML.
///
/// On a technical setup failure (`CheckError`) or HTML-extraction failure,
/// logs a warning and returns `checked: false` / `score: 100` rather than a
/// punitive 0 — mirrors Performance's `metrics_available == 0` "not measured"
/// treatment.
/// The serialized live document the conformance check validates.
pub(crate) static DOCUMENT: crate::contracts::collection::CollectorSpec =
    crate::contracts::collection::CollectorSpec {
        id: "html_conform.document",
        module: "html_conform",
        method: crate::contracts::collection::CollectionMethod::JavaScript,
        method_version: 1,
        scoring: true,
    };

/// Runs the CPU-bound `html_conform::check` off the async workers (it can take
/// seconds on large pages) and hands the HTML back for `raw_html`.
async fn check_blocking(
    html: String,
) -> (
    String,
    std::result::Result<html_conform::CheckReport, html_conform::CheckError>,
) {
    tokio::task::spawn_blocking(move || {
        let checked = html_conform::check(&html);
        (html, checked)
    })
    .await
    .expect("html_conform::check task panicked")
}

pub(crate) async fn analyze_html_conform(
    page: &Page,
    log: &crate::contracts::collection::CollectionLog,
) -> Result<HtmlConformAnalysis> {
    let html = log
        .record(&DOCUMENT, extract_document_html(page).await)
        .into_result(&DOCUMENT)?;

    let (html, checked) = check_blocking(html).await;
    let report = match checked {
        Ok(report) => report,
        Err(e) => {
            warn!("HTML conformance not checked: {}", e);
            return Ok(not_measured());
        }
    };

    let findings = findings_from(report.to_report());
    let count = |severity: &str| findings.iter().filter(|f| f.severity == severity).count() as u32;
    let (error_count, warning_count, info_count) =
        (count("error"), count("warning"), count("info"));

    let score = score_findings(&findings);
    let distinct_defect_count = distinct_defect_count(&findings);

    Ok(HtmlConformAnalysis {
        score,
        checked: true,
        error_count,
        warning_count,
        info_count,
        distinct_defect_count,
        findings,
        raw_html: Some(html),
    })
}

/// The checker's findings in this module's shape, with each schema finding's
/// structured arguments taken from `extra`, where `to_report` puts them.
fn findings_from(report: a11y_report::Report) -> Vec<HtmlConformFinding> {
    report
        .findings
        .into_iter()
        .filter(|f| f.rule_id != UNNECESSARY_LIST_ROLE)
        .map(|f| {
            // `to_report` maps checker Error/Warning/Info to Fail/Review/Untested.
            let severity = match f.outcome {
                a11y_report::Outcome::Fail => "error",
                a11y_report::Outcome::Review => "warning",
                a11y_report::Outcome::Untested => "info",
                a11y_report::Outcome::Pass => unreachable!("html-conform reports no passes"),
            };
            HtmlConformFinding {
                rule_id: f.rule_id,
                severity: severity.to_string(),
                message: f.message,
                location: f.location.source_hint,
                byte_offset: f.location.position.map(|p| p.byte_offset),
                detail: f
                    .extra
                    .get::<html_conform::FindingDetail>()
                    .and_then(message::SchemaDetail::from_checker),
            }
        })
        .collect()
}

/// Severity weights for one *distinct* defect (see [`score_findings`]).
const ERROR_WEIGHT: u32 = 10;
const WARNING_WEIGHT: u32 = 4;

/// Collapses a finding into the defect it reports, so the same defect found
/// in N places counts as one.
///
/// `html-conform`'s messages embed the offending value and the source
/// position (`invalid value `100%` for attribute `height` at 2:29748`), both
/// of which differ per occurrence while the defect is identical. Backtick
/// runs and the trailing ` at line:column` are therefore stripped; what
/// remains is the rule plus the message's invariant prose.
pub(crate) fn defect_key(finding: &HtmlConformFinding) -> String {
    let message = finding
        .message
        .split(" at ")
        .next()
        .unwrap_or(&finding.message);
    let mut normalized = String::with_capacity(message.len());
    let mut in_quotes = false;
    for ch in message.chars() {
        match ch {
            '`' if in_quotes => in_quotes = false,
            '`' => {
                in_quotes = true;
                normalized.push('*');
            }
            _ if in_quotes => {}
            _ => normalized.push(ch),
        }
    }
    format!("{}|{}", finding.rule_id, normalized.trim())
}

/// Penalty for one distinct defect before rank damping: its severity weight
/// plus a capped surcharge for how widely it occurs.
///
/// Repetition is a wider blast radius, not a second defect — a component
/// rendered twelve times is still one fix. The surcharge never exceeds the
/// base weight, so twelve occurrences cost at most twice what one does,
/// instead of twelve times (the earlier per-occurrence penalty floored
/// every templated site at 0).
fn defect_cost(weight: u32, occurrences: u32) -> u32 {
    let surcharge = match occurrences {
        0..=1 => 0,
        2..=4 => weight / 4,
        5..=19 => weight / 2,
        _ => weight,
    };
    weight + surcharge
}

/// How many distinct defects `findings` represents — the finding count with
/// per-occurrence repetition collapsed away and without the notes on what
/// was not evaluated.
fn distinct_defect_count(findings: &[HtmlConformFinding]) -> u32 {
    let unique: std::collections::HashSet<String> = findings
        .iter()
        .filter(|finding| finding.is_defect())
        .map(defect_key)
        .collect();
    unique.len() as u32
}

/// Conformance score (0-100) from deduplicated findings.
///
/// Two-stage, both deliberate:
///
/// 1. **Deduplicate** by [`defect_key`] — the raw finding count is an
///    occurrence count, not a defect count, and charging per occurrence made
///    the score a constant 0 for any real page (one bad component in a
///    template emits one finding per render).
/// 2. **Damp by rank** — distinct defects sorted most-expensive first, the
///    first charged in full, the next two at half, the rest at a quarter.
///    A page's first real defect should move the score meaningfully; its
///    fifteenth should not have to, since the score has to stay informative
///    across the whole range rather than saturating at 0 (spec conformance
///    on real-world sites is a long tail — vnu finds a dozen distinct
///    defects on most commercial pages).
fn score_findings(findings: &[HtmlConformFinding]) -> u32 {
    use std::collections::HashMap;

    let mut per_defect: HashMap<String, (u32, u32)> = HashMap::new();
    for finding in findings.iter().filter(|finding| finding.is_defect()) {
        let weight = match finding.severity.as_str() {
            "error" => ERROR_WEIGHT,
            _ => WARNING_WEIGHT,
        };
        let entry = per_defect.entry(defect_key(finding)).or_insert((weight, 0));
        entry.1 += 1;
    }

    let mut costs: Vec<u32> = per_defect
        .into_values()
        .map(|(weight, occurrences)| defect_cost(weight, occurrences))
        .collect();
    costs.sort_unstable_by(|a, b| b.cmp(a));

    let penalty: u32 = costs
        .into_iter()
        .enumerate()
        .map(|(rank, cost)| match rank {
            0 => cost,
            1..=2 => cost / 2,
            _ => cost / 4,
        })
        .sum();

    100u32.saturating_sub(penalty.min(100))
}

fn not_measured() -> HtmlConformAnalysis {
    HtmlConformAnalysis {
        score: 100,
        checked: false,
        error_count: 0,
        warning_count: 0,
        info_count: 0,
        distinct_defect_count: 0,
        findings: Vec::new(),
        raw_html: None,
    }
}

/// Extracts the live document's HTML (doctype + `documentElement.outerHTML`)
/// via CDP. Deliberate small duplication of
/// `seo::page_health::extract_document_html` — sharing it would mean
/// exporting it out of `page_health` and threading a new `raw_html` field
/// through `ModuleContext`/`SnapshotData` for a ~15-line CDP call.
async fn extract_document_html(page: &Page) -> crate::contracts::collection::Collected<String> {
    let js = include_str!("js/doctype.js");

    crate::contracts::collection::evaluate_js_value(page, js).await
}

/// Counter-cases of [`DOCUMENT`] (#777): no serialized document, no
/// conformance verdict.
#[cfg(test)]
pub(crate) fn counter_cases() {
    use crate::contracts::collection::decode_js_value;
    for input in [
        None,
        Some(serde_json::Value::Null),
        Some(serde_json::json!(42)),
    ] {
        assert!(
            decode_js_value::<String>(input.as_ref()).value().is_none(),
            "{input:?}"
        );
    }
    assert!(
        decode_js_value::<String>(Some(&serde_json::json!("<html>")))
            .value()
            .is_some()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn check_blocking_matches_direct_check_and_returns_html() {
        let html = "<!doctype html><html><head><title>t</title></head><body><p>x<div>y</div><img></body></html>"
            .to_string();
        let direct = html_conform::check(&html).expect("check runs");
        let (back, via_task) = check_blocking(html.clone()).await;
        let via_task = via_task.expect("check runs");
        assert_eq!(back, html);
        let (direct, via_task) = (direct.to_report(), via_task.to_report());
        assert_eq!(via_task.findings.len(), direct.findings.len());
        assert!(!direct.findings.is_empty());
        for (a, b) in via_task.findings.iter().zip(direct.findings.iter()) {
            assert_eq!(a.rule_id, b.rule_id);
            assert_eq!(a.message, b.message);
        }
    }

    #[test]
    fn schema_findings_carry_their_detail_and_read_german_without_namespace() {
        let html = r#"<!DOCTYPE html><html lang="en"><head><title>t</title></head><body><ul>text<li>x</li><span>s</span></ul><img src="a.png" alt="" width="100%"><div bogus="1">d</div><dl><dt>x</dt></dl></body></html>"#;
        let report = html_conform::check(html).expect("check runs").to_report();
        let findings = findings_from(report.clone());
        let schema: Vec<_> = findings
            .iter()
            .filter(|f| f.rule_id == "schema.html5")
            .collect();
        assert_eq!(schema.len(), 5, "{schema:#?}");
        for f in &schema {
            assert!(f.detail.is_some(), "{f:?}");
            let de = message::message_text(&f.rule_id, &f.message, f.detail.as_ref(), false);
            assert!(!de.contains("{http://www.w3.org/1999/xhtml}"), "{de}");
            assert!(
                !de.contains("unexpected") && !de.contains("missing"),
                "{de}"
            );
        }
        // The JSON is unchanged: the checker's English message, no detail key.
        for (f, original) in findings.iter().zip(&report.findings) {
            let json = serde_json::to_value(f).expect("serializes");
            assert_eq!(json["message"], original.message.as_str());
            assert!(json.get("detail").is_none(), "{json}");
        }
    }

    fn finding(rule: &str, severity: &str, message: &str) -> HtmlConformFinding {
        HtmlConformFinding {
            rule_id: rule.to_string(),
            severity: severity.to_string(),
            message: message.to_string(),
            location: None,
            byte_offset: None,
            detail: None,
        }
    }

    #[test]
    fn defect_key_collapses_value_and_position_variation() {
        let a = finding(
            "schema.html5",
            "error",
            "invalid value `100%` for attribute `height` at 2:29748",
        );
        let b = finding(
            "schema.html5",
            "error",
            "invalid value `150px` for attribute `height` at 9:41",
        );
        assert_eq!(defect_key(&a), defect_key(&b));
    }

    #[test]
    fn defect_key_keeps_genuinely_different_defects_apart() {
        let height = finding(
            "schema.html5",
            "error",
            "invalid value `100%` for attribute `height`",
        );
        let element = finding("schema.html5", "error", "unexpected element `div`");
        let other_rule = finding(
            "parser.html5",
            "error",
            "invalid value `100%` for attribute `height`",
        );
        assert_ne!(defect_key(&height), defect_key(&element));
        assert_ne!(defect_key(&height), defect_key(&other_rule));
    }

    #[test]
    fn repetition_of_one_defect_does_not_floor_the_score() {
        // The regression this scoring exists for: one bad component rendered
        // twelve times used to cost 120 penalty points and score 0.
        let findings: Vec<_> = (0..12)
            .map(|i| {
                finding(
                    "assertion.elements.linkas-missing-rel",
                    "error",
                    &format!("A `link` element with `as` must have `rel` at 2:{i}"),
                )
            })
            .collect();
        assert_eq!(distinct_defect_count(&findings), 1);
        // One distinct error at full rank: 10 + surcharge 5 = 15.
        assert_eq!(score_findings(&findings), 85);
    }

    #[test]
    fn distinct_defects_are_damped_by_rank() {
        let findings: Vec<_> = (0..4)
            .map(|i| finding("schema.html5", "error", &format!("defect number {i}")))
            .collect();
        assert_eq!(distinct_defect_count(&findings), 4);
        // 10 (full) + 5 + 5 (half) + 2 (quarter) = 22.
        assert_eq!(score_findings(&findings), 78);
    }

    #[test]
    fn a_single_error_costs_its_full_weight() {
        let findings = vec![finding("schema.html5", "error", "one defect")];
        assert_eq!(score_findings(&findings), 100 - ERROR_WEIGHT);
    }

    #[test]
    fn severity_is_weighted() {
        let error = vec![finding("r", "error", "m")];
        let warning = vec![finding("r", "warning", "m")];
        let info = vec![finding("r", "info", "m")];
        assert!(score_findings(&error) < score_findings(&warning));
        assert_eq!(score_findings(&info), 100);
        assert_eq!(distinct_defect_count(&info), 0);
    }

    fn checked(html: &str) -> Vec<HtmlConformFinding> {
        findings_from(html_conform::check(html).unwrap().to_report())
    }

    /// #1396: whether a hash matches is not evaluated; that is a note, not a
    /// failure.
    #[test]
    fn hash_based_meta_csp_costs_nothing() {
        let findings = checked(
            r#"<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>CSP</title>
<meta http-equiv="content-security-policy" content="default-src 'self'; script-src 'self' 'sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU='">
<script>document.documentElement.dataset.ready='1'</script></head><body><h1>CSP</h1></body></html>"#,
        );
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].severity, "info");
        assert_eq!(score_findings(&findings), 100);
    }

    /// #1407: `lists/role-redundant` judges `role="list"` by the computed style.
    #[test]
    fn role_list_is_left_to_the_accessibility_rule() {
        let findings = checked(
            r#"<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>List</title></head>
<body><h1>List</h1><ul role="list"><li>One</li></ul></body></html>"#,
        );
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn clean_page_scores_full_marks() {
        assert_eq!(score_findings(&[]), 100);
        assert_eq!(distinct_defect_count(&[]), 0);
    }

    #[test]
    fn score_floors_at_zero() {
        let findings: Vec<_> = (0..200)
            .map(|i| finding("schema.html5", "error", &format!("defect number {i}")))
            .collect();
        assert_eq!(score_findings(&findings), 0);
    }
}
