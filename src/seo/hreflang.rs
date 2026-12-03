//! hreflang in one place (#939): the page's `link rel="alternate" hreflang`
//! set is collected once (`js/technical_signals.js`) and judged here with
//! `web_checks::hreflang`; its three findings are technical issues.

use fluent_bundle::FluentValue;

use super::issue::{num, SeoIssue};
use crate::taxonomy::Severity;

/// The judgement of a page's hreflang set.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct HreflangJudgement {
    /// An `x-default` entry is present.
    pub has_x_default: bool,
    /// The set is not empty and does not name the page itself.
    pub missing_self_reference: bool,
    /// Entries whose value is no language code search engines evaluate.
    pub invalid_count: u32,
}

/// Judge the page's hreflang links (`{lang, href}` with resolved hrefs).
/// Nothing is missing or invalid when the page has no links.
pub(super) fn judge(links: &serde_json::Value, page_url: &str) -> HreflangJudgement {
    let alternates: Vec<web_checks::hreflang::Alternate> = links
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| web_checks::hreflang::Alternate {
                    hreflang: item["lang"].as_str().unwrap_or_default().to_string(),
                    href: item["href"].as_str().unwrap_or_default().to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    HreflangJudgement {
        has_x_default: web_checks::hreflang::has_x_default(&alternates),
        missing_self_reference: !alternates.is_empty()
            && !web_checks::hreflang::has_self_reference(&alternates, page_url),
        invalid_count: alternates
            .iter()
            .filter(|a| !web_checks::hreflang::is_valid_code(&a.hreflang))
            .count() as u32,
    }
}

/// The hreflang findings of the technical report.
pub(super) fn issues(t: &super::TechnicalSeo, en: bool) -> Vec<SeoIssue> {
    let mut issues = Vec::new();
    let mut add = |issue_type: &str, severity, key: &str, args: &[(&str, FluentValue)]| {
        issues.push(SeoIssue::localized(issue_type, severity, key, args, en));
    };
    if t.hreflang_invalid_count > 0 {
        add(
            "hreflang_invalid",
            Severity::Medium,
            "seo-technical-hreflang-invalid",
            &[("count", num(t.hreflang_invalid_count))],
        );
    }
    if !t.hreflang.is_empty() && !t.hreflang_has_x_default {
        add(
            "hreflang_no_x_default",
            Severity::Low,
            "seo-technical-hreflang-no-x-default",
            &[],
        );
    }
    if t.hreflang_missing_self_reference {
        add(
            "hreflang_no_self_reference",
            Severity::Low,
            "seo-technical-hreflang-no-self-reference",
            &[],
        );
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn links_of(codes: &[&str]) -> serde_json::Value {
        codes
            .iter()
            .enumerate()
            .map(|(i, code)| json!({"lang": code, "href": format!("https://example.com/{i}")}))
            .collect()
    }

    // Google: every language version names itself under its own language
    // code; `x-default` is no language version.
    #[test]
    fn a_page_naming_itself_only_as_x_default_has_no_self_reference() {
        let links = json!([
            {"lang": "x-default", "href": "https://example.com/"},
            {"lang": "en", "href": "https://example.com/en/"},
        ]);
        let j = judge(&links, "https://example.com/");
        assert!(j.has_x_default);
        assert!(j.missing_self_reference);
    }

    #[test]
    fn a_page_naming_itself_under_its_language_code_is_complete() {
        let links = json!([
            {"lang": "X-Default", "href": "https://example.com/"},
            {"lang": "de-de", "href": "https://example.com/de/"},
        ]);
        let j = judge(&links, "https://example.com/de");
        assert!(j.has_x_default);
        assert!(!j.missing_self_reference);
        assert_eq!(
            judge(&json!([]), "https://example.com/"),
            HreflangJudgement::default()
        );
    }

    // RFC 5646 (BCP 47): language subtags are case-insensitive, an optional
    // four-letter script and a two-letter region follow; Google documents
    // `x-default` besides.
    #[test]
    fn hreflang_codes_follow_bcp_47_case_insensitively() {
        let links = links_of(&[
            "en",
            "de-de",
            "de-DE",
            "zh-Hant-TW",
            "x-default",
            "X-Default",
            "fil",
        ]);
        assert_eq!(judge(&links, "https://example.com/0").invalid_count, 0);
    }

    #[test]
    fn hreflang_codes_that_are_no_language_tags_are_invalid() {
        // underscore separator, one-letter language, region of three letters,
        // empty value, free text
        let links = links_of(&["en_US", "e", "en-USA", "", "english", "de-DE-DE"]);
        assert_eq!(judge(&links, "https://example.com/0").invalid_count, 6);
    }
}
