//! WCAG 1.4.10 Reflow
//!
//! Content can be presented without loss of information or functionality, and
//! without requiring scrolling in two dimensions for:
//! - Vertical scrolling content at a width equivalent to 320 CSS pixels
//! - Horizontal scrolling content at a height equivalent to 256 CSS pixels
//!
//! Level AA
//!
//! This check temporarily sets the viewport to 320×256 CSS pixels and tests
//! for horizontal scrolling. The caller is responsible for restoring the
//! viewport to its previous state after this function returns.

use std::time::Duration;

use chromiumoxide::cdp::browser_protocol::emulation::SetDeviceMetricsOverrideParams;
use chromiumoxide::Page;

use crate::wcag::types::{RuleMetadata, Severity, Violation};
use crate::wcag::WcagLevel;

pub const REFLOW_RULE: RuleMetadata = RuleMetadata {
    id: "1.4.10",
    name: "Reflow",
    level: WcagLevel::AA,
    severity: Severity::High,
    description: "Content reflows without horizontal scrolling at 320 CSS pixels width",
    help_url: "https://www.w3.org/WAI/WCAG22/Understanding/reflow.html",
    axe_id: "css-overflow-hidden",
    tags: &["wcag2aa", "wcag1410", "cat.sensory-and-visual-cues"],
};

// JS that returns a brief description of the worst-offending element and
// whether its text is cut off (the page cannot scroll sideways) or has to be
// scrolled to, or null.
//
// Content that needs two-dimensional layout for its meaning (data tables,
// images, maps, diagrams, video) is excepted by 1.4.10; it may scroll
// horizontally. An overflow caused only by such content is no failure, so
// those elements and everything inside them are left out; when nothing else
// overflows, the page passes. A layout table (`role="presentation"`/`none`)
// is not excepted.
//
// Neither is content the reader never has to scroll to: a closed off-canvas
// menu (`visibility: hidden`) and slides inside a clipping carousel. With
// `overflow-x: hidden` on the page there is no horizontal scrolling at all;
// what fails then is visible text the edge cuts off.
const FIND_OVERFLOW_JS: &str = include_str!("js/find_overflow.js");

/// Check reflow at 320 CSS px width.
///
/// **Side effect**: changes the page viewport to 320×256. The caller must
/// restore the viewport to the desired state after this call returns.
pub async fn check_reflow_with_page(page: &Page) -> Vec<Violation> {
    // Switch to 320 × 256 (WCAG 2.1 reference dimensions, non-mobile scaling)
    let narrow = SetDeviceMetricsOverrideParams::builder()
        .mobile(false)
        .width(320_i64)
        .height(256_i64)
        .device_scale_factor(1.0_f64)
        .build()
        .expect("static reflow viewport-override params are valid");

    if page.execute(narrow).await.is_err() {
        return vec![crate::wcag::technical_rule_failure(
            &REFLOW_RULE,
            "viewport_override_failed",
        )];
    }

    // Allow layout to reflow
    tokio::time::sleep(Duration::from_millis(350)).await;

    let result = match page.evaluate(FIND_OVERFLOW_JS).await {
        Ok(r) => r,
        Err(_) => {
            return vec![crate::wcag::technical_rule_failure(
                &REFLOW_RULE,
                "page_evaluation_failed",
            )]
        }
    };

    // `null` is the probe's "no overflow"; a missing or malformed value is
    // no answer and must not pass (#777).
    let overflow = result
        .value()
        .and_then(|v| Some((v["element"].as_str()?, v["cut_off"].as_bool()?)));
    let (overflow_element, cut_off) = match overflow {
        Some((element, cut_off)) => (element.to_string(), cut_off),
        None if crate::wcag::types::returned_null(&result) => return vec![],
        _ => {
            return vec![crate::wcag::technical_rule_failure(
                &REFLOW_RULE,
                "missing_evaluation_value",
            )]
        }
    };

    let message = if cut_off {
        format!(
            "Text is cut off at 320 CSS px width (overflowing element: {overflow_element}) and the page cannot be scrolled sideways. \
             Users who zoom to 400% on a 1280px display cannot read it."
        )
    } else {
        format!(
            "Page requires horizontal scrolling at 320 CSS px width (overflowing element: {overflow_element}). \
             Users who zoom to 400% on a 1280px display will need to scroll in two directions."
        )
    };

    vec![Violation::new(
        REFLOW_RULE.id,
        REFLOW_RULE.name,
        REFLOW_RULE.level,
        Severity::High,
        message,
        "document",
    )
    .with_selector(&overflow_element)
    .with_fix(
        "Use responsive CSS (max-width: 100%, flexbox/grid wrap, relative units). \
         Avoid fixed pixel widths on containers. \
         Test at 320px viewport width or 400% browser zoom.",
    )
    .with_rule_id(REFLOW_RULE.axe_id)
    .with_help_url(REFLOW_RULE.help_url)]
}
