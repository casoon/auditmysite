//! GitLab Code Quality JSON report export (`-f gitlab`, #1446).
//!
//! Emits a JSON array conforming to the GitLab Code Quality report format
//! (a subset of Code Climate issues). Because audited pages are URLs rather
//! than repository files, `location.path` uses the same relative pseudo-path
//! strategy as the SARIF writer (`audited-pages/<host>/<path>`).

use std::collections::HashMap;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::audit::normalized::NormalizedReport;
use crate::wcag::Severity;

const PSEUDO_PATH_PREFIX: &str = "audited-pages";

#[derive(Debug, Serialize)]
struct GitlabIssue {
    #[serde(rename = "type")]
    issue_type: &'static str,
    check_name: String,
    description: String,
    fingerprint: String,
    severity: &'static str,
    location: GitlabLocation,
}

#[derive(Debug, Serialize)]
struct GitlabLocation {
    path: String,
    lines: GitlabLines,
}

#[derive(Debug, Serialize)]
struct GitlabLines {
    begin: u32,
}

fn map_severity(severity: Severity) -> &'static str {
    match severity {
        Severity::Critical => "blocker",
        Severity::High => "critical",
        Severity::Medium => "major",
        Severity::Low => "minor",
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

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

fn fingerprint(rule_id: &str, url: &str, discriminator: &str, index: usize) -> String {
    let mut hasher = Sha256::new();
    hasher.update(rule_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(url.as_bytes());
    hasher.update(b"\0");
    hasher.update(discriminator.as_bytes());
    let digest = hex(&hasher.finalize());
    if index == 0 {
        digest[..32].to_string()
    } else {
        format!("{}:{index}", &digest[..32])
    }
}

/// Render one or more normalized reports as a GitLab Code Quality JSON array.
pub fn format_gitlab_code_quality(reports: &[&NormalizedReport]) -> anyhow::Result<String> {
    let mut issues = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();

    for report in reports {
        let path = pseudo_path(&report.url);
        for finding in &report.findings {
            let severity = map_severity(finding.severity);
            let push_issue = |issues: &mut Vec<GitlabIssue>,
                              seen: &mut HashMap<String, usize>,
                              selector: &str,
                              message: &str| {
                let discriminator = if selector.is_empty() {
                    message
                } else {
                    selector
                };
                let key = format!("{}\0{}\0{}", finding.rule_id, report.url, discriminator);
                let idx = *seen.entry(key).and_modify(|n| *n += 1).or_insert(0);
                let description = if selector.is_empty() {
                    format!("{}: {}", finding.title, message)
                } else {
                    format!("{} ({}): {}", finding.title, selector, message)
                };
                issues.push(GitlabIssue {
                    issue_type: "issue",
                    check_name: finding.rule_id.clone(),
                    description,
                    fingerprint: fingerprint(&finding.rule_id, &report.url, discriminator, idx),
                    severity,
                    location: GitlabLocation {
                        path: path.clone(),
                        lines: GitlabLines { begin: 1 },
                    },
                });
            };

            if finding.occurrences.is_empty() {
                push_issue(&mut issues, &mut seen, "", &finding.description);
            } else {
                for occ in &finding.occurrences {
                    let selector = occ.selector.as_deref().unwrap_or("");
                    let message = if occ.message.is_empty() {
                        finding.description.as_str()
                    } else {
                        occ.message.as_str()
                    };
                    push_issue(&mut issues, &mut seen, selector, message);
                }
            }
        }
    }

    Ok(serde_json::to_string_pretty(&issues)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditReport;
    use crate::model::WcagLevel;
    use crate::wcag::{Violation, WcagResults};

    #[test]
    fn gitlab_export_emits_valid_code_quality_array() {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "4.1.2",
                "Name, Role, Value",
                WcagLevel::A,
                Severity::Critical,
                "Button has no accessible name",
                "b1",
            )
            .with_rule_id("buttons/name-missing")
            .with_selector("button.submit".to_string()),
        );
        let report = AuditReport::new(
            "https://example.com/contact".to_string(),
            WcagLevel::AA,
            results,
            1,
        );
        let normalized = crate::audit::normalized::normalize(&report).normalized;

        let json = format_gitlab_code_quality(&[&normalized]).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let arr = value.as_array().expect("expected JSON array");
        assert_eq!(arr.len(), 1);
        let item = &arr[0];
        assert_eq!(item["type"], "issue");
        assert_eq!(item["check_name"], "buttons/name-missing");
        assert_eq!(item["severity"], "blocker");
        assert_eq!(
            item["location"]["path"],
            "audited-pages/example.com/contact"
        );
        assert_eq!(item["location"]["lines"]["begin"], 1);
        assert!(!item["fingerprint"].as_str().unwrap().is_empty());
    }
}
