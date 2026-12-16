//! Mobile friendliness analysis module
//!
//! Analyzes viewport, touch targets, font sizes, and responsive layout.

#[cfg(test)]
mod issue_texts_export;
#[cfg(test)]
mod issue_texts_guard;

use chromiumoxide::Page;
use fluent_bundle::FluentValue;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::error::Result;
use crate::taxonomy::Severity;

/// Mobile friendliness analysis results
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobileFriendliness {
    /// Overall mobile-friendly score (0-100)
    pub score: u32,
    /// Viewport configuration
    pub viewport: ViewportAnalysis,
    /// Touch target analysis
    pub touch_targets: TouchTargetAnalysis,
    /// Font size analysis
    pub font_sizes: FontSizeAnalysis,
    /// Content sizing
    pub content_sizing: ContentSizing,
    /// Issues found
    pub issues: Vec<MobileIssue>,
}

/// Viewport configuration analysis
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ViewportAnalysis {
    /// Has viewport meta tag
    pub has_viewport: bool,
    /// Viewport content value
    pub viewport_content: Option<String>,
    /// Is properly configured
    pub is_properly_configured: bool,
    /// Uses width=device-width
    pub uses_device_width: bool,
    /// Has initial-scale=1
    pub has_initial_scale: bool,
    /// Is scalable (not user-scalable=no)
    pub is_scalable: bool,
}

/// Touch target analysis
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TouchTargetAnalysis {
    /// Total interactive elements
    pub total_targets: u32,
    /// Targets with adequate size (≥44x44px)
    pub adequate_targets: u32,
    /// Targets too small
    pub small_targets: u32,
    /// Targets too close together
    pub crowded_targets: u32,
    /// Small targets grouped by context (navigation, footer, header, etc.)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub small_by_context: Vec<(String, u32)>,
    /// Sample of small targets with selector + dimensions (up to 10)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub small_target_samples: Vec<SmallTargetSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmallTargetSample {
    pub selector: String,
    pub width: u32,
    pub height: u32,
    pub context: String,
}

/// Font size analysis
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FontSizeAnalysis {
    /// Base font size in pixels
    pub base_font_size: f32,
    /// Smallest font size found
    pub smallest_font_size: f32,
    /// Percentage of text with legible size (≥12px)
    pub legible_percentage: f32,
    /// Uses relative units
    pub uses_relative_units: bool,
    /// Number of interactive elements (a, button, label) with font < 12px
    pub small_interactive_count: u32,
}

/// Content sizing analysis
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContentSizing {
    /// Content fits the device width. Always `false` without a viewport meta
    /// tag: a phone then lays the page out at the 980 px desktop fallback and
    /// zooms it out, so the content fits only by shrinking.
    pub fits_viewport: bool,
    /// Has horizontal scrolling, measured in the layout viewport (980 px wide
    /// when the viewport meta tag is missing, so a missing tag hides it).
    pub has_horizontal_scroll: bool,
    /// Uses responsive images
    pub uses_responsive_images: bool,
    /// Uses media queries
    pub uses_media_queries: bool,
}

/// Mobile friendliness issue
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobileIssue {
    pub category: String,
    pub issue_type: String,
    /// Canonical English, produced by [`mobile_issue_text`] (#406). The PDF
    /// re-derives the localized wording from `kind()` plus `values`.
    pub message: String,
    pub severity: Severity,
    pub impact: String,
    /// Raw values interpolated into the message, so the presentation layer can
    /// rebuild the sentence in another language instead of parsing `message`.
    #[serde(default, skip_serializing_if = "MobileIssueValues::is_empty")]
    pub values: MobileIssueValues,
}

/// The canonical identity of a mobile finding — the single key
/// [`mobile_issue_text`] renders from. Derived from the stored `issue_type` so
/// reports written by older builds keep localizing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MobileIssueKind {
    MissingViewport,
    ImproperViewport,
    NotScalable,
    SmallTargets,
    SmallFonts,
    HorizontalScroll,
}

/// Values interpolated into a mobile message. Every entry is plain data —
/// counts, selectors, measurements — never prose.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MobileIssueValues {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small_target_count: Option<u32>,
    /// Canonical English context keys (`navigation`, `footer`, `form`, …) with
    /// their counts; localized for display by [`mobile_context_label`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub small_by_context: Vec<(String, u32)>,
    /// Up to three `"selector (W×Hpx)"` samples — language-neutral.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub small_target_samples: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smallest_font_px: Option<f32>,
}

impl MobileIssueValues {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl MobileIssue {
    /// `None` for an `issue_type` this build does not know — callers then fall
    /// back to the stored canonical-English `message`.
    pub fn kind(&self) -> Option<MobileIssueKind> {
        use MobileIssueKind::*;
        Some(match self.issue_type.as_str() {
            "missing_viewport" => MissingViewport,
            "improper_viewport" => ImproperViewport,
            "not_scalable" => NotScalable,
            "small_targets" => SmallTargets,
            "small_fonts" => SmallFonts,
            "horizontal_scroll" => HorizontalScroll,
            _ => return None,
        })
    }

    /// The finding's message in the requested language.
    pub fn localized_message(&self, en: bool) -> String {
        match self.kind() {
            Some(kind) => mobile_issue_text(kind, &self.values, en),
            None => self.message.clone(),
        }
    }
}

/// Human label for a touch-target context key: the `mobile-context-*` message
/// of `locales/{en,de}/mobile-issues.ftl`. Unknown keys pass through, so a
/// future context added in the page script degrades to its raw name rather
/// than disappearing.
pub(crate) fn mobile_context_label(context: &str, en: bool) -> String {
    let key = match context {
        "navigation" => "mobile-context-navigation",
        "footer" => "mobile-context-footer",
        "header" => "mobile-context-header",
        "sidebar" => "mobile-context-sidebar",
        "social/utility" => "mobile-context-social-utility",
        "form" => "mobile-context-form",
        "button" => "mobile-context-button",
        "other" => "mobile-context-other",
        _ => return context.to_string(),
    };
    crate::i18n::text(key, en)
}

/// The only source of mobile-finding wording (#406). The analysis layer calls
/// it with `en = true` to bake canonical English into the stored struct; the
/// PDF calls it with the run language. The wording is the `mobile-*` message
/// of `locales/{en,de}/mobile-issues.ftl`.
pub(crate) fn mobile_issue_text(
    kind: MobileIssueKind,
    values: &MobileIssueValues,
    en: bool,
) -> String {
    use MobileIssueKind::*;
    let key = match kind {
        MissingViewport => "mobile-missing-viewport",
        ImproperViewport => "mobile-improper-viewport",
        NotScalable => "mobile-not-scalable",
        SmallTargets => {
            let count = values.small_target_count.unwrap_or(0);
            let list = |key: &str, parts: Vec<String>| {
                if parts.is_empty() {
                    String::new()
                } else {
                    crate::i18n::text_args(
                        key,
                        &[("list", FluentValue::from(parts.join(", ")))],
                        en,
                    )
                }
            };
            let contexts = list(
                "mobile-small-targets-contexts",
                values
                    .small_by_context
                    .iter()
                    .map(|(ctx, n)| format!("{n} {}", mobile_context_label(ctx, en)))
                    .collect(),
            );
            let samples = list(
                "mobile-small-targets-samples",
                values.small_target_samples.clone(),
            );
            return crate::i18n::text_args(
                "mobile-small-targets",
                &[
                    ("count", FluentValue::from(i64::from(count))),
                    ("contexts", FluentValue::from(contexts)),
                    ("samples", FluentValue::from(samples)),
                ],
                en,
            );
        }
        SmallFonts => {
            let smallest = values.smallest_font_px.unwrap_or(0.0);
            let size = crate::i18n::number::decimal(f64::from(smallest), 1, en);
            return crate::i18n::text_args(
                "mobile-small-fonts",
                &[("size", FluentValue::from(size))],
                en,
            );
        }
        HorizontalScroll => "mobile-horizontal-scroll",
    };
    crate::i18n::text(key, en)
}

/// Build a finding with its canonical-English message derived from `kind` —
/// the message is never written by hand at a call site (#406).
fn mobile_issue(
    category: &str,
    kind: MobileIssueKind,
    values: MobileIssueValues,
    severity: Severity,
    impact: impl Into<String>,
) -> MobileIssue {
    let issue_type = match kind {
        MobileIssueKind::MissingViewport => "missing_viewport",
        MobileIssueKind::ImproperViewport => "improper_viewport",
        MobileIssueKind::NotScalable => "not_scalable",
        MobileIssueKind::SmallTargets => "small_targets",
        MobileIssueKind::SmallFonts => "small_fonts",
        MobileIssueKind::HorizontalScroll => "horizontal_scroll",
    };
    MobileIssue {
        category: category.to_string(),
        issue_type: issue_type.to_string(),
        message: mobile_issue_text(kind, &values, true),
        severity,
        impact: impact.into(),
        values,
    }
}

/// The 44x44px finding. It is an ergonomic recommendation: WCAG 2.5.8 (24 px)
/// is charged in Accessibility and this finding is not scored in Mobile (see
/// [`mobile_penalty`]), so its severity is `Low` whatever the count. A count
/// scaled severity read as a HIGH finding next to a Mobile score of 100 and
/// ranked an unscored recommendation among the key measures (#1257).
fn small_targets_issue(touch_targets: &TouchTargetAnalysis) -> Option<MobileIssue> {
    if touch_targets.small_targets == 0 {
        return None;
    }
    Some(mobile_issue(
        "touch_targets",
        MobileIssueKind::SmallTargets,
        MobileIssueValues {
            small_target_count: Some(touch_targets.small_targets),
            small_by_context: touch_targets.small_by_context.clone(),
            small_target_samples: touch_targets
                .small_target_samples
                .iter()
                .take(3)
                .map(|s| format!("{} ({}×{}px)", s.selector, s.width, s.height))
                .collect(),
            ..Default::default()
        },
        Severity::Low,
        "Difficult to tap on mobile devices; the 44x44px measure is an informational recommendation (severity Low, not scored here), WCAG 2.5.8 (24 px) is scored under accessibility, not in this score",
    ))
}

/// Summed penalty of the mobile issues. A locked zoom is the accessibility
/// finding for WCAG 1.4.4 under the same condition, and small targets are WCAG
/// 2.5.8; counting them here as well lowered two weighted modules for one
/// observation (#921). Both stay listed with their measured values.
fn mobile_penalty(issues: &[MobileIssue]) -> u32 {
    issues
        .iter()
        .filter(|issue| !matches!(issue.issue_type.as_str(), "not_scalable" | "small_targets"))
        .map(|issue| match issue.severity {
            Severity::Critical => 20,
            Severity::High => 20,
            Severity::Medium => 10,
            Severity::Low => 5,
        })
        .sum()
}

/// Analyze mobile friendliness of a page
/// Convert the summed issue penalty into a mobile-friendliness score.
///
/// Penalties up to the knee pass through unchanged (scores ≥ 40, so typical
/// one- or two-issue pages are unaffected). Above the knee a square-root curve
/// compresses growth, so a comprehensively mobile-hostile page (no viewport,
/// tiny targets, horizontal scroll, …) stays distinguishable from a merely
/// poor one instead of all collapsing toward zero under linear subtraction.
/// This mirrors the accessibility soft floor; the score never hard-zeros.
fn mobile_score_from_penalty(raw_penalty: u32) -> u32 {
    const KNEE: f32 = 60.0;
    let p = raw_penalty as f32;
    let effective = if p > KNEE {
        KNEE + (p - KNEE).sqrt() * 2.0
    } else {
        p
    };
    (100.0 - effective).round().clamp(5.0, 100.0) as u32
}

/// Highest Mobile score of a page without a viewport meta tag: the top of the
/// `Critical` band (FIVE_BAND, below 40).
const NO_MOBILE_LAYOUT_MAX: f32 = 39.0;

/// The Mobile score of a page's issues.
///
/// A missing viewport meta tag is not one weakness among others: a phone then
/// renders the desktop layout at 980 px and zooms it out, media queries for
/// small screens never match, and the page has no mobile layout at all. A flat
/// 20-point penalty left such a page at 80, "Good". It now maps the score of
/// the remaining issues into the `Critical` band (5 to 39), so the band says
/// what the page does and the other issues still order such pages.
fn mobile_score(issues: &[MobileIssue]) -> u32 {
    let no_mobile_layout = issues
        .iter()
        .any(|issue| issue.kind() == Some(MobileIssueKind::MissingViewport));
    if !no_mobile_layout {
        return mobile_score_from_penalty(mobile_penalty(issues));
    }
    let rest: Vec<MobileIssue> = issues
        .iter()
        .filter(|issue| issue.kind() != Some(MobileIssueKind::MissingViewport))
        .cloned()
        .collect();
    let rest_score = mobile_score_from_penalty(mobile_penalty(&rest)) as f32;
    (rest_score * NO_MOBILE_LAYOUT_MAX / 100.0)
        .round()
        .clamp(5.0, NO_MOBILE_LAYOUT_MAX) as u32
}

/// Viewport, touch targets, font sizes and content width; the mobile score
/// reads all of it.
pub(crate) static MOBILE: crate::contracts::collection::CollectorSpec =
    crate::contracts::collection::CollectorSpec {
        id: "mobile.friendliness",
        module: "mobile",
        method: crate::contracts::collection::CollectionMethod::JavaScript,
        method_version: 1,
        scoring: true,
    };

pub async fn analyze_mobile_friendliness(
    page: &Page,
    log: &crate::contracts::collection::CollectionLog,
) -> Result<MobileFriendliness> {
    info!("Analyzing mobile friendliness...");

    let js_code = include_str!("js/mobile_friendliness.js");

    let parsed = serde_json::Value::Object(
        log.record(
            &MOBILE,
            crate::contracts::collection::evaluate_js::<crate::contracts::collection::JsObject>(
                page, js_code,
            )
            .await,
        )
        .into_result(&MOBILE)?,
    );

    // Parse viewport
    let vp = &parsed["viewport"];
    let viewport_content = vp["content"].as_str().map(String::from);
    let viewport = ViewportAnalysis {
        has_viewport: viewport_content.is_some(),
        viewport_content: viewport_content.clone(),
        uses_device_width: vp["hasDeviceWidth"].as_bool().unwrap_or(false),
        has_initial_scale: vp["hasInitialScale"].as_bool().unwrap_or(false),
        is_scalable: vp["isScalable"].as_bool().unwrap_or(true),
        is_properly_configured: vp["hasDeviceWidth"].as_bool().unwrap_or(false)
            && vp["hasInitialScale"].as_bool().unwrap_or(false),
    };

    // Parse touch targets
    let tt = &parsed["touchTargets"];
    let total_targets = tt["total"].as_u64().unwrap_or(0) as u32;
    let small_targets = tt["small"].as_u64().unwrap_or(0) as u32;
    let small_by_context: Vec<(String, u32)> = tt["smallByContext"]
        .as_object()
        .map(|obj| {
            let mut pairs: Vec<(String, u32)> = obj
                .iter()
                .map(|(k, v)| (k.clone(), v.as_u64().unwrap_or(0) as u32))
                .collect();
            pairs.sort_by_key(|b| std::cmp::Reverse(b.1));
            pairs
        })
        .unwrap_or_default();
    let small_target_samples: Vec<SmallTargetSample> = tt["details"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    Some(SmallTargetSample {
                        selector: item["selector"].as_str()?.to_string(),
                        width: item["width"].as_u64().unwrap_or(0) as u32,
                        height: item["height"].as_u64().unwrap_or(0) as u32,
                        context: item["context"].as_str().unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let touch_targets = TouchTargetAnalysis {
        total_targets,
        adequate_targets: total_targets.saturating_sub(small_targets),
        small_targets,
        crowded_targets: tt["crowded"].as_u64().unwrap_or(0) as u32,
        small_by_context,
        small_target_samples,
    };

    // Parse fonts
    let fonts = &parsed["fonts"];
    let total_count = fonts["totalCount"].as_u64().unwrap_or(1) as f32;
    let legible_count = fonts["legibleCount"].as_u64().unwrap_or(0) as f32;
    let font_sizes = FontSizeAnalysis {
        base_font_size: fonts["base"].as_f64().unwrap_or(16.0) as f32,
        smallest_font_size: fonts["smallest"].as_f64().unwrap_or(16.0) as f32,
        legible_percentage: if total_count > 0.0 {
            (legible_count / total_count) * 100.0
        } else {
            100.0
        },
        uses_relative_units: fonts["usesRelativeUnits"].as_bool().unwrap_or(false),
        small_interactive_count: fonts["smallInteractiveCount"].as_u64().unwrap_or(0) as u32,
    };

    // Parse content sizing
    let content = &parsed["content"];
    let content_sizing = ContentSizing {
        fits_viewport: viewport.has_viewport
            && !content["hasHorizontalScroll"].as_bool().unwrap_or(false),
        has_horizontal_scroll: content["hasHorizontalScroll"].as_bool().unwrap_or(false),
        uses_responsive_images: content["responsiveImages"].as_u64().unwrap_or(0)
            >= content["totalImages"].as_u64().unwrap_or(1) / 2,
        uses_media_queries: content["hasMediaQueries"].as_bool().unwrap_or(false),
    };

    // Generate issues
    let mut issues = Vec::new();

    if !viewport.has_viewport {
        issues.push(mobile_issue(
            "viewport",
            MobileIssueKind::MissingViewport,
            MobileIssueValues::default(),
            Severity::Critical,
            "Mobile browsers lay the page out at the 980 px desktop fallback and zoom it out: the page has no mobile layout",
        ));
    } else if !viewport.is_properly_configured {
        issues.push(mobile_issue(
            "viewport",
            MobileIssueKind::ImproperViewport,
            MobileIssueValues::default(),
            Severity::Medium,
            "Page may not display correctly on all devices",
        ));
    }

    if !viewport.is_scalable {
        issues.push(mobile_issue(
            "viewport",
            MobileIssueKind::NotScalable,
            MobileIssueValues::default(),
            Severity::Critical,
            "Users with visual impairments cannot zoom; counted under accessibility (WCAG 1.4.4), not in this score",
        ));
    }

    if let Some(issue) = small_targets_issue(&touch_targets) {
        issues.push(issue);
    }

    if font_sizes.smallest_font_size < 12.0 {
        let (severity, impact) = if font_sizes.small_interactive_count > 0 {
            (
                Severity::Medium,
                format!(
                    "{} interactive elements (links, buttons, labels) use text below 12px — difficult to read on mobile",
                    font_sizes.small_interactive_count
                ),
            )
        } else {
            (
                Severity::Low,
                "Sub-12px text appears to be decorative only (not on interactive elements) — lower risk".to_string(),
            )
        };
        issues.push(mobile_issue(
            "fonts",
            MobileIssueKind::SmallFonts,
            MobileIssueValues {
                smallest_font_px: Some(font_sizes.smallest_font_size),
                ..Default::default()
            },
            severity,
            impact,
        ));
    }

    // Without the viewport tag the overflow is the missing mobile layout the
    // viewport issue already names; a second finding would count it twice.
    if content_sizing.has_horizontal_scroll && viewport.has_viewport {
        issues.push(mobile_issue(
            "content",
            MobileIssueKind::HorizontalScroll,
            MobileIssueValues::default(),
            Severity::High,
            "Poor mobile user experience",
        ));
    }

    let score = mobile_score(&issues);

    info!(
        "Mobile friendliness: score={}, issues={}",
        score,
        issues.len()
    );

    Ok(MobileFriendliness {
        score,
        viewport,
        touch_targets,
        font_sizes,
        content_sizing,
        issues,
    })
}

/// Counter-cases of [`MOBILE`] (#777): without the script result there is no
/// mobile analysis, not a page without viewport.
#[cfg(test)]
pub(crate) fn counter_cases() {
    crate::contracts::collection::assert_js_contract::<crate::contracts::collection::JsObject>(
        serde_json::json!({"viewport": {}}),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_viewport_analysis_default() {
        let viewport = ViewportAnalysis::default();
        assert!(!viewport.has_viewport);
        assert!(!viewport.is_properly_configured);
    }

    /// #1257: 44x44px targets are a recommendation that no score charges (2.5.8
    /// is charged in Accessibility at 24 px), so the finding is `Low` at any
    /// count and a page with only this finding keeps Mobile 100. A count-scaled
    /// `High` beside a perfect score was the contradiction.
    #[test]
    fn small_targets_finding_is_low_severity_and_unscored_at_any_count() {
        let touch = |small: u32| TouchTargetAnalysis {
            total_targets: 200,
            adequate_targets: 200 - small,
            small_targets: small,
            ..Default::default()
        };
        assert!(small_targets_issue(&touch(0)).is_none());
        for small in [1, 4, 5, 19, 20, 37, 200] {
            let issue = small_targets_issue(&touch(small)).expect("issue");
            assert_eq!(issue.severity, Severity::Low, "{small} targets");
            assert_eq!(issue.values.small_target_count, Some(small));
            assert_eq!(mobile_penalty(std::slice::from_ref(&issue)), 0);
            assert_eq!(mobile_score_from_penalty(mobile_penalty(&[issue])), 100);
        }
    }

    #[test]
    fn test_mobile_score_softens_without_collapsing() {
        // No issues -> perfect.
        assert_eq!(mobile_score_from_penalty(0), 100);
        // Typical small penalties pass through unchanged (score >= 40).
        assert_eq!(mobile_score_from_penalty(20), 80);
        assert_eq!(mobile_score_from_penalty(40), 60);
        assert_eq!(mobile_score_from_penalty(60), 40);
        // Heavy penalties are compressed and stay distinguishable instead of
        // collapsing to zero: monotonically decreasing, but never a hard 0.
        let p70 = mobile_score_from_penalty(70);
        let p90 = mobile_score_from_penalty(90);
        let p140 = mobile_score_from_penalty(140);
        assert!(p70 < 40 && p70 > p90, "70->{p70} 90->{p90}");
        assert!(p90 > p140, "90->{p90} 140->{p140}");
        assert!(p140 >= 5, "worst case must not hard-zero: {p140}");
    }
}

#[cfg(test)]
mod localization_tests {
    use super::*;

    fn sample_values() -> MobileIssueValues {
        MobileIssueValues {
            small_target_count: Some(4),
            small_by_context: vec![("navigation".to_string(), 3), ("form".to_string(), 1)],
            small_target_samples: vec!["a.inline-flex (37×44px)".to_string()],
            smallest_font_px: Some(11.0),
        }
    }

    #[test]
    fn locked_zoom_is_listed_but_not_deducted() {
        let locked = mobile_issue(
            "viewport",
            MobileIssueKind::NotScalable,
            MobileIssueValues::default(),
            Severity::Critical,
            "counted under accessibility",
        );
        let small = mobile_issue(
            "fonts",
            MobileIssueKind::SmallFonts,
            sample_values(),
            Severity::Medium,
            "hard to read",
        );
        assert_eq!(mobile_penalty(std::slice::from_ref(&locked)), 0);
        assert_eq!(mobile_penalty(&[locked, small]), 10);
    }

    /// #921: small targets (WCAG 2.5.8) and a locked zoom (WCAG 1.4.4) are
    /// charged in Accessibility only. A page with exactly these two problems
    /// keeps a perfect mobile score (before: 100 - 20 for high-severity small
    /// targets = 80); both issues and their values stay listed.
    #[test]
    fn small_targets_and_locked_zoom_do_not_lower_the_mobile_score() {
        let issues = vec![
            mobile_issue(
                "viewport",
                MobileIssueKind::NotScalable,
                MobileIssueValues::default(),
                Severity::Critical,
                "x",
            ),
            mobile_issue(
                "touch_targets",
                MobileIssueKind::SmallTargets,
                sample_values(),
                Severity::High,
                "x",
            ),
        ];
        assert_eq!(mobile_penalty(&issues), 0);
        assert_eq!(mobile_score_from_penalty(mobile_penalty(&issues)), 100);
        assert_eq!(issues[1].values.small_target_count, Some(4));
        // Issues that only Mobile owns still charge.
        let scroll = mobile_issue(
            "content",
            MobileIssueKind::HorizontalScroll,
            MobileIssueValues::default(),
            Severity::High,
            "x",
        );
        assert_eq!(mobile_penalty(&[issues, vec![scroll]].concat()), 20);
    }

    fn issue(kind: MobileIssueKind, severity: Severity) -> MobileIssue {
        mobile_issue("x", kind, sample_values(), severity, "x")
    }

    /// A page without a viewport meta tag has no mobile layout (phones render
    /// the 980 px desktop fallback zoomed out). Its score sits in the Critical
    /// band whatever else the page does; before, the flat 20-point penalty
    /// left it at 80, "Good" (tele-media-gmbh.de, 2026-12).
    #[test]
    fn missing_viewport_scores_in_the_critical_band() {
        let missing = issue(MobileIssueKind::MissingViewport, Severity::Critical);
        let alone = mobile_score(std::slice::from_ref(&missing));
        assert_eq!(alone, 39);
        assert_eq!(
            crate::registry::FIVE_BAND.label(alone as f32, true),
            "Critical"
        );
        assert_eq!(
            crate::registry::FIVE_BAND_LETTERS.label(alone as f32, true),
            "F"
        );
        // Unscored issues (small targets) leave it at the top of the band,
        // scored ones still order such pages below it.
        let with_targets = mobile_score(&[
            missing.clone(),
            issue(MobileIssueKind::SmallTargets, Severity::Low),
        ]);
        assert_eq!(with_targets, 39);
        let with_fonts = mobile_score(&[
            missing.clone(),
            issue(MobileIssueKind::SmallFonts, Severity::Medium),
        ]);
        assert!(with_fonts < alone && with_fonts >= 5, "{with_fonts}");
        let worst = mobile_score(&[
            missing,
            issue(MobileIssueKind::SmallFonts, Severity::Medium),
            issue(MobileIssueKind::HorizontalScroll, Severity::High),
            issue(MobileIssueKind::ImproperViewport, Severity::Medium),
            issue(MobileIssueKind::ImproperViewport, Severity::Medium),
            issue(MobileIssueKind::ImproperViewport, Severity::Medium),
            issue(MobileIssueKind::ImproperViewport, Severity::Medium),
            issue(MobileIssueKind::ImproperViewport, Severity::Medium),
            issue(MobileIssueKind::ImproperViewport, Severity::Medium),
        ]);
        assert!(worst >= 5 && worst < with_fonts, "{worst}");
    }

    /// Pages with a viewport meta tag keep the penalty curve unchanged.
    #[test]
    fn pages_with_a_viewport_keep_their_score() {
        assert_eq!(mobile_score(&[]), 100);
        let fonts = issue(MobileIssueKind::SmallFonts, Severity::Medium);
        assert_eq!(mobile_score(std::slice::from_ref(&fonts)), 90);
        let improper = issue(MobileIssueKind::ImproperViewport, Severity::Medium);
        assert_eq!(mobile_score(&[improper, fonts]), 80);
    }

    #[test]
    fn missing_viewport_message_states_the_missing_mobile_layout() {
        let en = mobile_issue_text(MobileIssueKind::MissingViewport, &sample_values(), true);
        let de = mobile_issue_text(MobileIssueKind::MissingViewport, &sample_values(), false);
        assert!(en.starts_with("No mobile layout"), "{en}");
        assert!(de.starts_with("Keine mobile Ansicht"), "{de}");
    }

    /// #406 guard: every kind renders differently per language and the English
    /// side stays free of German characters.
    #[test]
    fn every_mobile_message_is_localized_and_english_stays_english() {
        use MobileIssueKind::*;
        let values = sample_values();
        for kind in [
            MissingViewport,
            ImproperViewport,
            NotScalable,
            SmallTargets,
            SmallFonts,
            HorizontalScroll,
        ] {
            let en = mobile_issue_text(kind, &values, true);
            let de = mobile_issue_text(kind, &values, false);
            assert!(!en.is_empty(), "{kind:?}: empty English text");
            assert_ne!(en, de, "{kind:?}: German text must differ from English");
            assert!(
                !en.chars().any(|c| "äöüÄÖÜß".contains(c)),
                "{kind:?} English text leaks German: {en}"
            );
        }
    }

    #[test]
    fn touch_target_contexts_are_localized_and_unknown_keys_pass_through() {
        let de = mobile_issue_text(MobileIssueKind::SmallTargets, &sample_values(), false);
        assert!(de.contains("3 Navigation"), "{de}");
        assert!(de.contains("1 Formular"), "{de}");
        assert!(de.contains("z. B."), "{de}");
        assert_eq!(
            mobile_context_label("brand-new-context", false),
            "brand-new-context"
        );
    }

    /// The analysis layer must never hand-write a message — it always comes
    /// from `mobile_issue_text` in canonical English.
    #[test]
    fn stored_message_is_canonical_english() {
        let issue = mobile_issue(
            "fonts",
            MobileIssueKind::SmallFonts,
            MobileIssueValues {
                smallest_font_px: Some(11.0),
                ..Default::default()
            },
            Severity::Low,
            "impact",
        );
        assert_eq!(
            issue.message,
            "Smallest font size is 11.0px (recommended: ≥12px)"
        );
        assert_eq!(issue.message, issue.localized_message(true));
        assert_eq!(
            issue.localized_message(false),
            "Kleinste Schriftgröße ist 11,0px (empfohlen: ≥12px)"
        );
    }

    #[test]
    fn unknown_issue_type_falls_back_to_the_stored_message() {
        let issue = MobileIssue {
            category: "viewport".to_string(),
            issue_type: "something_this_build_does_not_know".to_string(),
            message: "stored message".to_string(),
            severity: Severity::Low,
            impact: String::new(),
            values: MobileIssueValues::default(),
        };
        assert_eq!(issue.kind(), None);
        assert_eq!(issue.localized_message(false), "stored message");
    }
}
