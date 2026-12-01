//! Read-only views over a finished JSON report: summary, pages and findings.
//!
//! Pure functions over [`serde_json::Value`], so the report schema stays the
//! single source of truth and this module never changes a finding or a
//! severity (#1283). Findings and pages come paginated and filtered; the
//! summary is the first call.

use serde_json::{json, Map, Value};

/// Page size limits of [`pages`] and [`findings`].
pub(crate) const DEFAULT_LIMIT: usize = 50;
pub(crate) const MAX_LIMIT: usize = 200;

const SEVERITY_ORDER: [&str; 5] = ["critical", "high", "medium", "low", "info"];

fn severity_rank(severity: &str) -> usize {
    SEVERITY_ORDER
        .iter()
        .position(|s| *s == severity)
        .unwrap_or(SEVERITY_ORDER.len())
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The module a finding belongs to (`contract.domain`).
fn module_of(finding: &Value) -> &str {
    finding
        .pointer("/contract/domain")
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// Verdict, scores, counts and the most frequent rules: the call to make first.
pub(crate) fn summary(report: &Value) -> Value {
    let pages = array(report, "pages");
    let mut severities: Map<String, Value> = Map::new();
    let mut by_rule: std::collections::BTreeMap<String, (usize, String, String)> =
        std::collections::BTreeMap::new();
    for page in pages {
        for finding in array(page, "findings") {
            let count = severities
                .entry(text(finding, "severity").to_string())
                .or_insert_with(|| json!(0));
            *count = json!(count.as_u64().unwrap_or(0) + 1);
            let entry = by_rule
                .entry(text(finding, "rule_id").to_string())
                .or_insert_with(|| {
                    (
                        0,
                        text(finding, "severity").to_string(),
                        text(finding, "title").to_string(),
                    )
                });
            entry.0 += 1;
        }
    }
    let mut top: Vec<_> = by_rule.into_iter().collect();
    top.sort_by(|a, b| {
        severity_rank(&a.1 .1)
            .cmp(&severity_rank(&b.1 .1))
            .then(b.1 .0.cmp(&a.1 .0))
            .then(a.0.cmp(&b.0))
    });
    let top_rules: Vec<Value> = top
        .into_iter()
        .take(10)
        .map(|(rule_id, (pages, severity, title))| {
            json!({"rule_id": rule_id, "severity": severity, "title": title, "pages": pages})
        })
        .collect();

    // Scalar members of the report's own summary (scores, counts), nothing derived.
    let scalars: Map<String, Value> = report
        .get("summary")
        .and_then(Value::as_object)
        .map(|summary| {
            summary
                .iter()
                .filter(|(_, v)| v.is_number() || v.is_string() || v.is_boolean())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        })
        .unwrap_or_default();

    json!({
        "report_type": report.get("report_type"),
        "tool_version": report.get("tool_version"),
        "verdict": report.pointer("/decision/verdict"),
        "verdict_reasons": report.pointer("/decision/reasons"),
        "audit_quality": report.pointer("/audit_quality/status"),
        "page_count": pages.len(),
        "finding_count_by_severity": severities,
        "top_rules": top_rules,
        "summary": scalars,
        "next": "Call get_pages for the page list with module scores, get_findings for filtered findings."
    })
}

fn window(total: usize, offset: usize, limit: Option<usize>) -> (usize, usize) {
    let limit = limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    (offset.min(total), limit)
}

/// Pages with their module scores, in report order.
pub(crate) fn pages(report: &Value, offset: usize, limit: Option<usize>) -> Value {
    let all = array(report, "pages");
    let (offset, limit) = window(all.len(), offset, limit);
    let items: Vec<Value> = all
        .iter()
        .skip(offset)
        .take(limit)
        .map(|page| {
            let scores: Map<String, Value> = array(page, "module_scores")
                .iter()
                .filter_map(|m| Some((text(m, "name").to_string(), m.get("score")?.clone())))
                .collect();
            json!({
                "url": page.get("url"),
                "site_quality_score": page.get("site_quality_score"),
                "grade": page.get("grade"),
                "finding_count": page.get("finding_count"),
                "severity_counts": page.get("severity_counts"),
                "module_scores": scores,
            })
        })
        .collect();
    json!({
        "total": all.len(),
        "offset": offset,
        "limit": limit,
        "next_offset": (offset + items.len() < all.len()).then_some(offset + items.len()),
        "items": items,
    })
}

/// Filters of [`findings`]; every set filter must match.
#[derive(Debug, Default)]
pub(crate) struct FindingFilter {
    pub(crate) module: Option<String>,
    pub(crate) severity: Option<String>,
    pub(crate) rule_id: Option<String>,
    pub(crate) url: Option<String>,
}

/// Findings of all pages, most severe first, filtered and paginated.
pub(crate) fn findings(
    report: &Value,
    filter: &FindingFilter,
    offset: usize,
    limit: Option<usize>,
) -> Value {
    let mut rows: Vec<(&str, &Value)> = Vec::new();
    for page in array(report, "pages") {
        let url = text(page, "url");
        if filter.url.as_deref().is_some_and(|u| !url.contains(u)) {
            continue;
        }
        for finding in array(page, "findings") {
            let matches = filter
                .module
                .as_deref()
                .is_none_or(|m| module_of(finding).eq_ignore_ascii_case(m))
                && filter
                    .severity
                    .as_deref()
                    .is_none_or(|s| text(finding, "severity").eq_ignore_ascii_case(s))
                && filter
                    .rule_id
                    .as_deref()
                    .is_none_or(|r| text(finding, "rule_id").starts_with(r));
            if matches {
                rows.push((url, finding));
            }
        }
    }
    rows.sort_by(|a, b| {
        severity_rank(text(a.1, "severity"))
            .cmp(&severity_rank(text(b.1, "severity")))
            .then(text(a.1, "rule_id").cmp(text(b.1, "rule_id")))
            .then(a.0.cmp(b.0))
    });
    let (offset, limit) = window(rows.len(), offset, limit);
    let items: Vec<Value> = rows
        .iter()
        .skip(offset)
        .take(limit)
        .map(|(url, f)| {
            json!({
                "url": url,
                "rule_id": f.get("rule_id"),
                "module": module_of(f),
                "severity": f.get("severity"),
                "wcag_criterion": f.get("wcag_criterion"),
                "wcag_level": f.get("wcag_level"),
                "title": f.get("title"),
                "description": f.get("description"),
                "user_impact": f.get("user_impact"),
                "occurrence_count": f.get("occurrence_count"),
            })
        })
        .collect();
    json!({
        "total": rows.len(),
        "offset": offset,
        "limit": limit,
        "next_offset": (offset + items.len() < rows.len()).then_some(offset + items.len()),
        "items": items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Value {
        let finding = |rule: &str, severity: &str, domain: &str| {
            json!({"rule_id": rule, "severity": severity, "title": rule,
                   "contract": {"domain": domain}, "occurrence_count": 1})
        };
        json!({
            "report_type": "batch",
            "decision": {"verdict": "fail", "reasons": ["legal_flags: 1"]},
            "audit_quality": {"status": "complete"},
            "summary": {"accessibility_score": 90, "nested": {"a": 1}},
            "pages": [
                {"url": "https://example.com/", "site_quality_score": 80, "grade": "B",
                 "module_scores": [{"name": "Accessibility", "score": 90}],
                 "findings": [
                    finding("contrast/text-insufficient", "high", "accessibility"),
                    finding("seo.meta.title", "low", "seo"),
                 ]},
                {"url": "https://example.com/a", "site_quality_score": 70, "grade": "C",
                 "module_scores": [],
                 "findings": [
                    finding("contrast/text-insufficient", "high", "accessibility"),
                    finding("images/alt-missing", "critical", "accessibility"),
                 ]},
            ]
        })
    }

    #[test]
    fn summary_counts_severities_and_ranks_rules() {
        let s = summary(&report());
        assert_eq!(s["verdict"], "fail");
        assert_eq!(s["page_count"], 2);
        assert_eq!(s["finding_count_by_severity"]["high"], 2);
        assert_eq!(s["top_rules"][0]["rule_id"], "images/alt-missing");
        assert_eq!(s["top_rules"][1]["pages"], 2);
        assert_eq!(s["summary"]["accessibility_score"], 90);
        assert!(s["summary"].get("nested").is_none());
    }

    #[test]
    fn pages_are_paginated_in_report_order() {
        let first = pages(&report(), 0, Some(1));
        assert_eq!(first["total"], 2);
        assert_eq!(first["items"][0]["module_scores"]["Accessibility"], 90);
        assert_eq!(first["next_offset"], 1);
        let last = pages(&report(), 1, Some(1));
        assert_eq!(last["items"][0]["url"], "https://example.com/a");
        assert!(last["next_offset"].is_null());
        assert_eq!(pages(&report(), 99, None)["items"], json!([]));
    }

    #[test]
    fn findings_filter_by_every_field_and_sort_by_severity() {
        let all = findings(&report(), &FindingFilter::default(), 0, None);
        assert_eq!(all["total"], 4);
        assert_eq!(all["items"][0]["severity"], "critical");
        let seo = findings(
            &report(),
            &FindingFilter {
                module: Some("SEO".into()),
                ..Default::default()
            },
            0,
            None,
        );
        assert_eq!(seo["total"], 1);
        let by_url_and_rule = findings(
            &report(),
            &FindingFilter {
                url: Some("/a".into()),
                rule_id: Some("contrast/".into()),
                severity: Some("high".into()),
                ..Default::default()
            },
            0,
            None,
        );
        assert_eq!(by_url_and_rule["total"], 1);
    }

    #[test]
    fn the_limit_is_bounded() {
        assert_eq!(
            findings(&report(), &FindingFilter::default(), 0, Some(0))["limit"],
            1
        );
        assert_eq!(
            findings(&report(), &FindingFilter::default(), 0, Some(10_000))["limit"],
            MAX_LIMIT
        );
    }
}
