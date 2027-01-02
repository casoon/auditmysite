//! Content weight analyzer
//!
//! Analyzes page resources by type and provides optimization recommendations.

use std::collections::HashMap;

use chromiumoxide::cdp::browser_protocol::page::GetResourceTreeParams;
use chromiumoxide::Page;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

/// Content weight analysis results
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentWeight {
    /// Total page size in bytes
    pub total_bytes: u64,
    /// Total transfer size (compressed) in bytes
    pub transfer_bytes: u64,
    /// Breakdown by resource type
    pub breakdown: ResourceBreakdown,
    /// Number of requests
    pub request_count: u32,
    /// Estimated carbon footprint for one page view based on transfer bytes.
    #[serde(default)]
    pub carbon: CarbonEstimate,
    /// Optimization recommendations
    pub recommendations: Vec<String>,
}

/// Carbon estimate from the transferred bytes (Sustainable Web Design Model v4).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CarbonEstimate {
    /// Estimated grams CO₂e for one page view.
    pub grams_co2e_per_view: f64,
    /// Human-readable efficiency rating.
    pub rating: String,
    /// Model description used for the estimate.
    pub model: String,
}

impl CarbonEstimate {
    /// Formats `grams_co2e_per_view` for display. Truncating a genuinely small
    /// but nonzero footprint to two decimals reads as "0.00 g" — i.e. "no
    /// footprint" — rather than "very small footprint" (same failure class as
    /// the root-cause share-percentage truncation, see
    /// `output/pdf/single_report.rs`). Near-zero values get a "< 0.01"
    /// qualifier instead; all other values keep the normal two-decimal format.
    pub fn format_grams(&self) -> String {
        if self.grams_co2e_per_view > 0.0 && self.grams_co2e_per_view < 0.005 {
            "< 0.01".to_string()
        } else {
            format!("{:.2}", self.grams_co2e_per_view)
        }
    }
}

/// Resource breakdown by type
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResourceBreakdown {
    /// HTML documents
    pub html: ResourceStats,
    /// CSS stylesheets
    pub css: ResourceStats,
    /// JavaScript files
    pub javascript: ResourceStats,
    /// Images (all formats)
    pub images: ResourceStats,
    /// Fonts
    pub fonts: ResourceStats,
    /// Media (video/audio)
    pub media: ResourceStats,
    /// Other resources
    pub other: ResourceStats,
}

/// Statistics for a resource type
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResourceStats {
    /// Number of resources
    pub count: u32,
    /// Total size in bytes
    pub bytes: u64,
    /// Transfer size (compressed) in bytes
    pub transfer_bytes: u64,
    /// Largest resource size
    pub largest_bytes: u64,
    /// Largest resource URL
    pub largest_url: Option<String>,
}

impl ContentWeight {
    /// Get compression ratio (transfer/total)
    pub fn compression_ratio(&self) -> f64 {
        if self.total_bytes == 0 {
            1.0
        } else {
            self.transfer_bytes as f64 / self.total_bytes as f64
        }
    }

    /// Check if page is considered "heavy"
    pub fn is_heavy(&self) -> bool {
        // > 3MB total is considered heavy
        self.total_bytes > 3_000_000
    }

    /// Get formatted total size
    pub fn formatted_total(&self) -> String {
        format_bytes(self.total_bytes)
    }

    /// Get formatted transfer size
    pub fn formatted_transfer(&self) -> String {
        format_bytes(self.transfer_bytes)
    }
}

/// Format bytes as human-readable string
pub(super) fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1_000 {
        format!("{:.1} KB", bytes as f64 / 1_000.0)
    } else {
        format!("{} B", bytes)
    }
}

/// Analyze content weight of a page
///
/// # Arguments
/// * `page` - The chromiumoxide Page to analyze
///
/// # Returns
/// * `Ok(ContentWeight)` - The analysis results
/// * `Err(AuditError)` - If analysis fails
pub async fn analyze_content_weight(
    page: &Page,
) -> crate::contracts::collection::Collected<ContentWeight> {
    info!("Analyzing content weight...");

    // Get resource timing entries via JavaScript.
    // Include the navigation entry (main HTML document) which is not in 'resource' entries.
    let js_code = include_str!("js/content_weight.js");

    let resources: Vec<ResourceEntry> =
        match crate::contracts::collection::evaluate_js(page, js_code)
            .await
            .into_measurement()
        {
            Ok(v) => v,
            Err(failure) => return failure,
        };

    let mime_types = mime_types_by_url(page).await;

    let mut breakdown = ResourceBreakdown::default();
    let mut total_bytes: u64 = 0;
    let mut transfer_bytes: u64 = 0;
    let mut request_count: u32 = 0;

    for resource in &resources {
        request_count += 1;
        // decodedBodySize is 0 for cached resources and some font/image types;
        // fall back to transferSize so the breakdown doesn't silently show zero.
        let effective_size = if resource.decoded_size > 0 {
            resource.decoded_size
        } else {
            resource.transfer_size
        };
        total_bytes += effective_size;
        transfer_bytes += resource.transfer_size;

        let mime_type = if resource.mime_type.is_empty() {
            mime_types.get(&resource.name).map_or("", String::as_str)
        } else {
            &resource.mime_type
        };
        let stats = match categorize_resource(&resource.name, mime_type, &resource.resource_type) {
            ResourceCategory::Html => &mut breakdown.html,
            ResourceCategory::Css => &mut breakdown.css,
            ResourceCategory::JavaScript => &mut breakdown.javascript,
            ResourceCategory::Image => &mut breakdown.images,
            ResourceCategory::Font => &mut breakdown.fonts,
            ResourceCategory::Media => &mut breakdown.media,
            ResourceCategory::Other => &mut breakdown.other,
        };

        stats.count += 1;
        stats.bytes += effective_size;
        stats.transfer_bytes += resource.transfer_size;

        if effective_size > stats.largest_bytes {
            stats.largest_bytes = effective_size;
            stats.largest_url = Some(truncate_url(&resource.name));
        }
    }

    // Generate recommendations
    let carbon = estimate_carbon(transfer_bytes);
    let recommendations = generate_recommendations(&breakdown, total_bytes, &carbon);

    info!(
        "Content weight: {} total, {} transfer, {} requests",
        format_bytes(total_bytes),
        format_bytes(transfer_bytes),
        request_count
    );

    crate::contracts::collection::Collected::Measured(ContentWeight {
        total_bytes,
        transfer_bytes,
        breakdown,
        request_count,
        carbon,
        recommendations,
    })
}

#[derive(Debug, Deserialize)]
struct ResourceEntry {
    name: String,
    #[serde(rename = "type")]
    resource_type: String,
    #[serde(rename = "mimeType")]
    mime_type: String,
    #[serde(rename = "transferSize")]
    transfer_size: u64,
    #[serde(rename = "decodedSize")]
    decoded_size: u64,
}

#[derive(Debug, PartialEq, Eq)]
enum ResourceCategory {
    Html,
    Css,
    JavaScript,
    Image,
    Font,
    Media,
    Other,
}

/// The MIME type of every resource the main frame loaded, by URL. Resource
/// Timing withholds the type of a cross-origin response without CORS; the
/// browser's own resource list has it.
async fn mime_types_by_url(page: &Page) -> HashMap<String, String> {
    match page.execute(GetResourceTreeParams::default()).await {
        Ok(response) => response
            .result
            .frame_tree
            .resources
            .into_iter()
            .map(|r| (r.url, r.mime_type))
            .collect(),
        Err(e) => {
            warn!("Page.getResourceTree failed, sorting cross-origin resources by URL: {e}");
            HashMap::new()
        }
    }
}

/// What the resource is: by its MIME type, else by the extension of its path,
/// else by the element that asked for it. The initiator `css` only says that a
/// stylesheet asked — for an image, a font or another stylesheet.
fn categorize_resource(url: &str, mime_type: &str, initiator_type: &str) -> ResourceCategory {
    if initiator_type == "navigation" {
        return ResourceCategory::Html;
    }
    category_of_mime(mime_type)
        .or_else(|| category_of_path(url))
        .unwrap_or(match initiator_type {
            "script" => ResourceCategory::JavaScript,
            "img" => ResourceCategory::Image,
            _ => ResourceCategory::Other,
        })
}

fn category_of_mime(mime_type: &str) -> Option<ResourceCategory> {
    let mime = mime_type.to_lowercase();
    if mime == "text/css" {
        Some(ResourceCategory::Css)
    } else if mime.contains("javascript") || mime.contains("ecmascript") {
        Some(ResourceCategory::JavaScript)
    } else if mime == "text/html" || mime == "application/xhtml+xml" {
        Some(ResourceCategory::Html)
    } else if mime.starts_with("image/") {
        Some(ResourceCategory::Image)
    } else if mime.contains("font") {
        // `font/woff2`, `application/font-woff`, `application/vnd.ms-fontobject`
        Some(ResourceCategory::Font)
    } else if mime.starts_with("video/") || mime.starts_with("audio/") {
        Some(ResourceCategory::Media)
    } else {
        None
    }
}

fn category_of_path(url: &str) -> Option<ResourceCategory> {
    let path = url.split(['?', '#']).next()?;
    let (_, extension) = path.rsplit('/').next()?.rsplit_once('.')?;
    match extension.to_lowercase().as_str() {
        "css" => Some(ResourceCategory::Css),
        "js" => Some(ResourceCategory::JavaScript),
        "html" | "htm" => Some(ResourceCategory::Html),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "ico" => Some(ResourceCategory::Image),
        "woff" | "woff2" | "ttf" | "otf" | "eot" => Some(ResourceCategory::Font),
        "mp4" | "webm" | "mp3" | "wav" => Some(ResourceCategory::Media),
        _ => None,
    }
}

fn truncate_url(url: &str) -> String {
    crate::util::truncate_url(url, 80)
}

fn generate_recommendations(
    breakdown: &ResourceBreakdown,
    total_bytes: u64,
    carbon: &CarbonEstimate,
) -> Vec<String> {
    let mut recommendations = Vec::new();

    // Check total size
    if total_bytes > 5_000_000 {
        recommendations.push(format!(
            "Page size ({}) exceeds 5MB. Consider lazy loading and code splitting.",
            format_bytes(total_bytes)
        ));
    } else if total_bytes > 3_000_000 {
        recommendations.push(format!(
            "Page size ({}) is heavy. Consider optimizing resources.",
            format_bytes(total_bytes)
        ));
    }

    // Check compression: images, fonts and media are compressed by format and
    // travel at full size, so only the text resources say something.
    let text = [&breakdown.html, &breakdown.css, &breakdown.javascript];
    let text_bytes: u64 = text.iter().map(|s| s.bytes).sum();
    let text_transfer: u64 = text.iter().map(|s| s.transfer_bytes).sum();
    if text_transfer as f64 > text_bytes as f64 * 0.8 {
        recommendations.push("Enable gzip/brotli compression for text resources.".to_string());
    }

    // Check JavaScript
    if breakdown.javascript.bytes > 1_000_000 {
        recommendations.push(format!(
            "JavaScript ({}) is large. Consider code splitting and tree shaking.",
            format_bytes(breakdown.javascript.bytes)
        ));
    }

    // Check images
    if breakdown.images.bytes > 2_000_000 {
        recommendations.push(format!(
            "Images ({}) are heavy. Use WebP format and responsive images.",
            format_bytes(breakdown.images.bytes)
        ));
    }

    // Check CSS
    if breakdown.css.bytes > 500_000 {
        recommendations.push(format!(
            "CSS ({}) is large. Remove unused styles and consider critical CSS.",
            format_bytes(breakdown.css.bytes)
        ));
    }

    // Check fonts
    if breakdown.fonts.count > 3 {
        recommendations.push(format!(
            "Using {} font files. Consider reducing font variations.",
            breakdown.fonts.count
        ));
    }

    // Check request count
    if breakdown.javascript.count + breakdown.css.count > 20 {
        recommendations
            .push("Many JS/CSS files. Consider bundling to reduce HTTP requests.".to_string());
    }

    if carbon.rating == "F" {
        recommendations.push(format!(
            "Estimated carbon footprint is {} g CO2e per view ({}). Reduce transfer bytes to improve sustainability.",
            carbon.format_grams(), carbon.rating
        ));
    }

    recommendations
}

pub(super) fn estimate_carbon(transfer_bytes: u64) -> CarbonEstimate {
    // Sustainable Web Design Model, version 4: operational and embodied energy
    // of data centres, networks and devices, times the global grid intensity.
    // Every view counts as a first view on conventional hosting.
    // https://sustainablewebdesign.org/estimating-digital-emissions/
    const KWH_PER_GB: f64 = (0.055 + 0.012) + (0.059 + 0.013) + (0.080 + 0.081);
    const GRAMS_PER_GB: f64 = KWH_PER_GB * 494.0;
    let gb = transfer_bytes as f64 / 1_000_000_000.0;
    let grams = gb * GRAMS_PER_GB;
    CarbonEstimate {
        grams_co2e_per_view: grams,
        rating: carbon_rating(grams).to_string(),
        model: "Sustainable Web Design Model v4 \
                (https://sustainablewebdesign.org/estimating-digital-emissions/): \
                transfer_bytes * 0.3 kWh/GB * 494 gCO2e/kWh"
            .to_string(),
    }
}

/// Digital Carbon Ratings for the model v4 (percentiles of the HTTP Archive).
/// <https://sustainablewebdesign.org/digital-carbon-ratings/>
fn carbon_rating(grams: f64) -> &'static str {
    if grams <= 0.040 {
        "A+"
    } else if grams <= 0.079 {
        "A"
    } else if grams <= 0.145 {
        "B"
    } else if grams <= 0.209 {
        "C"
    } else if grams <= 0.278 {
        "D"
    } else if grams <= 0.359 {
        "E"
    } else {
        "F"
    }
}

/// Counter-cases of this collector (#769): a page whose resource list could not be read is no page of 0 bytes.
#[cfg(test)]
pub(crate) fn counter_cases() {
    crate::contracts::collection::assert_js_contract::<Vec<ResourceEntry>>(serde_json::json!([]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_bytes() {
        assert_eq!(format_bytes(500), "500 B");
        assert_eq!(format_bytes(1500), "1.5 KB");
        assert_eq!(format_bytes(1_500_000), "1.5 MB");
    }

    #[test]
    fn resources_are_sorted_by_mime_type_then_path_then_initiator() {
        use ResourceCategory::*;
        for (url, mime_type, initiator, expected) in [
            // The MIME type decides, whatever asked for it or the URL says.
            ("https://x.test/", "text/html", "navigation", Html),
            ("https://x.test/bg?w=2", "image/png", "css", Image),
            ("https://x.test/bg.png", "image/png", "css", Image),
            ("https://x.test/css2?family=A", "text/css", "css", Css),
            ("https://x.test/css2?family=A", "text/css", "link", Css),
            ("https://x.test/f?id=1", "font/woff2", "css", Font),
            ("https://x.test/f", "application/font-woff", "css", Font),
            ("https://x.test/app", "text/javascript", "link", JavaScript),
            ("https://x.test/v", "video/mp4", "video", Media),
            ("https://x.test/img.php", "image/jpeg", "img", Image),
            // Without one the path, without query and fragment.
            ("https://x.test/style.css?ver=1", "", "link", Css),
            ("https://x.test/style.css#a", "", "css", Css),
            ("https://x.test/app.js?v=2", "", "link", JavaScript),
            ("https://x.test/bg.PNG?x=a.css", "", "css", Image),
            ("https://x.test/fa.woff2?v=4.7", "", "css", Font),
            ("https://x.test/f", "application/octet-stream", "css", Other),
            (
                "https://x.test/f.ttf",
                "application/octet-stream",
                "css",
                Font,
            ),
            // Without either the element that asked.
            ("https://x.test/gtag?id=1", "", "script", JavaScript),
            ("https://x.test/pixel", "", "img", Image),
            ("https://x.test/bg", "", "css", Other),
            (
                "https://x.test/api?f=a.js",
                "application/json",
                "fetch",
                Other,
            ),
        ] {
            assert_eq!(
                categorize_resource(url, mime_type, initiator),
                expected,
                "{url} {mime_type} {initiator}"
            );
        }
    }

    /// Uncompressed images do not make compressed text look uncompressed; text
    /// sent uncompressed is still reported.
    #[test]
    fn missing_compression_is_judged_by_the_text_resources() {
        let advised = |css_transfer: u64| {
            let breakdown = ResourceBreakdown {
                css: ResourceStats {
                    bytes: 100_000,
                    transfer_bytes: css_transfer,
                    ..Default::default()
                },
                images: ResourceStats {
                    bytes: 1_000_000,
                    transfer_bytes: 1_000_300,
                    ..Default::default()
                },
                ..Default::default()
            };
            generate_recommendations(&breakdown, 1_100_000, &CarbonEstimate::default())
                .iter()
                .any(|r| r.contains("gzip"))
        };
        assert!(!advised(20_300));
        assert!(advised(100_300));
    }

    #[test]
    fn test_content_weight_compression_ratio() {
        let weight = ContentWeight {
            total_bytes: 1000,
            transfer_bytes: 300,
            breakdown: ResourceBreakdown::default(),
            request_count: 5,
            carbon: crate::performance::CarbonEstimate::default(),
            recommendations: vec![],
        };

        assert!((weight.compression_ratio() - 0.3).abs() < 0.001);
    }

    #[test]
    fn test_estimate_carbon_from_transfer_bytes() {
        let estimate = estimate_carbon(1_000_000_000);

        assert!((estimate.grams_co2e_per_view - 148.2).abs() < 0.01);
        assert_eq!(estimate.rating, "F");
        assert_eq!(
            estimate.model,
            "Sustainable Web Design Model v4 \
             (https://sustainablewebdesign.org/estimating-digital-emissions/): \
             transfer_bytes * 0.3 kWh/GB * 494 gCO2e/kWh"
        );
    }

    #[test]
    fn test_carbon_rating_for_light_page() {
        let estimate = estimate_carbon(100_000);

        assert_eq!(estimate.rating, "A+");
        assert!(estimate.grams_co2e_per_view < 0.1);
    }

    #[test]
    fn test_format_grams_discloses_near_zero_instead_of_truncating() {
        let near_zero = CarbonEstimate {
            grams_co2e_per_view: 0.003,
            rating: "A+".to_string(),
            model: String::new(),
        };
        assert_eq!(near_zero.format_grams(), "< 0.01");

        let normal = CarbonEstimate {
            grams_co2e_per_view: 0.42,
            rating: "A".to_string(),
            model: String::new(),
        };
        assert_eq!(normal.format_grams(), "0.42");

        let zero = CarbonEstimate {
            grams_co2e_per_view: 0.0,
            rating: "A+".to_string(),
            model: String::new(),
        };
        assert_eq!(zero.format_grams(), "0.00");
    }

    #[test]
    fn test_is_heavy() {
        let light = ContentWeight {
            total_bytes: 1_000_000,
            transfer_bytes: 500_000,
            breakdown: ResourceBreakdown::default(),
            request_count: 10,
            carbon: crate::performance::CarbonEstimate::default(),
            recommendations: vec![],
        };
        assert!(!light.is_heavy());

        let heavy = ContentWeight {
            total_bytes: 5_000_000,
            transfer_bytes: 3_000_000,
            breakdown: ResourceBreakdown::default(),
            request_count: 50,
            carbon: crate::performance::CarbonEstimate::default(),
            recommendations: vec![],
        };
        assert!(heavy.is_heavy());
    }
}
