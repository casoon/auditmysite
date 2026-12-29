//! Public source-map leak check (#538).
//!
//! Extracts `<script src>`/`<link rel="stylesheet" href>` asset URLs from the
//! audited page's HTML, reads each asset's trailing
//! `//# sourceMappingURL=...` (JS) or `/*# sourceMappingURL=... */` (CSS)
//! comment, and probes whether the referenced `.map` file is itself publicly
//! reachable. A reachable source map is a real information leak (original
//! source, comments, internal file paths) — this only reports presence, not
//! the map's contents. Only files of the page's own site count: the map of a
//! CDN library publishes that library's source.

use std::collections::HashMap;

use html5ever::{parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use tracing::debug;
use url::Url;

use crate::contracts::collection::{reason, Collected};
use crate::model::same_site;

/// Cap on how many JS/CSS assets get their sourceMappingURL checked, largest
/// pages first in document order — bounds probe time on asset-heavy pages.
const MAX_ASSETS_CHECKED: usize = 20;

/// Result of the public source-map leak probe.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceMapLeakAudit {
    /// Number of the site's own JS/CSS assets whose sourceMappingURL comment
    /// was checked
    pub assets_checked: u32,
    /// Assets whose referenced `.map` file is publicly reachable (HTTP 2xx
    /// with a source map as its body)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leaks: Vec<SourceMapLeak>,
}

/// A single publicly reachable source map.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceMapLeak {
    /// The JS/CSS asset that references the map
    pub asset_url: String,
    /// The resolved, publicly reachable source-map URL
    pub map_url: String,
}

/// Probe the page's loaded scripts/stylesheets for publicly reachable source maps.
///
/// Fetches the page HTML itself (independent of any CDP session — this is a
/// pure HTTP check, matching the rest of the security module) to find asset
/// URLs, then probes each asset's own trailing sourceMappingURL comment.
///
/// A page that could not be fetched is no page without leaks; assets that
/// could not be fetched make the check partial (#774).
pub async fn audit_source_maps(page_url: &str) -> Collected<SourceMapLeakAudit> {
    audit_source_maps_trusting(page_url, &[]).await
}

/// [`audit_source_maps`] with the extra trust anchors of
/// [`super::analyze_security_trusting`]; validation stays on.
pub(crate) async fn audit_source_maps_trusting(
    page_url: &str,
    extra_roots: &[reqwest::Certificate],
) -> Collected<SourceMapLeakAudit> {
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(5))
        .timeout(std::time::Duration::from_secs(8))
        .user_agent("auditmysite-probe/1.0");
    for root in extra_roots {
        builder = builder.add_root_certificate(root.clone());
    }
    let Ok(client) = builder.build() else {
        return Collected::Failed(reason::HTTP_REQUEST_FAILED);
    };

    let Ok(page_resp) = client.get(page_url).send().await else {
        return Collected::Failed(reason::HTTP_REQUEST_FAILED);
    };
    // An error page is not the audited document: its (absent) assets say
    // nothing about the page's source maps (#783).
    if !page_resp.status().is_success() {
        return Collected::Failed("http_error_status");
    }
    // The page after redirects: relative URLs and "own site" refer to it.
    let page = page_resp.url().clone();
    let Ok(html) = page_resp.text().await else {
        return Collected::Failed(reason::HTTP_REQUEST_FAILED);
    };

    let asset_urls: Vec<String> = extract_asset_urls(page.as_str(), &html)
        .into_iter()
        .filter(|url| Url::parse(url).is_ok_and(|url| is_own_site(&page, &url)))
        .collect();
    if asset_urls.is_empty() {
        return Collected::Empty(SourceMapLeakAudit::default());
    }

    let mut audit = SourceMapLeakAudit::default();
    let mut unanswered = 0usize;
    for asset_url in asset_urls.iter().take(MAX_ASSETS_CHECKED) {
        let Ok(resp) = client.get(asset_url).send().await else {
            unanswered += 1;
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(body) = resp.text().await else {
            continue;
        };
        audit.assets_checked += 1;

        let Some(map_ref) = extract_source_mapping_url(&body) else {
            continue;
        };
        // Inline (data:) source maps carry the map itself, not a reference —
        // nothing reachable over HTTP to leak.
        if map_ref.starts_with("data:") {
            continue;
        }
        let Some(map_url) = Url::parse(asset_url)
            .ok()
            .and_then(|base| base.join(&map_ref).ok())
            .filter(|map_url| is_own_site(&page, map_url))
        else {
            continue;
        };

        // An unanswered map probe is no evidence the map is private.
        let Ok(map_resp) = client.get(map_url.as_str()).send().await else {
            unanswered += 1;
            continue;
        };
        if !map_resp.status().is_success() {
            continue;
        }
        let Ok(map_body) = map_resp.text().await else {
            unanswered += 1;
            continue;
        };
        if is_source_map(&map_body) {
            debug!("Public source map leak: {} -> {}", asset_url, map_url);
            audit.leaks.push(SourceMapLeak {
                asset_url: asset_url.clone(),
                map_url: map_url.to_string(),
            });
        }
    }

    sourcemap_outcome(audit, unanswered)
}

/// Whether `url` lies on the site of `page` (same registrable domain).
fn is_own_site(page: &Url, url: &Url) -> bool {
    match (page.host_str(), url.host_str()) {
        (Some(page), Some(other)) => same_site(page, other),
        _ => false,
    }
}

/// Whether `body` is a source map (ECMA-426): a JSON object with `version` and
/// either `sources` and `mappings` or, for an indexed map, `sections`. A
/// single-page app answers any `.map` URL with 200 and its HTML shell. The
/// format allows one line starting with `)]}'` in front.
fn is_source_map(body: &str) -> bool {
    let json = match body.strip_prefix(")]}'") {
        Some(rest) => rest.split_once('\n').map_or("", |(_, json)| json),
        None => body,
    };
    serde_json::from_str::<HashMap<String, IgnoredAny>>(json).is_ok_and(|map| {
        let has = |key: &str| map.contains_key(key);
        has("version") && (has("sections") || (has("sources") && has("mappings")))
    })
}

#[cfg(test)]
pub(crate) fn sourcemap_outcome_for_tests(
    audit: SourceMapLeakAudit,
    unanswered: usize,
) -> Collected<SourceMapLeakAudit> {
    sourcemap_outcome(audit, unanswered)
}

/// Every asset answered: measured; some: partial; none: failed.
fn sourcemap_outcome(
    audit: SourceMapLeakAudit,
    unanswered: usize,
) -> Collected<SourceMapLeakAudit> {
    if unanswered == 0 {
        Collected::Measured(audit)
    } else if audit.assets_checked == 0 && audit.leaks.is_empty() {
        Collected::Failed(reason::HTTP_REQUEST_FAILED)
    } else {
        Collected::Partial {
            value: audit,
            gaps: vec!["asset_request"],
        }
    }
}

/// Extract distinct `<script src>` and `<link rel="stylesheet" href>` asset
/// URLs from the page HTML, in document order, resolved against `page_url`.
fn extract_asset_urls(page_url: &str, html: &str) -> Vec<String> {
    let dom: RcDom = parse_document(RcDom::default(), Default::default()).one(html);
    let mut raw = Vec::new();
    collect_asset_hrefs(&dom.document, &mut raw);

    let Ok(base) = Url::parse(page_url) else {
        return Vec::new();
    };
    let mut seen = std::collections::BTreeSet::new();
    raw.into_iter()
        .filter_map(|href| {
            let resolved = base.join(&href).ok()?.to_string();
            seen.insert(resolved.clone()).then_some(resolved)
        })
        .collect()
}

/// Depth-first DOM walk collecting `<script src>` and
/// `<link rel="stylesheet" href>` attribute values, in document order.
/// Iterative: a deeply nested document must not overflow the stack (#783).
fn collect_asset_hrefs(root: &Handle, out: &mut Vec<String>) {
    let mut stack = vec![root.clone()];
    while let Some(handle) = stack.pop() {
        if let NodeData::Element { name, attrs, .. } = &handle.data {
            let tag: &str = &name.local;
            let attrs = attrs.borrow();
            let attr = |attr_name: &str| {
                attrs
                    .iter()
                    .find(|a| (*a.name.local).eq_ignore_ascii_case(attr_name))
                    .map(|a| a.value.to_string())
            };

            if tag.eq_ignore_ascii_case("script") {
                if let Some(src) = attr("src") {
                    if !src.trim().is_empty() {
                        out.push(src);
                    }
                }
            } else if tag.eq_ignore_ascii_case("link") {
                let is_stylesheet = attr("rel")
                    .map(|r| {
                        r.to_ascii_lowercase()
                            .split_whitespace()
                            .any(|t| t == "stylesheet")
                    })
                    .unwrap_or(false);
                if is_stylesheet {
                    if let Some(href) = attr("href") {
                        if !href.trim().is_empty() {
                            out.push(href);
                        }
                    }
                }
            }
        }
        // Reversed, so the first child is popped first.
        stack.extend(handle.children.borrow().iter().rev().cloned());
    }
}

/// Extract the value of a trailing `//# sourceMappingURL=...` (JS) or
/// `/*# sourceMappingURL=... */` (CSS) comment, if present in the asset's
/// last few lines (the comment is conventionally the last line of the file).
fn extract_source_mapping_url(body: &str) -> Option<String> {
    body.lines().rev().take(5).find_map(|line| {
        let line = line.trim();
        let marker = "sourceMappingURL=";
        let idx = line.find(marker)?;
        let rest = &line[idx + marker.len()..];
        let value = rest.trim().trim_end_matches("*/").trim().to_string();
        (!value.is_empty()).then_some(value)
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn deeply_nested_document_does_not_overflow_the_stack() {
        let depth = 20_000;
        let html = format!(
            "<html><body>{}<script src=\"/deep.js\"></script>{}</body></html>",
            "<div>".repeat(depth),
            "</div>".repeat(depth)
        );
        let assets = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || super::extract_asset_urls("https://example.com/", &html))
            .unwrap()
            .join()
            .expect("no stack overflow");
        assert_eq!(assets, vec!["https://example.com/deep.js".to_string()]);
    }

    use super::*;

    #[test]
    fn extract_asset_urls_finds_scripts_and_stylesheets() {
        let html = r#"
            <html><head>
                <link rel="stylesheet" href="/css/app.css">
                <link rel="icon" href="/favicon.ico">
                <script src="/js/app.js"></script>
                <script>console.log("inline")</script>
            </head></html>
        "#;
        let urls = extract_asset_urls("https://example.com/page", html);
        assert_eq!(
            urls,
            vec![
                "https://example.com/css/app.css",
                "https://example.com/js/app.js",
            ]
        );
    }

    #[test]
    fn extract_asset_urls_dedupes() {
        let html = r#"<script src="/js/app.js"></script><script src="/js/app.js"></script>"#;
        let urls = extract_asset_urls("https://example.com/page", html);
        assert_eq!(urls, vec!["https://example.com/js/app.js"]);
    }

    #[test]
    fn extract_source_mapping_url_finds_js_comment() {
        let body = "console.log(1);\n//# sourceMappingURL=app.js.map\n";
        assert_eq!(
            extract_source_mapping_url(body),
            Some("app.js.map".to_string())
        );
    }

    #[test]
    fn extract_source_mapping_url_finds_css_comment() {
        let body = "body{color:red}\n/*# sourceMappingURL=app.css.map */\n";
        assert_eq!(
            extract_source_mapping_url(body),
            Some("app.css.map".to_string())
        );
    }

    #[test]
    fn own_site_is_the_registrable_domain() {
        let own = |page: &str, url: &str| {
            is_own_site(&Url::parse(page).unwrap(), &Url::parse(url).unwrap())
        };
        assert!(own(
            "https://www.example.com/",
            "https://example.com/a.js.map"
        ));
        assert!(own(
            "https://www.example.com/",
            "https://static.example.com/a.js.map"
        ));
        assert!(!own(
            "https://www.example.com/",
            "https://cdn.example.net/a.js.map"
        ));
        assert!(!own("https://a.github.io/", "https://b.github.io/a.js.map"));
        assert!(!own("https://www.example.com/", "data:text/javascript,1"));
    }

    #[test]
    fn a_source_map_is_told_from_any_other_answer() {
        assert!(is_source_map(
            r#"{"version":3,"sources":["a.ts"],"mappings":"AAAA"}"#
        ));
        assert!(is_source_map(r#"{"version":3,"sections":[]}"#));
        assert!(is_source_map(
            ")]}'\n{\"version\":3,\"sources\":[],\"mappings\":\"\"}"
        ));
        for body in [
            "",
            "<!DOCTYPE html><html><body>App</body></html>",
            r#"{"error":"not found"}"#,
            r#"{"version":3}"#,
            r#"{"sources":["a.ts"],"mappings":"AAAA"}"#,
            r#"[3,["a.ts"],"AAAA"]"#,
        ] {
            assert!(!is_source_map(body), "{body}");
        }
    }

    #[test]
    fn extract_source_mapping_url_absent_returns_none() {
        let body = "console.log(1);\n";
        assert_eq!(extract_source_mapping_url(body), None);
    }

    #[test]
    fn extract_source_mapping_url_ignores_inline_data_uri_at_call_site() {
        // The extractor itself doesn't special-case data: — the caller does,
        // so it should still be extracted here.
        let body = "//# sourceMappingURL=data:application/json;base64,abc123\n";
        assert!(extract_source_mapping_url(body)
            .unwrap()
            .starts_with("data:"));
    }
}
