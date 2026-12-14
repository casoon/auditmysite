//! Per-pass page setup: the desktop/mobile viewport, the collectors injected
//! before a pass navigates, the pass screenshot and the animation settle.

use chromiumoxide::Page;
use tracing::{info, warn};

use super::super::module::Viewport;
use super::super::report::ViewportScreenshot;
use super::PipelineConfig;
use crate::audit::Module;
use crate::best_practices::prepare_console_collection;
use crate::error::Result;
use crate::interaction::stability::{settle, wait_for_finite_animations};
use crate::performance::{prepare_coverage_collection, prepare_vitals_collection};

pub(super) async fn set_viewport(page: &Page, viewport: Viewport) -> Result<()> {
    use chromiumoxide::cdp::browser_protocol::emulation::SetDeviceMetricsOverrideParams;

    let params = match viewport {
        Viewport::Desktop => SetDeviceMetricsOverrideParams::builder()
            .mobile(false)
            .width(1280_i64)
            .height(800_i64)
            .device_scale_factor(1.0_f64)
            .build()
            .expect("static desktop viewport params are valid"),
        Viewport::Mobile => SetDeviceMetricsOverrideParams::builder()
            .mobile(true)
            .width(390_i64)
            .height(844_i64)
            .device_scale_factor(2.0_f64)
            .build()
            .expect("static mobile viewport params are valid"),
    };

    page.execute(params)
        .await
        .map_err(|e| crate::error::AuditError::NavigationFailed {
            url: "viewport-set".to_string(),
            reason: e.to_string(),
        })?;
    settle(page).await?;
    Ok(())
}

/// Inject the per-pass collectors before a viewport pass navigates: the
/// performance observers (vitals, coverage) for performance, the console
/// collector whenever best practices run — a security-only audit reads the
/// console too (#777). Failures are logged here and surface as failed
/// collections when the results are read.
pub(super) async fn prepare_pass_collection(page: &Page, pass: &str, config: &PipelineConfig) {
    if config.modules.contains(Module::Performance) {
        if let Err(e) = prepare_vitals_collection(page).await {
            warn!("Vitals observer injection failed ({pass}): {}", e);
        }
        if let Err(e) = prepare_coverage_collection(page).await {
            warn!("Coverage collection setup failed ({pass}): {}", e);
        }
    }
    if crate::audit::catalog::best_practices::collects_best_practices(config) {
        if let Err(e) = prepare_console_collection(page).await {
            warn!("Console collection setup failed ({pass}): {}", e);
        }
    }
}

/// Capture one viewport pass's screenshot; a failure is logged and yields `None`.
pub(super) async fn capture_pass_screenshot(page: &Page, pass: &str) -> Option<ViewportScreenshot> {
    match capture_screenshot_with_metadata(page).await {
        Ok(s) => Some(s),
        Err(e) => {
            warn!("{pass} screenshot capture failed: {}", e);
            None
        }
    }
}

// ── Screenshot capture ────────────────────────────────────────────────────────

/// Capture viewport screenshot with layout metadata.
async fn capture_screenshot_with_metadata(page: &Page) -> crate::error::Result<ViewportScreenshot> {
    use chromiumoxide::page::ScreenshotParams;

    // Reset scroll to (0, 0)
    let _ = page
        .evaluate(
            "window.scrollTo(0,0);\
             document.documentElement.scrollTop=0;\
             document.body.scrollTop=0;\
             if(document.scrollingElement)document.scrollingElement.scrollTop=0;",
        )
        .await;

    settle(page).await?;

    // Query viewport metadata
    let eval_res = page
        .evaluate(include_str!("js/viewport_metadata.js"))
        .await
        .map_err(|e| crate::error::AuditError::NavigationFailed {
            url: "viewport-metadata".to_string(),
            reason: e.to_string(),
        })?;

    let val = eval_res
        .value()
        .ok_or_else(|| crate::error::AuditError::NavigationFailed {
            url: "viewport-metadata".to_string(),
            reason: "No value returned from metadata evaluation".to_string(),
        })?;

    let dpr = val.get("dpr").and_then(|v| v.as_f64()).unwrap_or(1.0);
    let width = val.get("width").and_then(|v| v.as_u64()).unwrap_or(1280) as u32;
    let height = val.get("height").and_then(|v| v.as_u64()).unwrap_or(800) as u32;
    let scroll_x = val.get("scrollX").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let scroll_y = val.get("scrollY").and_then(|v| v.as_f64()).unwrap_or(0.0);

    let bytes = page
        .screenshot(ScreenshotParams::default())
        .await
        .map_err(|e| crate::error::AuditError::NavigationFailed {
            url: "screenshot-capture".to_string(),
            reason: e.to_string(),
        })?;

    Ok(ViewportScreenshot {
        bytes,
        width,
        height,
        device_scale_factor: dpr,
        scroll_x,
        scroll_y,
    })
}

/// Rules measure the settled layout (#706): wait for finite animations and
/// transitions, bounded by the page-stability budget, then jump what is left
/// to its end.
pub(super) async fn settle_animations(page: &Page, viewport: &str, budget_ms: u64) {
    let settle = wait_for_finite_animations(page, budget_ms).await;
    if settle.finished > 0 {
        info!(
            "{viewport}: {} animation(s) outlasted {} ms and were jumped to their end",
            settle.finished, settle.waited_ms
        );
    }
    if !settle.settled {
        info!(
            "{viewport}: {} animation(s) still running after {} ms; target-size rules skip animating targets",
            settle.running, settle.waited_ms
        );
    }
}
