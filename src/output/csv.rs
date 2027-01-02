//! CSV export for spreadsheets and ticket imports (`-f csv`, #1446).
//!
//! Emits one row per occurrence with the columns:
//! `id,rule,criterion,severity,url,selector,message,fix`
//!
//! Every cell is RFC 4180 quoted when needed and guarded against spreadsheet
//! formula injection: any value beginning with `=`, `+`, `-`, `@`, `\t` or `\r`
//! is prefixed with a leading single quote (`'`).

use crate::audit::normalized::NormalizedReport;

/// Header row of the CSV export.
const HEADER: &str = "id,rule,criterion,severity,url,selector,message,fix";

/// Neutralize spreadsheet formula injection (OWASP CSV Injection guidance).
fn neutralize_formula(value: &str) -> String {
    if matches!(
        value.chars().next(),
        Some('=' | '+' | '-' | '@' | '\t' | '\r')
    ) {
        format!("'{value}")
    } else {
        value.to_string()
    }
}

/// Format a single CSV cell per RFC 4180 after formula-injection guarding.
fn csv_cell(value: &str) -> String {
    let safe = neutralize_formula(value);
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

/// Render one or more normalized reports as RFC 4180 CSV with one row per
/// finding occurrence.
pub fn format_csv(reports: &[&NormalizedReport]) -> anyhow::Result<String> {
    let mut out = String::from(HEADER);
    out.push('\n');

    for report in reports {
        for finding in &report.findings {
            let severity = finding.severity.as_str();
            let shared_fix = finding
                .occurrences
                .first()
                .and_then(|o| o.fix_suggestion.as_deref());
            if finding.occurrences.is_empty() {
                let row = [
                    csv_cell(&finding.id),
                    csv_cell(&finding.rule_id),
                    csv_cell(&finding.wcag_criterion),
                    csv_cell(severity),
                    csv_cell(&report.url),
                    csv_cell(""),
                    csv_cell(&finding.description),
                    csv_cell(shared_fix.unwrap_or("")),
                ];
                out.push_str(&row.join(","));
                out.push('\n');
            } else {
                for occ in &finding.occurrences {
                    let selector = occ.selector.as_deref().unwrap_or("");
                    let message = if occ.message.is_empty() {
                        finding.description.as_str()
                    } else {
                        occ.message.as_str()
                    };
                    let fix = occ.fix_suggestion.as_deref().or(shared_fix).unwrap_or("");
                    let row = [
                        csv_cell(&finding.id),
                        csv_cell(&finding.rule_id),
                        csv_cell(&finding.wcag_criterion),
                        csv_cell(severity),
                        csv_cell(&report.url),
                        csv_cell(selector),
                        csv_cell(message),
                        csv_cell(fix),
                    ];
                    out.push_str(&row.join(","));
                    out.push('\n');
                }
            }
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditReport;
    use crate::model::WcagLevel;
    use crate::wcag::{Severity, Violation, WcagResults};

    fn sample_report(message: &str) -> NormalizedReport {
        let mut results = WcagResults::new();
        results.add_violation(
            Violation::new(
                "1.1.1",
                "Non-text Content",
                WcagLevel::A,
                Severity::High,
                message,
                "n1",
            )
            .with_rule_id("images/alt-missing")
            .with_selector("img.hero".to_string()),
        );
        let report = AuditReport::new(
            "https://example.com/".to_string(),
            WcagLevel::AA,
            results,
            1,
        );
        crate::audit::normalized::normalize(&report).normalized
    }

    #[test]
    fn csv_has_header_and_one_row_per_occurrence() {
        let report = sample_report("Image missing alt text");
        let csv = format_csv(&[&report]).unwrap();
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], HEADER);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].contains("images/alt-missing"));
        assert!(lines[1].contains("1.1.1"));
        assert!(lines[1].contains("img.hero"));
        assert!(lines[1].contains("Image missing alt text"));
    }

    #[test]
    fn csv_neutralizes_formula_injection_and_quotes_commas() {
        for payload in [
            "=CMD|'/C calc'!A0",
            "+1+1",
            "-2+3",
            "@SUM(1+1)",
            "\t=1+1",
            "\r=1+1",
        ] {
            let safe = csv_cell(payload);
            let inner = safe.trim_matches('"');
            assert!(
                inner.starts_with('\''),
                "formula payload not neutralized: {payload:?} -> {safe:?}"
            );
        }

        let report = sample_report("=HYPERLINK(\"https://evil.example\",\"click\")");
        let csv = format_csv(&[&report]).unwrap();
        assert!(
            csv.contains("\"'=HYPERLINK(\"\"https://evil.example\"\",\"\"click\"\")\""),
            "{csv}"
        );
    }
}
