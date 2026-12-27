//! SARIF 2.1.0 output for GitHub Code Scanning and other SARIF consumers.
//!
//! # Location strategy (#977)
//!
//! An audited page is a URL, not a file in a repository, and no finding
//! carries a source position (line, column): the browser reports elements by
//! selector. This writer therefore never invents a `region`. Each result is
//! located like this:
//!
//! - `physicalLocation.artifactLocation.uri` is a **relative pseudo-path**
//!   derived from the page URL (`audited-pages/<host>/<path>`, see
//!   `pseudo_path`). GitHub resolves absolute URIs against the checkout's
//!   `file://` root and rejects a root with a different scheme, so an `https://`
//!   URI would risk the whole upload; a relative path cannot. It matches no
//!   committed file, so GitHub lists the alert without a code view.
//! - The audited URL itself stays in `run.artifacts[].description`, in
//!   `properties.pageUrl` and in the fingerprint.
//! - The element is a `logicalLocations` entry (`kind: element`, the CSS
//!   selector) and part of the message.
//!
//! # Fingerprints
//!
//! Every result carries `partialFingerprints`. `auditmysite/v1` holds
//! `SHA-256(rule_id NUL page_url NUL kind NUL value)` as 32 hex digits plus
//! `:<n>`; `primaryLocationLineHash` repeats it because that is the only key
//! GitHub reads. `page_url` is the URL without fragment; `kind`/`value` is the
//! selector when the occurrence has one, else the whitespace-normalised
//! message. The selector wins over the message because messages carry measured
//! values (a contrast ratio) that change when the page is only edited. `n`
//! counts results with an identical hash in one run, in report order, so equal
//! hashes stay distinct.
//!
//! # Not run
//!
//! A check that did not run is no result. Rules that were disabled, lacked a
//! capability or errored, and modules that failed, were skipped or only ran
//! partially, are listed in `invocations[].toolExecutionNotifications`.

use std::collections::{HashMap, HashSet};

use a11y_report::sarif::{Artifact, Level, Notification, RuleMetadata, SarifBuilder};
use a11y_report::{Finding, Location};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::audit::finding_contract::FindingOutcome;
use crate::audit::normalized::{NormalizedFinding, NormalizedReport, OccurrenceDetail};
use crate::audit::ExecutionStatus;
use crate::wcag::{NotRun, Severity};

/// Key of the documented fingerprint; bump the suffix when the derivation changes.
const FINGERPRINT_KEY: &str = "auditmysite/v1";
/// The key GitHub Code Scanning reads for de-duplication across runs.
const GITHUB_FINGERPRINT_KEY: &str = "primaryLocationLineHash";
const PSEUDO_PATH_PREFIX: &str = "audited-pages";

/// A heuristic finding is never presented as a confirmed defect, so it is
/// capped at `note`.
fn result_level(finding: &NormalizedFinding) -> Level {
    match (finding.contract.outcome, finding.severity) {
        (FindingOutcome::Fail, Severity::Critical | Severity::High) => Level::Error,
        (FindingOutcome::Fail, Severity::Medium) => Level::Warning,
        (FindingOutcome::Fail, Severity::Low)
        | (FindingOutcome::Review | FindingOutcome::Policy | FindingOutcome::Hint, _) => {
            Level::Note
        }
    }
}

/// The audited URL without fragment, scheme and host in canonical form.
fn normalize_url(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(mut parsed) => {
            parsed.set_fragment(None);
            parsed.to_string()
        }
        Err(_) => url.trim().to_string(),
    }
}

/// The relative pseudo-path a page is reported under:
/// `audited-pages/<host>[:port]/<path>`. An empty path or one ending in `/`
/// gets `index`; a query string becomes `__q-<8 hex>` of its SHA-256, so two
/// URLs that differ only in the query stay two artifacts.
fn pseudo_path(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url) else {
        let cleaned: String = url
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        return format!("{PSEUDO_PATH_PREFIX}/{cleaned}");
    };
    let mut host = parsed.host_str().unwrap_or("unknown-host").to_string();
    if let Some(port) = parsed.port() {
        host = format!("{host}-{port}");
    }
    let mut path = parsed.path().trim_start_matches('/').to_string();
    if path.is_empty() || path.ends_with('/') {
        path.push_str("index");
    }
    let mut out = format!("{PSEUDO_PATH_PREFIX}/{host}/{path}");
    if let Some(query) = parsed.query() {
        let digest = hex(&Sha256::digest(query.as_bytes()));
        out.push_str(&format!("__q-{}", &digest[..8]));
    }
    out
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// See the module docs: SHA-256 over rule, page, and selector-or-message.
fn fingerprint_hash(
    rule_id: &str,
    page_url: &str,
    selector: Option<&str>,
    message: &str,
) -> String {
    let (kind, value) = match selector {
        Some(selector) => ("selector", selector.trim().to_string()),
        None => ("message", collapse_whitespace(message)),
    };
    let mut hasher = Sha256::new();
    for part in [rule_id, page_url, kind, value.as_str()] {
        hasher.update(part.as_bytes());
        hasher.update([0u8]);
    }
    hex(&hasher.finalize())[..32].to_string()
}

/// Lowercase hex of a digest (`sha2` 0.11 digests no longer implement `LowerHex`).
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn precision(confidence: &str) -> Option<String> {
    match confidence {
        "very_high" | "high" | "medium" | "low" => Some(confidence.replace('_', "-")),
        _ => None,
    }
}

fn rule_metadata(finding: &NormalizedFinding) -> RuleMetadata {
    let help = finding
        .occurrences
        .iter()
        .find_map(|o| o.fix_suggestion.clone())
        .unwrap_or_else(|| finding.description.clone());
    let mut rule = RuleMetadata::new()
        .with_name(&finding.title)
        .with_short_description(&finding.title)
        .with_full_description(&finding.description)
        .with_help(help)
        .with_default_level(result_level(finding))
        .with_tags([finding.category().to_string(), finding.dimension.clone()]);
    if let Some(uri) = &finding.help_url {
        rule = rule.with_help_uri(uri);
    }
    if !finding.wcag_criterion.is_empty() {
        rule = rule.with_property("wcagCriterion", finding.wcag_criterion.clone());
    }
    if let Some(precision) = precision(&finding.confidence) {
        rule = rule.with_property("precision", precision);
    }
    rule
}

fn not_run_notifications(report: &NormalizedReport, page_url: &str) -> Vec<Notification> {
    let notification = |level, kind: &str, text: String, status: &str| {
        Notification::new(level, kind, text)
            .at(page_location(page_url))
            .with_property("pageUrl", page_url)
            .with_property("status", status)
    };
    let mut out = Vec::new();
    for run in &report.rule_outcomes {
        let Some(not_run) = run.not_run else { continue };
        let (level, status) = match not_run {
            NotRun::Errored => (Level::Error, "errored"),
            NotRun::CapabilityMissing => (Level::Warning, "capability_missing"),
            NotRun::Disabled => (Level::Note, "disabled"),
            // Nothing to check on this page: neither tested nor untested.
            NotRun::NotApplicable => continue,
            _ => (Level::Warning, "not_run"),
        };
        let mut text = format!("Rule {} did not run on {page_url} ({status})", run.rule_id);
        if let Some(reason) = &run.reason {
            text.push_str(&format!(": {reason}"));
        }
        let mut n = notification(level, "auditmysite.rule_not_run", text, status)
            .with_rule_id(&run.rule_id);
        if let Some(viewport) = &run.viewport {
            n = n.with_property("viewport", viewport.clone());
        }
        out.push(n);
    }
    for run in &report.execution.module_runs {
        let (level, status) = match run.status {
            ExecutionStatus::Failed => (Level::Error, "failed"),
            ExecutionStatus::Partial => (Level::Warning, "partial"),
            ExecutionStatus::Skipped => (Level::Note, "skipped"),
            _ => continue,
        };
        let mut text = format!("Module {} was {status} on {page_url}", run.module);
        if let Some(message) = run.message.as_deref().or(run.reason_code.as_deref()) {
            text.push_str(&format!(": {message}"));
        }
        out.push(notification(
            level,
            "auditmysite.module_not_run",
            text,
            status,
        ));
    }
    out
}

fn page_location(page_url: &str) -> Location {
    let mut location = Location::default();
    location.url = Some(page_url.to_string());
    location
}

/// What a result carries beyond the shared finding model, attached to the
/// finding (`Finding::extra`) for the callbacks of the builder.
struct ResultFacts {
    level: Level,
    fingerprint: String,
    properties: Map<String, Value>,
}

fn facts(finding: &Finding) -> &ResultFacts {
    finding
        .extra
        .get()
        .expect("every finding is built with its facts")
}

/// Converts normalized findings across one or more pages into a single SARIF
/// 2.1.0 log, for GitHub Code Scanning and other SARIF consumers. The log
/// itself is written by `a11y_report::sarif`; location, fingerprint and
/// not-run handling are described in the module docs.
pub fn format_sarif(reports: &[&NormalizedReport]) -> anyhow::Result<String> {
    for report in reports {
        report.validate()?;
    }
    let mut rules: HashMap<String, RuleMetadata> = HashMap::new();
    for finding in reports.iter().flat_map(|r| &r.findings) {
        rules
            .entry(finding.rule_id.clone())
            .or_insert_with(|| rule_metadata(finding));
    }
    let mut sarif = SarifBuilder::new("auditmysite")
        .version(env!("CARGO_PKG_VERSION"))
        .information_uri("https://github.com/casoon/auditmysite")
        .run_property("locationStrategy", "page-pseudo-path")
        .artifact_uri(|location| location.url.as_deref().map(pseudo_path))
        .rules(|finding| rules[&finding.rule_id].clone())
        .level(|finding| facts(finding).level)
        .result_properties(|finding| facts(finding).properties.clone())
        .fingerprint_with(FINGERPRINT_KEY, |f| facts(f).fingerprint.clone())
        .fingerprint_with(GITHUB_FINGERPRINT_KEY, |f| facts(f).fingerprint.clone());

    let mut seen_hashes: HashMap<String, usize> = HashMap::new();
    let mut seen_pages = HashSet::new();
    for report in reports {
        let page_url = normalize_url(&report.url);
        sarif.artifact(
            Artifact::new(pseudo_path(&page_url))
                .with_description(format!("Audited page {page_url}"))
                .with_role("analysisTarget"),
        );
        // The same page twice in one batch must not report not-run twice.
        if seen_pages.insert(page_url.clone()) {
            for notification in not_run_notifications(report, &page_url) {
                sarif.notification(notification);
            }
        }

        for finding in &report.findings {
            let outcome = match finding.contract.outcome {
                FindingOutcome::Fail => "fail",
                FindingOutcome::Review => "review",
                FindingOutcome::Policy => "policy",
                FindingOutcome::Hint => "hint",
            };
            // A finding without occurrences is one result for the whole page.
            let whole_page = [OccurrenceDetail {
                message: finding.description.clone(),
                ..Default::default()
            }];
            let occurrences = if finding.occurrences.is_empty() {
                &whole_page[..]
            } else {
                &finding.occurrences[..]
            };
            for occurrence in occurrences {
                let selector = occurrence.selector.as_deref();
                let hash =
                    fingerprint_hash(&finding.rule_id, &page_url, selector, &occurrence.message);
                let n = seen_hashes.entry(hash.clone()).or_insert(0);
                *n += 1;

                let severity = format!("{:?}", finding.severity).to_lowercase();
                let mut properties = Map::new();
                properties.insert("pageUrl".into(), page_url.clone().into());
                properties.insert("outcome".into(), outcome.into());
                properties.insert("severity".into(), severity.into());
                let mut location = page_location(&page_url);
                let mut text = occurrence.message.clone();
                if let Some(selector) = selector {
                    properties.insert("selector".into(), selector.into());
                    location = location.with_selector(selector);
                    text = format!("{text} (selector: {selector})");
                }
                sarif.finding(
                    &Finding::fail(&finding.rule_id, text)
                        .at(location)
                        .with_extra(ResultFacts {
                            level: result_level(finding),
                            fingerprint: format!("{hash}:{n}"),
                            properties,
                        }),
                );
            }
        }
    }
    Ok(format!("{:#}", sarif.build()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::normalized::normalize;
    use crate::audit::AuditReport;
    use crate::model::WcagLevel;
    use crate::wcag::{Violation, WcagResults};

    fn sample_report(url: &str) -> AuditReport {
        let mut results = WcagResults::new();
        results.add_violation(Violation::new(
            "1.1.1",
            "Images must have alternate text",
            WcagLevel::A,
            Severity::Critical,
            "Image is missing an alt attribute",
            "node-1",
        ));
        AuditReport::new(url.to_string(), WcagLevel::AA, results, 100)
    }

    #[test]
    fn emits_valid_sarif_shape() {
        let report = sample_report("https://example.com");
        let ctx = normalize(&report);
        let sarif = format_sarif(&[&ctx.normalized]).expect("sarif serializes");

        let value: serde_json::Value = serde_json::from_str(&sarif).expect("valid json");
        assert_eq!(value["version"], "2.1.0");
        assert!(value["runs"][0]["tool"]["driver"]["rules"].is_array());
        assert!(value["runs"][0]["results"].is_array());
    }

    /// A rule without its host measurement did not run: a warning
    /// notification with its reason and never a result.
    #[test]
    fn capability_missing_is_a_warning_notification_and_not_a_pass() {
        let mut report = sample_report("https://example.com");
        report.accessibility.wcag_results.rule_outcomes.push(
            crate::wcag::RuleRun::not_run(
                "text-spacing/clipped",
                crate::wcag::NotRun::CapabilityMissing,
            )
            .with_reason("host_measurement_missing"),
        );
        report.accessibility.execution.quality = crate::audit::AuditQuality {
            status: crate::audit::AuditQualityStatus::Partial,
            qualified_results: true,
            failed_rule_checks: 0,
            partial_or_failed_modules: 0,
            reasons: vec!["missing_rule_capabilities:1".to_string()],
        };
        let ctx = normalize(&report);
        let sarif = format_sarif(&[&ctx.normalized]).expect("sarif serializes");
        let value: serde_json::Value = serde_json::from_str(&sarif).expect("valid json");
        let invocation = &value["runs"][0]["invocations"][0];
        let notification = invocation["toolExecutionNotifications"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["associatedRule"]["id"] == "text-spacing/clipped")
            .expect("notification for the rule that did not run");
        assert_eq!(notification["level"], "warning");
        assert_eq!(notification["properties"]["status"], "capability_missing");
        assert!(!value["runs"][0]["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["ruleId"] == "text-spacing/clipped"));
    }

    #[test]
    fn merges_rules_across_multiple_pages() {
        let report_a = sample_report("https://example.com/a");
        let report_b = sample_report("https://example.com/b");
        let ctx_a = normalize(&report_a);
        let ctx_b = normalize(&report_b);

        let sarif =
            format_sarif(&[&ctx_a.normalized, &ctx_b.normalized]).expect("sarif serializes");
        let value: serde_json::Value = serde_json::from_str(&sarif).expect("valid json");

        let uris: Vec<&str> = value["runs"][0]["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                r["locations"][0]["physicalLocation"]["artifactLocation"]["uri"]
                    .as_str()
                    .unwrap()
            })
            .collect();
        assert!(uris.contains(&"audited-pages/example.com/a"));
        assert!(uris.contains(&"audited-pages/example.com/b"));
    }

    #[test]
    fn pseudo_path_shapes() {
        assert_eq!(
            pseudo_path("https://Example.com"),
            "audited-pages/example.com/index"
        );
        assert_eq!(
            pseudo_path("https://example.com/a/b/"),
            "audited-pages/example.com/a/b/index"
        );
        assert_eq!(
            pseudo_path("http://localhost:8080/x#frag"),
            "audited-pages/localhost-8080/x"
        );
        let q1 = pseudo_path("https://example.com/p?a=1");
        let q2 = pseudo_path("https://example.com/p?a=2");
        assert!(q1.starts_with("audited-pages/example.com/p__q-") && q1 != q2);
        assert_eq!(pseudo_path("not a url"), "audited-pages/not-a-url");
    }

    #[test]
    fn fingerprint_ignores_fragment_and_message_noise_when_a_selector_exists() {
        let a = fingerprint_hash(
            "r",
            &normalize_url("https://e.com/#a"),
            Some("img.x"),
            "m 1",
        );
        let b = fingerprint_hash(
            "r",
            &normalize_url("https://e.com/#b"),
            Some("img.x"),
            "m 2",
        );
        assert_eq!(a, b);
        let c = fingerprint_hash("r", "https://e.com/", None, "a  b");
        let d = fingerprint_hash("r", "https://e.com/", None, "a b");
        assert_eq!(c, d, "whitespace is normalised");
        assert_ne!(c, fingerprint_hash("r", "https://e.com/", None, "a c"));
    }
}
