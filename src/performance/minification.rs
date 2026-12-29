//! Unminified JavaScript and CSS detection (#111).
//!
//! PerformanceResourceTiming names the JS/CSS resources; the browser hands over
//! the source of each one larger than 10 KB without a `.min.` or `-min.` marker
//! in its URL. Counted are the bytes a minifier removes without touching the
//! code: comments, indentation, line breaks and repeated spaces. From 10 % and
//! 2 KB on the file is reported, with exactly these bytes as the saving. A file
//! whose source cannot be read is not judged. The compression ratio is no
//! evidence: minified CSS reaches 5:1 and more under Brotli (#1435).

use chromiumoxide::Page;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::browser::resource_content::resource_content;
use crate::util::truncate_ellipsis as truncate;

/// A single JS or CSS resource that appears to be unminified.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnminifiedAsset {
    /// Resource URL (truncated to 120 chars)
    pub url: String,
    /// "script" or "css"
    pub kind: String,
    /// Uncompressed size of the resource (bytes)
    pub decoded_bytes: u64,
    /// Compressed transfer size (0 if cached)
    pub transfer_bytes: u64,
    /// Estimated bytes wasted vs. a minified equivalent
    pub savings_bytes: u64,
}

/// JavaScript resource that looks like legacy/polyfill payload for modern browsers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegacyJavascriptAsset {
    /// Resource URL (truncated to 120 chars)
    pub url: String,
    /// Detected legacy/polyfill family.
    pub signature: String,
    /// Decoded size of the resource (bytes)
    pub decoded_bytes: u64,
    /// Compressed transfer size (0 if cached)
    pub transfer_bytes: u64,
    /// Conservative wasted-byte estimate for modern browser delivery.
    pub wasted_bytes: u64,
}

/// Results of the unminified-asset analysis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinificationAnalysis {
    /// JS files that appear to be unminified
    pub unminified_scripts: Vec<UnminifiedAsset>,
    /// CSS files that appear to be unminified
    pub unminified_styles: Vec<UnminifiedAsset>,
    /// Total estimated bytes that could be saved by minifying
    pub total_savings_bytes: u64,
    /// Total number of unminified resources detected
    pub total_unminified_count: u32,
    /// Script resources that look like legacy/polyfill payload.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legacy_scripts: Vec<LegacyJavascriptAsset>,
    /// Conservative estimated bytes wasted by legacy/polyfill payload.
    #[serde(default)]
    pub total_legacy_wasted_bytes: u64,
}

/// Detect unminified JS and CSS resources on the loaded page.
pub async fn analyze_minification(
    page: &Page,
) -> crate::contracts::collection::Collected<MinificationAnalysis> {
    info!("Analyzing unminified JS/CSS assets...");

    let js = include_str!("js/minification.js");
    let entries: Vec<RawEntry> = match crate::contracts::collection::evaluate_js(page, js)
        .await
        .into_measurement()
    {
        Ok(v) => v,
        Err(failure) => return failure,
    };

    let mut unminified_scripts: Vec<UnminifiedAsset> = Vec::new();
    let mut unminified_styles: Vec<UnminifiedAsset> = Vec::new();
    let mut legacy_scripts: Vec<LegacyJavascriptAsset> = Vec::new();
    let mut unread = 0usize;

    for entry in entries {
        let kind = classify_kind(&entry.url, &entry.initiator_type);
        let kind = match kind.as_str() {
            "script" | "css" => kind,
            _ => continue,
        };

        // Skip data: URIs, blobs, and very small resources
        if entry.url.starts_with("data:") || entry.url.starts_with("blob:") {
            continue;
        }
        if entry.decoded_body_size < 10_000 {
            continue;
        }

        if kind == "script" {
            if let Some(signature) = legacy_javascript_signature(&entry.url) {
                let wasted_bytes =
                    legacy_wasted_bytes(entry.decoded_body_size, entry.transfer_size);
                legacy_scripts.push(LegacyJavascriptAsset {
                    url: truncate(&entry.url, 120),
                    signature: signature.to_string(),
                    decoded_bytes: entry.decoded_body_size,
                    transfer_bytes: entry.transfer_size,
                    wasted_bytes,
                });
            }
        }

        // Skip explicitly named minified files
        let url_lower = entry.url.to_lowercase();
        if url_lower.contains(".min.") || url_lower.contains("-min.") {
            continue;
        }

        let Some(source) = resource_content(page, &entry.url).await else {
            unread += 1;
            continue;
        };
        let source = String::from_utf8_lossy(&source);
        let Some(savings_bytes) = minifiable_bytes(&source) else {
            continue;
        };

        let asset = UnminifiedAsset {
            url: truncate(&entry.url, 120),
            kind: kind.clone(),
            decoded_bytes: entry.decoded_body_size,
            transfer_bytes: entry.transfer_size,
            savings_bytes,
        };

        if kind == "script" {
            unminified_scripts.push(asset);
        } else {
            unminified_styles.push(asset);
        }
    }

    // Sort largest savings first
    unminified_scripts.sort_by_key(|a| std::cmp::Reverse(a.savings_bytes));
    unminified_styles.sort_by_key(|a| std::cmp::Reverse(a.savings_bytes));
    legacy_scripts.sort_by_key(|a| std::cmp::Reverse(a.wasted_bytes));

    let total_savings_bytes: u64 = unminified_scripts
        .iter()
        .chain(unminified_styles.iter())
        .map(|a| a.savings_bytes)
        .sum();
    let total_unminified_count = (unminified_scripts.len() + unminified_styles.len()) as u32;
    let total_legacy_wasted_bytes = legacy_scripts.iter().map(|a| a.wasted_bytes).sum();

    info!(
        "Minification: {} unminified resources, {:.1} KB estimated savings, {} legacy/polyfill script(s)",
        total_unminified_count,
        total_savings_bytes as f64 / 1024.0,
        legacy_scripts.len()
    );

    let analysis = MinificationAnalysis {
        unminified_scripts,
        unminified_styles,
        total_savings_bytes,
        total_unminified_count,
        legacy_scripts,
        total_legacy_wasted_bytes,
    };
    if unread > 0 {
        info!("Minification: source of {unread} file(s) not readable, not judged");
    }
    crate::contracts::collection::Collected::Measured(analysis)
}

// ── Helpers ───────────────────────────────────────────────────────────────────

#[derive(Debug, serde::Deserialize)]
struct RawEntry {
    url: String,
    #[serde(rename = "initiatorType")]
    initiator_type: String,
    #[serde(rename = "decodedBodySize")]
    decoded_body_size: u64,
    #[serde(rename = "transferSize")]
    transfer_size: u64,
}

/// Smallest share and size of removable bytes that make a file unminified.
const MIN_REMOVABLE_SHARE: f64 = 0.10;
const MIN_REMOVABLE_BYTES: u64 = 2_048;

/// The bytes minification would remove, or `None` for a minified file.
fn minifiable_bytes(source: &str) -> Option<u64> {
    let removable = removable_bytes(source);
    (removable >= MIN_REMOVABLE_BYTES
        && removable as f64 >= source.len() as f64 * MIN_REMOVABLE_SHARE)
        .then_some(removable)
}

/// Comments, line breaks, indentation and repeated spaces. A comment counts
/// only where one can start (after whitespace or `;`, `{`, `}`, `,`), so `/*`
/// inside a string such as `"image/*"` does not swallow the code after it.
/// License comments (`/*!`) stay, as minifiers keep them.
fn removable_bytes(source: &str) -> u64 {
    let bytes = source.as_bytes();
    let mut removable = 0;
    let mut i = 0;
    while i < bytes.len() {
        let at_boundary = i == 0
            || bytes[i - 1].is_ascii_whitespace()
            || matches!(bytes[i - 1], b';' | b'{' | b'}' | b',');
        if at_boundary && bytes[i..].starts_with(b"/*") && bytes.get(i + 2) != Some(&b'!') {
            if let Some(end) = bytes[i + 2..].windows(2).position(|w| w == b"*/") {
                removable += end + 4;
                i += end + 4;
                continue;
            }
        }
        if at_boundary && bytes[i..].starts_with(b"//") {
            let end = bytes[i..]
                .iter()
                .position(|b| *b == b'\n')
                .unwrap_or(bytes.len() - i);
            removable += end;
            i += end;
            continue;
        }
        if bytes[i].is_ascii_whitespace() {
            let run = bytes[i..]
                .iter()
                .take_while(|b| b.is_ascii_whitespace())
                .count();
            // One separator may have to stay.
            removable += run - 1;
            i += run;
            continue;
        }
        i += 1;
    }
    removable as u64
}

fn classify_kind(url: &str, initiator_type: &str) -> String {
    let url_lower = url.to_lowercase();
    // Font files loaded via CSS @font-face carry initiatorType="css" in
    // PerformanceResourceTiming, but they are not CSS — exclude them first.
    if url_lower.ends_with(".woff2")
        || url_lower.ends_with(".woff")
        || url_lower.ends_with(".ttf")
        || url_lower.ends_with(".eot")
        || url_lower.ends_with(".otf")
    {
        return "other".to_string();
    }
    if initiator_type == "script" || url_lower.ends_with(".js") || url_lower.contains(".js?") {
        "script"
    } else if initiator_type == "css" || url_lower.ends_with(".css") || url_lower.contains(".css?")
    {
        "css"
    } else {
        "other"
    }
    .to_string()
}

fn legacy_javascript_signature(url: &str) -> Option<&'static str> {
    let lower = url.to_ascii_lowercase();
    if lower.contains("core-js") {
        Some("core-js")
    } else if lower.contains("regenerator-runtime") || lower.contains("regeneratorruntime") {
        Some("regenerator-runtime")
    } else if lower.contains("@babel/runtime")
        || lower.contains("babel-polyfill")
        || lower.contains("babel_runtime")
        || lower.contains("babel-runtime")
    {
        Some("babel-runtime")
    } else if lower.contains("polyfill.io")
        || lower.contains("/polyfill")
        || lower.contains("polyfills.")
        || lower.contains("polyfills-")
    {
        Some("polyfill-bundle")
    } else if lower.contains("es5-shim") || lower.contains("es6-shim") {
        Some("es-shim")
    } else {
        None
    }
}

fn legacy_wasted_bytes(decoded_bytes: u64, transfer_bytes: u64) -> u64 {
    if decoded_bytes > 0 {
        decoded_bytes
    } else {
        transfer_bytes
    }
}

/// Counter-cases of this collector (#769): an unread asset list is no fully minified page.
#[cfg(test)]
pub(crate) fn counter_cases() {
    crate::contracts::collection::assert_js_contract::<Vec<RawEntry>>(serde_json::json!([]));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-line stylesheet is minified whatever its compression ratio.
    #[test]
    fn a_minified_file_has_nothing_to_remove() {
        let css = ".a{color:#fff;margin:0 auto}@media (min-width:40rem){.a{padding:1px 2px}}";
        assert_eq!(minifiable_bytes(&css.repeat(3_000)), None);
        let js = "fetch(u,{headers:{accept:\"image/*\"}}).then(r=>r.ok?r.json():null);";
        assert_eq!(minifiable_bytes(&js.repeat(3_000)), None);
        let license = format!("/*! {} */{}", "x".repeat(9_000), css.repeat(200));
        assert_eq!(minifiable_bytes(&license), None);
    }

    #[test]
    fn indentation_and_comments_are_the_saving() {
        let css = "/* Card */\n.card {\n    color: #fff;\n}\n";
        // The comment (10), and all but one character of each whitespace run.
        assert_eq!(removable_bytes(css), 10 + 4);
        let source = css.repeat(500);
        assert_eq!(minifiable_bytes(&source), Some(removable_bytes(&source)));
        let js = "// note\nlet a = 1; // why\n";
        assert_eq!(removable_bytes(js), 7 + 6);
    }

    #[test]
    fn test_classify_kind_script() {
        assert_eq!(
            classify_kind("https://cdn.example.com/app.js", "script"),
            "script"
        );
        assert_eq!(
            classify_kind("https://cdn.example.com/app.js", "other"),
            "script"
        );
    }

    #[test]
    fn test_classify_kind_css() {
        assert_eq!(
            classify_kind("https://cdn.example.com/style.css", "css"),
            "css"
        );
        assert_eq!(
            classify_kind("https://cdn.example.com/style.css", "other"),
            "css"
        );
    }

    #[test]
    fn test_classify_kind_other() {
        assert_eq!(
            classify_kind("https://cdn.example.com/image.png", "img"),
            "other"
        );
    }

    #[test]
    fn test_legacy_javascript_signature() {
        assert_eq!(
            legacy_javascript_signature("https://cdn.example.com/core-js/3.37/index.min.js"),
            Some("core-js")
        );
        assert_eq!(
            legacy_javascript_signature("https://cdn.example.com/regenerator-runtime/runtime.js"),
            Some("regenerator-runtime")
        );
        assert_eq!(
            legacy_javascript_signature("https://polyfill.io/v3/polyfill.min.js"),
            Some("polyfill-bundle")
        );
        assert_eq!(
            legacy_javascript_signature("https://cdn.example.com/app.modern.js"),
            None
        );
        // Regression: a generic bundler-produced chunk literally named
        // "core.min.js" is not a signature of the core-js polyfill package.
        assert_eq!(
            legacy_javascript_signature("https://cdn.example.com/assets/core.min.js"),
            None
        );
    }

    #[test]
    fn test_legacy_wasted_bytes_prefers_decoded_size() {
        assert_eq!(legacy_wasted_bytes(120_000, 30_000), 120_000);
        assert_eq!(legacy_wasted_bytes(0, 30_000), 30_000);
    }

    #[test]
    fn test_truncate() {
        let long = "a".repeat(200);
        let result = truncate(&long, 120);
        assert!(result.len() <= 123); // 120 chars + "…"
    }
}
