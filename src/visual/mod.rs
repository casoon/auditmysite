//! Visual audit: geometry and pixel checks on the rendered page, from
//! barrierlab's `visual-audit`.
//!
//! One pass per viewport (desktop, mobile). The screenshot of the pass is
//! decoded once (`pixel_diff::png_codec`), the layout boxes come from the
//! `DOMSnapshot` the shared rules already read
//! ([`RenderedCdpDocument::visual_boxes`]), and the result is an
//! `a11y_report::Report` -- the same model as the shared rules and
//! `web-checks`.
//!
//! The findings are **not scored**: they stay out of `wcag_results`, the
//! taxonomy and the score, and appear only as `detail.modules.visual` in the
//! JSON report. `visual/*` thresholds are still being calibrated upstream and
//! all but two rules can only say "review". A rule that could not run stands in
//! `rule_runs` with its `not_run` reason, never as a pass.

use a11y_dom::Rect;
use serde::{Deserialize, Serialize};

use crate::accessibility::RenderedCdpDocument;
use crate::audit::ViewportScreenshot;

/// The visual audit of one page: one [`VisualPass`] per viewport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualAudit {
    pub passes: Vec<VisualPass>,
}

/// What one viewport pass saw and what the rules made of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualPass {
    /// `desktop` or `mobile`; also on every `rule_runs[].viewport`.
    pub viewport: String,
    /// Viewport size in CSS pixels (`0` when the pass had no screenshot).
    pub width: u32,
    pub height: u32,
    pub device_pixel_ratio: f64,
    /// Layout boxes handed to the rules.
    pub boxes: usize,
    /// Whether a decoded screenshot reached the pixel rules.
    pub screenshot_used: bool,
    /// Why the screenshot was not used (capture failed or undecodable).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshot_error: Option<String>,
    pub report: a11y_report::Report,
}

impl VisualAudit {
    /// Findings that are not a pass, across all passes.
    pub fn problem_count(&self) -> usize {
        self.passes
            .iter()
            .map(|p| p.report.summary.problems())
            .sum()
    }

    /// Rules that did not run, across all passes: they are not a pass.
    pub fn not_run_count(&self) -> usize {
        self.passes
            .iter()
            .map(|p| p.report.summary.rules_not_run)
            .sum()
    }
}

/// Runs the visual rules for one viewport pass.
///
/// Without a screenshot, without a rendered document or without boxes the
/// rules that need them are reported as not run (`capability_missing`,
/// `errored`), never skipped silently.
pub(crate) fn run_pass(
    label: &str,
    screenshot: Option<&ViewportScreenshot>,
    document: Option<&RenderedCdpDocument<'_>>,
    base: Option<&url::Url>,
) -> VisualPass {
    let mut screenshot_error = None;
    let decoded = screenshot.and_then(|s| match pixel_diff::png_codec::decode_png(&s.bytes) {
        Ok(image) => Some(image),
        Err(e) => {
            screenshot_error = Some(e.to_string());
            None
        }
    });
    if screenshot.is_none() {
        screenshot_error = Some("screenshot capture failed".to_string());
    }
    let (viewport, dpr) = match screenshot {
        Some(s) => (
            Rect {
                x: s.scroll_x as f32,
                y: s.scroll_y as f32,
                width: s.width as f32,
                height: s.height as f32,
            },
            s.device_scale_factor,
        ),
        None => (
            Rect {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            },
            1.0,
        ),
    };
    let boxes = match (document, screenshot) {
        (Some(doc), Some(_)) => doc.visual_boxes(viewport, base),
        _ => Vec::new(),
    };
    let box_count = boxes.len();
    let snapshot = visual_audit::VisualSnapshot {
        viewport,
        device_pixel_ratio: dpr as f32,
        screenshot: decoded.as_ref().map(|i| i.as_view()),
        boxes,
    };
    let mut report = visual_audit::run(&snapshot);
    for run in &mut report.rule_runs {
        run.viewport = Some(label.to_string());
    }
    VisualPass {
        viewport: label.to_string(),
        width: screenshot.map_or(0, |s| s.width),
        height: screenshot.map_or(0, |s| s.height),
        device_pixel_ratio: dpr,
        boxes: box_count,
        screenshot_used: decoded.is_some(),
        screenshot_error: decoded.is_none().then_some(screenshot_error).flatten(),
        report,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(bytes: Vec<u8>) -> ViewportScreenshot {
        ViewportScreenshot {
            bytes,
            width: 4,
            height: 4,
            device_scale_factor: 1.0,
            scroll_x: 0.0,
            scroll_y: 0.0,
        }
    }

    /// No screenshot and no document: nothing ran, and every rule says so.
    #[test]
    fn a_pass_without_inputs_reports_every_rule_as_not_run() {
        let pass = run_pass("mobile", None, None, None);
        assert!(!pass.screenshot_used);
        assert!(pass.screenshot_error.is_some());
        assert!(pass.report.findings.is_empty());
        assert_eq!(
            pass.report.summary.rules_not_run,
            pass.report.rule_runs.len()
        );
        assert!(!pass.report.rule_runs.is_empty());
        assert!(pass
            .report
            .rule_runs
            .iter()
            .all(|r| r.viewport.as_deref() == Some("mobile") && r.not_run.is_some()));
    }

    /// An undecodable screenshot is recorded, the pixel rules do not run.
    #[test]
    fn an_undecodable_screenshot_is_recorded() {
        let pass = run_pass("desktop", Some(&shot(vec![1, 2, 3])), None, None);
        assert!(!pass.screenshot_used);
        assert!(pass.screenshot_error.is_some());
        assert!(pass.report.summary.rules_not_run > 0);
    }

    /// A real (blank white) PNG reaches the pixel rules: `blank-viewport` runs
    /// and finds the blank page; geometry rules stay not run without boxes.
    #[test]
    fn a_decoded_screenshot_runs_the_pixel_rules() {
        let img = pixel_diff::RgbaImage::new(4, 4, vec![255u8; 4 * 4 * 4]).expect("image");
        let png = pixel_diff::png_codec::encode_png(img.as_view()).expect("png");
        let pass = run_pass("desktop", Some(&shot(png)), None, None);
        assert!(pass.screenshot_used);
        assert_eq!(pass.screenshot_error, None);
        let blank = pass
            .report
            .rule_runs
            .iter()
            .find(|r| r.rule_id == "visual/blank-viewport")
            .expect("blank-viewport recorded");
        assert!(blank.not_run.is_none(), "{blank:?}");
        assert!(pass
            .report
            .findings
            .iter()
            .any(|f| f.rule_id == "visual/blank-viewport"));
        let overlap = pass
            .report
            .rule_runs
            .iter()
            .find(|r| r.rule_id == "visual/text-overlap")
            .expect("text-overlap recorded");
        assert!(overlap.not_run.is_some());
    }
}
