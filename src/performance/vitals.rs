//! Core Web Vitals extraction via CDP
//!
//! Collects LCP, FCP, CLS, TBT, TTFB and other performance metrics.

use chromiumoxide::cdp::browser_protocol::performance::GetMetricsParams;
use chromiumoxide::Page;
use serde::{Deserialize, Serialize};
use tracing::{debug, info};

use crate::contracts::collection::{
    evaluate_js, Collected, CollectionLog, CollectionMethod, CollectorSpec,
};
use crate::error::{AuditError, Result};

const fn vitals_collector(
    id: &'static str,
    method: CollectionMethod,
    scoring: bool,
) -> CollectorSpec {
    CollectorSpec {
        id,
        module: "performance",
        method,
        method_version: 2,
        scoring,
    }
}

/// The pre-injected PerformanceObserver globals (LCP, long tasks, shifts).
pub(crate) static OBSERVERS: CollectorSpec =
    vitals_collector("performance.observers", CollectionMethod::JavaScript, true);
/// `Performance.getMetrics` (FCP, DOM size, heap).
pub(crate) static CDP_METRICS: CollectorSpec =
    vitals_collector("performance.cdp_metrics", CollectionMethod::Cdp, true);
/// Navigation and paint timing (fallbacks, TTFB, load, domInteractive).
pub(crate) static NAVIGATION_TIMING: CollectorSpec = vitals_collector(
    "performance.navigation_timing",
    CollectionMethod::JavaScript,
    false,
);
/// The four core lab metrics, each with its own state (#769).
pub(crate) static LCP: CollectorSpec =
    vitals_collector("performance.lcp", CollectionMethod::JavaScript, true);
pub(crate) static FCP: CollectorSpec =
    vitals_collector("performance.fcp", CollectionMethod::Cdp, true);
/// CLS is the larger of the load value and the scroll-pass value, so
/// its method version is one ahead of the other vitals.
pub(crate) static CLS: CollectorSpec = CollectorSpec {
    method_version: 3,
    ..vitals_collector("performance.cls", CollectionMethod::JavaScript, true)
};
/// The scroll pass after load. Not scoring on its own: when it fails
/// or does not apply, CLS stays the load value and the record says why.
pub(crate) static SCROLL_PASS: CollectorSpec = vitals_collector(
    "performance.scroll_pass",
    CollectionMethod::JavaScript,
    false,
);
pub(crate) static TBT: CollectorSpec =
    vitals_collector("performance.tbt", CollectionMethod::JavaScript, true);

/// Good / poor limits of the rated metrics: a value up to the first is
/// "good", up to the second "needs-improvement", beyond it "poor".
pub(crate) const LCP_LIMITS: (f64, f64) = (2500.0, 4000.0);
pub(crate) const FCP_LIMITS: (f64, f64) = (1800.0, 3000.0);
pub(crate) const CLS_LIMITS: (f64, f64) = (0.1, 0.25);
pub(crate) const TBT_LIMITS: (f64, f64) = (200.0, 600.0);
pub(crate) const TTI_LIMITS: (f64, f64) = (3800.0, 7300.0);
const SPEED_INDEX_LIMITS: (f64, f64) = (3400.0, 5800.0);

/// Speed Index proxy: 0.35·FCP + 0.65·LCP, marked estimated.
pub(crate) fn speed_index_metric(fcp_ms: f64, lcp_ms: f64) -> VitalMetric {
    VitalMetric::new(
        0.35 * fcp_ms + 0.65 * lcp_ms,
        SPEED_INDEX_LIMITS.0,
        SPEED_INDEX_LIMITS.1,
    )
    .estimated()
}

/// Source element attribution for a single CLS layout-shift entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClsSource {
    /// Simplified node description, e.g. "DIV#banner" or "IMG"
    pub node: String,
    /// Bounding rect before the shift (may be absent on first paint)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_rect: Option<ShiftRect>,
    /// Bounding rect after the shift
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_rect: Option<ShiftRect>,
}

/// Axis-aligned bounding rect (viewport-relative pixels).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShiftRect {
    pub top: f64,
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
}

/// A single layout-shift entry with per-element attribution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClsShift {
    /// Score contribution of this individual shift
    pub value: f64,
    /// When the shift occurred (ms from navigation start)
    pub start_time_ms: f64,
    /// Elements that moved (may be empty when browser does not expose attribution)
    pub sources: Vec<ClsSource>,
}

/// The element behind the Largest Contentful Paint: what the page was waiting
/// for. A cookie banner or a hero that arrives late is the usual surprise.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LcpElement {
    /// Node name with its id or first class, e.g. `IMG` or `SPAN.cookie-banner__text`
    pub node: String,
    /// Image URL when the element is an image; empty for text
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// Painted area in CSS pixels squared
    pub size: f64,
    /// When it was painted (ms from navigation start)
    pub time_ms: f64,
}

/// Core Web Vitals and performance metrics
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WebVitals {
    /// Largest Contentful Paint (ms) - target ≤2500
    pub lcp: Option<VitalMetric>,
    /// The element the LCP was measured on, from one real run (with
    /// `--perf-runs` the run the other metrics are based on); absent when the
    /// observer reported none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lcp_element: Option<LcpElement>,
    /// First Contentful Paint (ms) - target ≤1800
    pub fcp: Option<VitalMetric>,
    /// Cumulative Layout Shift - target ≤0.1
    pub cls: Option<VitalMetric>,
    /// Per-shift CLS attribution (#135)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cls_attribution: Vec<ClsShift>,
    /// The scroll pass behind `cls` and the long animation frames;
    /// absent when the pass did not run or the page is not scrollable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll_pass: Option<ScrollPass>,
    /// Time to First Byte (ms)
    pub ttfb: Option<VitalMetric>,
    /// First Input Delay (ms) - deprecated; always null in CDP/headless audits
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fid: Option<VitalMetric>,
    /// Total Blocking Time (ms) over FCP→TTI, from every long task the
    /// observer saw (#770); `None` without FCP or the long-task observer.
    pub tbt: Option<VitalMetric>,
    /// Speed Index — heuristic proxy: 0.35·FCP + 0.65·LCP (#137)
    pub speed_index: Option<VitalMetric>,
    /// Time to Interactive, lab proxy: end of the last long task before the
    /// first 5 s quiet window after FCP, at least domInteractive (#137, #770).
    /// Lighthouse also waits for network quiet; marked estimated.
    pub tti: Option<VitalMetric>,
    /// Interaction to Next Paint — only populated when interaction events fire during audit
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inp: Option<VitalMetric>,
    /// DOM Content Loaded (ms)
    pub dom_content_loaded: Option<f64>,
    /// Page Load Time (ms)
    pub load_time: Option<f64>,
    /// DOM node count of the audited document (elements, text, comments).
    /// Informational; the DOM-size penalty and findings use `dom_elements`.
    pub dom_nodes: Option<i64>,
    /// DOM element count (`document.querySelectorAll('*').length`), the unit
    /// of Lighthouse's DOM-size audit and of the DOM-size penalty/findings.
    /// `None` when not measured (no penalty then).
    pub dom_elements: Option<i64>,
    /// JavaScript Heap Size (bytes)
    pub js_heap_size: Option<i64>,
}

/// How a metric value was obtained.
///
/// Every auditmysite performance metric is **lab data** captured in a local
/// headless Chrome — never field/RUM data (e.g. Chrome UX Report / CrUX). This
/// flag distinguishes a direct headless measurement from a value that was
/// derived/estimated from other lab signals, so that estimated metrics such as
/// INP, TTI and Speed Index cannot be mistaken for real field measurements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MeasurementContext {
    /// Directly measured in the local headless browser via CDP / PerformanceObserver.
    #[default]
    LabHeadless,
    /// Derived or estimated from other lab signals (heuristic proxy), still local lab.
    EstimatedLab,
    /// Directly measured, but under the Lighthouse mobile throttle (slow 4G +
    /// 4x CPU). The value is intentionally more conservative than an
    /// unthrottled load — a heavy site legitimately shows a double-digit LCP.
    LabThrottledMobile,
}

/// Individual vital metric with value and rating
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VitalMetric {
    /// The metric value
    pub value: f64,
    /// Rating: "good", "needs-improvement", "poor"
    pub rating: String,
    /// Target threshold for "good"
    pub target: f64,
    /// Provenance of the value: direct headless measurement vs. estimated lab.
    /// Never field data. Defaults to `lab_headless`.
    #[serde(default)]
    pub measurement: MeasurementContext,
    /// Min / median / max over the repeated runs (`--perf-runs`, #1231); then
    /// `value` is the median. Absent for a single measurement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spread: Option<super::runs::MetricSpread>,
}

impl VitalMetric {
    pub fn new(value: f64, good_threshold: f64, poor_threshold: f64) -> Self {
        let rating = if value <= good_threshold {
            "good"
        } else if value <= poor_threshold {
            "needs-improvement"
        } else {
            "poor"
        };

        Self {
            value,
            rating: rating.to_string(),
            target: good_threshold,
            measurement: MeasurementContext::LabHeadless,
            spread: None,
        }
    }

    /// Mark this metric as an estimated/heuristic lab value (e.g. Speed Index,
    /// TTI, INP proxy) rather than a direct headless measurement.
    pub fn estimated(mut self) -> Self {
        self.measurement = MeasurementContext::EstimatedLab;
        self
    }

    pub fn is_good(&self) -> bool {
        self.rating == "good"
    }

    /// Whether this value was estimated rather than directly measured.
    pub fn is_estimated(&self) -> bool {
        self.measurement == MeasurementContext::EstimatedLab
    }

    /// Re-tag a directly-measured metric as captured under mobile throttling.
    /// No-op for estimated metrics — their estimation is the stronger caveat.
    pub fn into_throttled_mobile(mut self) -> Self {
        if self.measurement == MeasurementContext::LabHeadless {
            self.measurement = MeasurementContext::LabThrottledMobile;
        }
        self
    }
}

impl WebVitals {
    /// Count how many vitals pass the "good" threshold
    pub fn good_count(&self) -> usize {
        [&self.lcp, &self.fcp, &self.cls, &self.tbt]
            .iter()
            .filter(|v| v.as_ref().map(|m| m.is_good()).unwrap_or(false))
            .count()
    }

    /// Count how many vitals are available
    pub fn available_count(&self) -> usize {
        [&self.lcp, &self.fcp, &self.cls, &self.tbt]
            .iter()
            .filter(|v| v.is_some())
            .count()
    }
}

/// Inject PerformanceObserver script before navigation so LCP, TBT, and CLS
/// entries are captured from the very first paint (Lighthouse-style).
///
/// Must be called on a fresh `Page` BEFORE `browser.navigate()`. The observers
/// store results in `window.__ams_lcp`, `window.__ams_tbt`, `window.__ams_cls`.
pub async fn prepare_vitals_collection(page: &Page) -> Result<()> {
    let script = include_str!("js/vitals_observers_install.js");

    page.evaluate_on_new_document(script)
        .await
        .map_err(|e| AuditError::CdpError(format!("Failed to inject vitals observer: {}", e)))?;

    Ok(())
}

/// Read the pre-injected globals after navigation to collect LCP, TBT, CLS, TTI, INP.
///
/// Flushes and disconnects the LCP observer to capture any buffered entries.
/// The observers' globals. `null` when they were never installed — then
/// nothing was observed, which is a failed collection, not a page without
/// long tasks or shifts (#769).
const READ_OBSERVERS_JS: &str = include_str!("js/vitals_observers_read.js");

async fn collect_preinjected_vitals(page: &Page) -> Collected<PreinjectedVitals> {
    evaluate_js::<RawObservers>(page, READ_OBSERVERS_JS)
        .await
        .map(PreinjectedVitals::from)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawObservers {
    lcp: f64,
    #[serde(default)]
    lcp_element: Option<RawLcpElement>,
    long_tasks: Vec<LongTask>,
    tbt_available: bool,
    cls: f64,
    cls_available: bool,
    cls_shifts: serde_json::Value,
    inp_duration: f64,
}

/// The LCP element as the observer script reports it (`time` is `startTime`).
#[derive(Deserialize)]
struct RawLcpElement {
    node: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    size: f64,
    #[serde(default)]
    time: f64,
}

impl From<RawObservers> for PreinjectedVitals {
    fn from(raw: RawObservers) -> Self {
        Self {
            lcp: raw.lcp,
            lcp_element: raw.lcp_element.map(|e| LcpElement {
                node: e.node,
                url: e.url,
                size: e.size,
                time_ms: e.time,
            }),
            long_tasks: raw.long_tasks,
            tbt_available: raw.tbt_available,
            cls_available: raw.cls_available,
            cls: raw.cls,
            cls_shifts: parse_cls_shifts(&raw.cls_shifts),
            inp_duration: raw.inp_duration,
        }
    }
}

/// One long task as the `longtask` observer reports it (ms since navigation).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub(super) struct LongTask {
    pub start: f64,
    pub duration: f64,
}

impl LongTask {
    fn end(&self) -> f64 {
        self.start + self.duration
    }
}

/// Lighthouse's quiet window: TTI is the end of the last long task before
/// the first 5 s without long tasks after FCP.
const TTI_QUIET_WINDOW_MS: f64 = 5_000.0;
/// A task blocks the main thread for the part of it beyond 50 ms.
const BLOCKING_THRESHOLD_MS: f64 = 50.0;

/// Time to Interactive as a lab proxy of the Lighthouse definition: the end
/// of the last long task before the first 5 s quiet window after FCP, and
/// at least FCP and `domInteractive`. Lighthouse also requires network
/// quiet, which this does not observe — the value stays marked estimated.
pub(super) fn estimate_tti(fcp: f64, tasks: &[LongTask], dom_interactive: f64) -> f64 {
    let mut ordered: Vec<&LongTask> = tasks.iter().filter(|t| t.end() > fcp).collect();
    ordered.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut tti = fcp;
    for task in ordered {
        if task.start - tti >= TTI_QUIET_WINDOW_MS {
            break;
        }
        tti = tti.max(task.end());
    }
    tti.max(dom_interactive)
}

/// Total Blocking Time over the reference window FCP→TTI: each long task is
/// clipped to the window, and the part of the clipped task beyond 50 ms
/// blocks. Tasks before FCP or after TTI do not count (#770).
pub(super) fn total_blocking_time(fcp: f64, tti: f64, tasks: &[LongTask]) -> f64 {
    // A fold from +0.0, not `Sum`: the float `Sum` of an empty iterator is
    // -0.0, which the report printed as "-0ms" (#952-4).
    tasks.iter().fold(0.0, |total, task| {
        let clipped = task.end().min(tti) - task.start.max(fcp);
        total + (clipped - BLOCKING_THRESHOLD_MS).max(0.0)
    })
}

/// Parse CLS shift entries from the JSON value returned by the browser.
fn parse_cls_shifts(val: &serde_json::Value) -> Vec<ClsShift> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|entry| {
                    let value = entry["value"].as_f64()?;
                    let start_time_ms = entry["startTime"].as_f64().unwrap_or(0.0);
                    let sources = entry["sources"]
                        .as_array()
                        .map(|srcs| {
                            srcs.iter()
                                .map(|s| {
                                    let node = s["node"].as_str().unwrap_or("unknown").to_string();
                                    let previous_rect = parse_shift_rect(&s["previousRect"]);
                                    let current_rect = parse_shift_rect(&s["currentRect"]);
                                    ClsSource {
                                        node,
                                        previous_rect,
                                        current_rect,
                                    }
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(ClsShift {
                        value,
                        start_time_ms,
                        sources,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Cumulative Layout Shift per the current Core Web Vitals definition: the
/// **maximum session window**, not the cumulative sum of every shift.
///
/// A session window groups consecutive layout shifts that are at most 1 s apart
/// and span at most 5 s in total; CLS is the largest window's summed value.
/// Summing every shift over the whole observation window (the pre-2020
/// definition) badly overcounts long-lived pages that shift repeatedly during
/// lazy-loading — which is exactly what a headless audit observes. This matches
/// Chrome's `web-vitals` library and Lighthouse.
pub(super) fn session_window_cls(shifts: &[ClsShift]) -> f64 {
    let mut ordered: Vec<&ClsShift> = shifts.iter().collect();
    ordered.sort_by(|a, b| a.start_time_ms.total_cmp(&b.start_time_ms));

    let mut max_window = 0.0_f64;
    let mut window_sum = 0.0_f64;
    let mut window_start = 0.0_f64;
    let mut prev_ts = 0.0_f64;
    let mut in_window = false;

    for shift in ordered {
        let ts = shift.start_time_ms;
        if !in_window || ts - prev_ts > 1000.0 || ts - window_start > 5000.0 {
            window_sum = shift.value;
            window_start = ts;
            in_window = true;
        } else {
            window_sum += shift.value;
        }
        prev_ts = ts;
        if window_sum > max_window {
            max_window = window_sum;
        }
    }
    max_window
}

/// Layout shift and long animation frames while the page was scrolled top to
/// bottom after load. `WebVitals::cls` is the larger of `cls_load` and
/// `cls_scroll`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScrollPass {
    /// CLS (largest session window) of the load measurement, before scrolling
    pub cls_load: f64,
    /// CLS (largest session window) of the shifts during the scroll pass
    pub cls_scroll: f64,
    /// Number of layout shifts (without recent input) during the scroll pass
    pub shift_count: u32,
    /// Long animation frames during the scroll pass; `None` when the browser
    /// does not report them. Detail only, not part of any score.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_frames: Option<LongFrames>,
    /// Half-viewport scroll steps taken
    pub steps: u32,
    /// Deepest scroll offset reached (px)
    pub scrolled_px: u32,
    /// Page height when the pass ended (px)
    pub page_height_px: u32,
    /// Wall time of the pass (ms)
    pub duration_ms: u32,
    /// The time budget ended the pass before the page bottom or the step cap
    pub budget_exhausted: bool,
}

/// Long animation frames (>50 ms) seen during the scroll pass.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LongFrames {
    pub count: u32,
    /// Longest frame (ms)
    pub max_ms: f64,
    /// Sum of the blocking durations of all frames (ms)
    pub total_blocking_ms: f64,
}

/// Wall-clock budget of the scroll pass (ms); the script stops scrolling then.
const SCROLL_BUDGET_MS: u64 = 45_000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawScrollPass {
    applicable: bool,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    steps: u32,
    #[serde(default)]
    scrolled_px: u32,
    #[serde(default)]
    page_height_px: u32,
    #[serde(default)]
    duration_ms: u32,
    #[serde(default)]
    budget_exhausted: bool,
    #[serde(default)]
    cls_available: bool,
    #[serde(default)]
    loaf_available: bool,
    #[serde(default)]
    shifts: serde_json::Value,
    #[serde(default)]
    long_frames: Vec<RawLongFrame>,
}

#[derive(Deserialize)]
struct RawLongFrame {
    duration: f64,
    #[serde(default)]
    blocking: f64,
}

/// Scroll the page through once and fold the result into `vitals`: `cls`
/// becomes the larger of the load and the scroll value, the shifts are added
/// to the attribution. Call it after everything that measures the loaded
/// page (the scroll triggers lazy content) and before scoring. A pass that did
/// not run leaves `vitals` untouched and is recorded with its reason.
pub async fn run_scroll_pass(page: &Page, log: &CollectionLog, vitals: &mut WebVitals) {
    use chromiumoxide::cdp::js_protocol::runtime::EvaluateParams;
    let script =
        include_str!("js/scroll_pass.js").replace("__BUDGET_MS__", &SCROLL_BUDGET_MS.to_string());
    let collected = match EvaluateParams::builder()
        .expression(script)
        .await_promise(true)
        .return_by_value(true)
        .build()
    {
        Err(_) => Collected::Failed(crate::contracts::collection::reason::EVALUATION_FAILED),
        Ok(params) => {
            let bound = std::time::Duration::from_millis(SCROLL_BUDGET_MS + 6_000);
            match tokio::time::timeout(bound, page.execute(params)).await {
                Ok(Ok(result)) => crate::contracts::collection::decode_js::<RawScrollPass>(
                    result.result.result.value.as_ref(),
                ),
                _ => Collected::Failed(crate::contracts::collection::reason::EVALUATION_FAILED),
            }
        }
    };
    let outcome = match collected.into_measurement() {
        Ok(raw) => fold_scroll_pass(vitals, raw),
        Err(state) => state,
    };
    log.record(&SCROLL_PASS, outcome);
}

/// Pure part of [`run_scroll_pass`]: the state of the collection and, when
/// the pass measured, the change to `vitals`.
fn fold_scroll_pass(vitals: &mut WebVitals, raw: RawScrollPass) -> Collected<()> {
    if !raw.applicable {
        return match raw.reason.as_deref() {
            Some("page_not_scrollable") => Collected::NotApplicable("page_not_scrollable"),
            Some("observer_not_installed") => Collected::Failed("observer_not_installed"),
            _ => Collected::Failed(crate::contracts::collection::reason::SCHEMA_MISMATCH),
        };
    }
    let Some(load) = vitals.cls.as_ref().map(|m| m.value) else {
        // No CLS from the load either: nothing to combine the scroll value with.
        return Collected::Unsupported("entry_type_not_supported");
    };
    if !raw.cls_available {
        return Collected::Unsupported("entry_type_not_supported");
    }
    let shifts = parse_cls_shifts(&raw.shifts);
    let cls_scroll = session_window_cls(&shifts);
    let long_frames = raw.loaf_available.then(|| LongFrames {
        count: raw.long_frames.len() as u32,
        max_ms: raw
            .long_frames
            .iter()
            .map(|f| f.duration)
            .fold(0.0, f64::max),
        total_blocking_ms: raw.long_frames.iter().fold(0.0, |sum, f| sum + f.blocking),
    });
    let nothing_seen = shifts.is_empty() && raw.long_frames.is_empty();
    let combined = load.max(cls_scroll);
    vitals.cls = Some(VitalMetric::new(combined, CLS_LIMITS.0, CLS_LIMITS.1));
    vitals.cls_attribution.extend(shifts.iter().cloned());
    vitals.scroll_pass = Some(ScrollPass {
        cls_load: load,
        cls_scroll,
        shift_count: shifts.len() as u32,
        long_frames,
        steps: raw.steps,
        scrolled_px: raw.scrolled_px,
        page_height_px: raw.page_height_px,
        duration_ms: raw.duration_ms,
        budget_exhausted: raw.budget_exhausted,
    });
    if nothing_seen {
        Collected::Empty(())
    } else {
        Collected::Measured(())
    }
}

/// Re-tag a vitals set's directly-measured metrics (LCP, FCP, CLS, TBT) as
/// captured under the Lighthouse mobile throttle. Estimated metrics (TTI,
/// Speed Index, INP) keep their `estimated_lab` provenance. Applied when the
/// throttled LhMobile pass is adopted as the canonical report measurement, so
/// the JSON honestly reflects that the headline vitals are throttled.
pub fn mark_throttled_mobile(vitals: &mut WebVitals) {
    fn tag(slot: &mut Option<VitalMetric>) {
        if let Some(metric) = slot.take() {
            *slot = Some(metric.into_throttled_mobile());
        }
    }
    tag(&mut vitals.lcp);
    tag(&mut vitals.fcp);
    tag(&mut vitals.cls);
    tag(&mut vitals.tbt);
}

fn parse_shift_rect(val: &serde_json::Value) -> Option<ShiftRect> {
    if val.is_null() {
        return None;
    }
    Some(ShiftRect {
        top: val["top"].as_f64().unwrap_or(0.0),
        left: val["left"].as_f64().unwrap_or(0.0),
        bottom: val["bottom"].as_f64().unwrap_or(0.0),
        right: val["right"].as_f64().unwrap_or(0.0),
    })
}

/// Values collected by the pre-injected PerformanceObserver script.
struct PreinjectedVitals {
    lcp: f64,
    lcp_element: Option<LcpElement>,
    /// Every long task observed since navigation.
    long_tasks: Vec<LongTask>,
    tbt_available: bool,
    cls_available: bool,
    cls: f64,
    /// Per-shift CLS entries (#135)
    cls_shifts: Vec<ClsShift>,
    /// Max event/interaction duration captured by event-timing or first-input (#134)
    inp_duration: f64,
}

/// Read the current LCP value from the pre-injected global.
///
/// Returns `None` if no LCP was captured yet or the script was not injected.
pub async fn finalize_lcp(page: &Page) -> Result<Option<f64>> {
    let result = page
        .evaluate("window.__ams_lcp || 0")
        .await
        .map_err(|e| AuditError::CdpError(format!("LCP read failed: {}", e)))?;

    let val = result.value().and_then(|v| v.as_f64()).unwrap_or(0.0);
    Ok(if val > 0.0 { Some(val) } else { None })
}

/// How long the measurement waits for the `load` event once navigation has
/// returned (Lighthouse: `maxWaitForLoad`, 45 s). It is the window the page
/// gets to finish loading, independent of the page-load timeout: a short
/// `-t` ends the navigation early, but must not end the observation before
/// the page's own late content (a cookie banner, a hero) has been painted.
const LOAD_WAIT_MS: u64 = 45_000;

/// Wait for LCP and TBT to stabilize before reading vitals.
///
/// **Phase 0 – load**: waits for `document.readyState == "complete"`, at most
/// [`LOAD_WAIT_MS`]. Navigation returns at `interactive`; under a CPU and
/// network throttle the `load` event comes seconds later, and what is painted
/// until then is part of the LCP. Without this the LCP depended on `-t`
/// (land.nrw: 2.4 s with `-t 20`, 11.2 s with the default).
///
/// **Phase 1 – LCP**: polls `window.__ams_lcp` every 250 ms (up to ~3 s)
/// until an LCP entry is captured.
///
/// **Phase 2 – CPU quiet**: JS bundles execute *after* LCP fires, so long
/// tasks are not yet visible when LCP > 0. Polls the long-task count every
/// 200 ms and stops once it has not changed for 1 s — Lighthouse's
/// `cpuQuietThresholdMs` — or after 8 s. Late tasks inside that window are
/// observed; whether they count is decided by the FCP→TTI window (#770).
async fn wait_for_vitals_stable(page: &Page) {
    // Phase 0: wait for the load event
    let load_deadline = std::time::Instant::now() + std::time::Duration::from_millis(LOAD_WAIT_MS);
    loop {
        let state = page
            .evaluate("document.readyState")
            .await
            .ok()
            .and_then(|r| r.value().and_then(|v| v.as_str().map(str::to_owned)));
        if state.as_deref() == Some("complete") {
            break;
        }
        if std::time::Instant::now() >= load_deadline {
            debug!(
                "load event not reached within {LOAD_WAIT_MS} ms; reading the vitals as they are"
            );
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }

    // Phase 1: wait for first LCP entry
    for _ in 0..11u8 {
        let lcp = page
            .evaluate("window.__ams_lcp || 0")
            .await
            .ok()
            .and_then(|r| r.value().and_then(|v| v.as_f64()))
            .unwrap_or(0.0);
        if lcp > 0.0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }

    // Phase 2: wait until no new long task appeared for 1 s.
    let mut last_count = -1.0_f64;
    let mut stable_ticks: u8 = 0;
    for _ in 0..40u8 {
        let count = page
            .evaluate("(window.__ams_long_tasks || []).length")
            .await
            .ok()
            .and_then(|r| r.value().and_then(|v| v.as_f64()))
            .unwrap_or(0.0);
        if count == last_count {
            stable_ticks += 1;
            if stable_ticks >= 5 {
                debug!("Main thread quiet with {count} long tasks");
                break;
            }
        } else {
            stable_ticks = 0;
        }
        last_count = count;
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

/// Extract Core Web Vitals from a page
///
/// # Arguments
/// * `page` - The chromiumoxide Page to extract metrics from
///
/// # Returns
/// * `Ok(WebVitals)` - The extracted performance metrics
/// * `Err(AuditError)` - If extraction fails
pub async fn extract_web_vitals(page: &Page, log: &CollectionLog) -> Result<WebVitals> {
    info!("Extracting Core Web Vitals...");

    wait_for_vitals_stable(page).await;

    let mut vitals = WebVitals::default();

    // Read pre-injected observer globals first (Lighthouse-style, captures
    // from first paint). Without them LCP can still come from CDP, but CLS
    // and TBT cannot be measured at all.
    let observers = log
        .record(&OBSERVERS, collect_preinjected_vitals(page).await)
        .into_value();
    let observed = observers.is_some();
    let preinjected = observers.unwrap_or(PreinjectedVitals {
        lcp: 0.0,
        lcp_element: None,
        long_tasks: vec![],
        tbt_available: false,
        cls_available: false,
        cls: 0.0,
        cls_shifts: vec![],
        inp_duration: 0.0,
    });

    // LCP from the observer (0 = no candidate captured).
    if preinjected.lcp > 0.0 && preinjected.lcp < 300_000.0 {
        vitals.lcp = Some(VitalMetric::new(
            preinjected.lcp,
            LCP_LIMITS.0,
            LCP_LIMITS.1,
        ));
        debug!("LCP (preinjected): {:.0}ms", preinjected.lcp);
        vitals.lcp_element = preinjected.lcp_element.clone();
    }
    // CLS: 0.0 is a valid perfect score when the observer ran. Use the
    // session-window maximum (the current CWV definition) computed from the
    // per-shift list, not the cumulative sum the observer accumulates — the
    // latter overcounts pages that shift repeatedly during lazy-loading.
    let cls_session = session_window_cls(&preinjected.cls_shifts);
    vitals.cls = preinjected
        .cls_available
        .then(|| VitalMetric::new(cls_session, CLS_LIMITS.0, CLS_LIMITS.1));
    debug!(
        "CLS session-window: {:.4} (cumulative was {:.4})",
        cls_session, preinjected.cls
    );

    // CLS attribution (#135)
    vitals.cls_attribution = preinjected.cls_shifts.clone();

    // INP (#134): event-timing or first-input duration; 0 = no interaction captured.
    // In headless audits interactions rarely fire, so 0 means "not measurable" and
    // we leave the field empty rather than reporting a misleading 0ms.
    if preinjected.inp_duration > 0.0 {
        vitals.inp = Some(VitalMetric::new(preinjected.inp_duration, 200.0, 500.0).estimated());
        debug!("INP (event-timing): {:.0}ms", preinjected.inp_duration);
    }

    // Get performance metrics via CDP for FCP, DCL and heap (the node count comes from the page itself)
    let metrics_response = match page.execute(GetMetricsParams::default()).await {
        Ok(response) => {
            log.record(&CDP_METRICS, Collected::Measured(()));
            response
        }
        Err(e) => {
            log.record(
                &CDP_METRICS,
                Collected::<()>::Failed(crate::contracts::collection::reason::CDP_COMMAND_FAILED),
            );
            return Err(AuditError::CdpError(format!(
                "Failed to get metrics: {}",
                e
            )));
        }
    };

    for metric in &metrics_response.metrics {
        let value = metric.value;
        match metric.name.as_str() {
            "FirstContentfulPaint" => {
                let ms = value * 1000.0;
                if ms > 0.0 && ms < 300_000.0 {
                    vitals.fcp = Some(VitalMetric::new(ms, FCP_LIMITS.0, FCP_LIMITS.1));
                    debug!("FCP (CDP): {:.0}ms", ms);
                }
            }
            "LargestContentfulPaint" if vitals.lcp.is_none() => {
                // Only use CDP LCP as fallback when pre-injected observer missed it
                let ms = value * 1000.0;
                if ms > 0.0 && ms < 300_000.0 {
                    vitals.lcp = Some(VitalMetric::new(ms, LCP_LIMITS.0, LCP_LIMITS.1));
                    debug!("LCP (CDP fallback): {:.0}ms", ms);
                }
            }
            "DomContentLoaded" => {
                let ms = value * 1000.0;
                if ms > 0.0 && ms < 300_000.0 {
                    vitals.dom_content_loaded = Some(ms);
                }
            }
            "JSHeapUsedSize" => {
                vitals.js_heap_size = Some(value as i64);
            }
            _ => {}
        }
    }

    // Navigation and paint timing (FCP/LCP fallback, TTFB, load, domInteractive).
    let js_metrics = log
        .record(&NAVIGATION_TIMING, extract_js_metrics(page).await)
        .into_value();
    let mut dom_interactive_ms = 0.0;
    if let Some(js_metrics) = js_metrics {
        if vitals.fcp.is_none() {
            vitals.fcp = js_metrics.vitals.fcp;
        }
        if vitals.lcp.is_none() {
            vitals.lcp = js_metrics.vitals.lcp;
        }
        vitals.dom_nodes = js_metrics.vitals.dom_nodes;
        vitals.dom_elements = js_metrics.vitals.dom_elements;
        vitals.ttfb = js_metrics.vitals.ttfb;
        vitals.load_time = js_metrics.vitals.load_time;
        if vitals.dom_content_loaded.is_none() {
            vitals.dom_content_loaded = js_metrics
                .vitals
                .dom_content_loaded
                .filter(|dcl| *dcl > 0.0 && *dcl < 300_000.0);
        }
        dom_interactive_ms = js_metrics.dom_interactive;
    }

    // TTI and TBT over the reference window FCP→TTI (#770). Both need FCP;
    // TBT also needs the long-task observer.
    if let Some(fcp) = vitals.fcp.as_ref().map(|m| m.value) {
        let tti_ms = estimate_tti(fcp, &preinjected.long_tasks, dom_interactive_ms);
        if tti_ms > 0.0 && tti_ms < 300_000.0 {
            vitals.tti = Some(VitalMetric::new(tti_ms, TTI_LIMITS.0, TTI_LIMITS.1).estimated());
            debug!("TTI (lab proxy): {:.0}ms", tti_ms);
        }
        if preinjected.tbt_available {
            let tbt = total_blocking_time(fcp, tti_ms, &preinjected.long_tasks);
            vitals.tbt = Some(VitalMetric::new(tbt, TBT_LIMITS.0, TBT_LIMITS.1));
            debug!("TBT (FCP→TTI): {:.0}ms", tbt);
        }
    }

    // Speed Index (#137): heuristic proxy = 0.35·FCP + 0.65·LCP. Real Speed
    // Index requires video-frame analysis; this estimate is diagnostic and
    // carries no score weight.
    if let (Some(fcp), Some(lcp)) = (&vitals.fcp, &vitals.lcp) {
        let si = speed_index_metric(fcp.value, lcp.value);
        debug!("Speed Index (heuristic): {:.0}ms", si.value);
        vitals.speed_index = Some(si);
    }

    record_metric_states(log, &vitals, observed, &preinjected);

    info!(
        "Web Vitals extracted: LCP={:?}ms, FCP={:?}ms, CLS={:?}, TBT={:?}ms, TTI={:?}ms, INP={:?}ms",
        vitals.lcp.as_ref().map(|v| v.value as i64),
        vitals.fcp.as_ref().map(|v| v.value as i64),
        vitals.cls.as_ref().map(|v| v.value),
        vitals.tbt.as_ref().map(|v| v.value as i64),
        vitals.tti.as_ref().map(|v| v.value as i64),
        vitals.inp.as_ref().map(|v| v.value as i64),
    );

    Ok(vitals)
}

/// One record per core metric: measured, failed (with why) or unsupported
/// by the browser (#769).
fn record_metric_states(
    log: &CollectionLog,
    vitals: &WebVitals,
    observed: bool,
    preinjected: &PreinjectedVitals,
) {
    let state = |metric: &Option<VitalMetric>, missing: Collected<()>| match metric {
        Some(m) if m.value.is_finite() && m.value >= 0.0 => Collected::Measured(()),
        Some(_) => Collected::Failed("invalid_metric_value"),
        None => missing,
    };
    let observer_missing = |supported: bool| {
        if !observed {
            Collected::Failed("observer_not_installed")
        } else if !supported {
            Collected::Unsupported("entry_type_not_supported")
        } else {
            Collected::Failed("metric_not_captured")
        }
    };
    log.record(
        &LCP,
        state(&vitals.lcp, Collected::Failed("metric_not_captured")),
    );
    log.record(
        &FCP,
        state(&vitals.fcp, Collected::Failed("metric_not_captured")),
    );
    log.record(
        &CLS,
        state(&vitals.cls, observer_missing(preinjected.cls_available)),
    );
    log.record(
        &TBT,
        state(
            &vitals.tbt,
            if vitals.fcp.is_none() && observed && preinjected.tbt_available {
                Collected::Failed("fcp_not_captured")
            } else {
                observer_missing(preinjected.tbt_available)
            },
        ),
    );
}

/// Navigation and paint timing read via the Performance API.
struct JsMetrics {
    vitals: WebVitals,
    dom_interactive: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawNavigationTiming {
    ttfb: Option<f64>,
    load_time: Option<f64>,
    dom_content_loaded: Option<f64>,
    dom_interactive: Option<f64>,
    fcp: Option<f64>,
    lcp: Option<f64>,
    dom_nodes: Option<i64>,
    dom_elements: Option<i64>,
}

/// Extract metrics via JavaScript Performance API. A missing or malformed
/// result is a failed collection, not a page without timing (#769).
async fn extract_js_metrics(page: &Page) -> Collected<JsMetrics> {
    let js_code = include_str!("js/navigation_metrics.js");

    evaluate_js::<RawNavigationTiming>(page, js_code)
        .await
        .map(|raw| {
            let vitals = WebVitals {
                lcp: raw
                    .lcp
                    .map(|lcp| VitalMetric::new(lcp, LCP_LIMITS.0, LCP_LIMITS.1)),
                fcp: raw
                    .fcp
                    .map(|fcp| VitalMetric::new(fcp, FCP_LIMITS.0, FCP_LIMITS.1)),
                ttfb: raw.ttfb.map(|ttfb| VitalMetric::new(ttfb, 800.0, 1800.0)),
                load_time: raw.load_time,
                dom_content_loaded: raw.dom_content_loaded,
                dom_nodes: raw.dom_nodes,
                dom_elements: raw.dom_elements,
                ..Default::default()
            };
            JsMetrics {
                vitals,
                dom_interactive: raw.dom_interactive.unwrap_or(0.0),
            }
        })
}

/// Detect implausible or structurally unmeasurable metrics in a headless CDP audit.
///
/// Returns a list of warning keys that document known limitations so consumers
/// can adjust score interpretation or surface the caveats in reports.
///
/// Warning keys (issue #291):
/// - `"lcp_not_measured"` — LCP absent (observer missed it, e.g. under LhMobile throttle)
/// - `"speed_index_fallback_to_lcp"` — Speed Index equals LCP (no independent value)
/// - `"tti_fallback_to_lcp"` — TTI equals LCP (no independent value)
/// - `"inp_not_measured"` — INP absent (headless has no user interaction)
pub fn validate_metrics(vitals: &WebVitals) -> Vec<String> {
    let mut warnings = Vec::new();

    if vitals.lcp.is_none() {
        warnings.push("lcp_not_measured".to_string());
    }

    // No "TBT = 0 on a slow page" warning: a static page on a slow network
    // has a late LCP and no long tasks at all (#770).

    if let (Some(si), Some(lcp)) = (&vitals.speed_index, &vitals.lcp) {
        if (si.value - lcp.value).abs() < f64::EPSILON {
            warnings.push("speed_index_fallback_to_lcp".to_string());
        }
    }

    if let (Some(tti), Some(lcp)) = (&vitals.tti, &vitals.lcp) {
        if (tti.value - lcp.value).abs() < f64::EPSILON {
            warnings.push("tti_fallback_to_lcp".to_string());
        }
    }

    if vitals.inp.is_none() {
        warnings.push("inp_not_measured".to_string());
    }

    warnings
}

/// Counter-cases of the vitals collectors (#769): observers that never ran
/// leave CLS and TBT failed, not zero; a browser without the entry type
/// leaves them unsupported; the script result decodes strictly.
#[cfg(test)]
pub(crate) fn counter_cases() {
    use crate::contracts::collection::{assert_js_contract, CollectionState};
    assert_js_contract::<RawObservers>(serde_json::json!({
        "lcp": 0, "longTasks": [], "tbtAvailable": true, "cls": 0,
        "clsAvailable": true, "clsShifts": [], "inpDuration": 0
    }));
    assert_js_contract::<RawNavigationTiming>(serde_json::json!({}));
    assert_js_contract::<RawScrollPass>(serde_json::json!({ "applicable": false }));
    scroll_pass_counter_cases();

    let states = |vitals: &WebVitals, observed: bool, supported: bool| {
        let log = CollectionLog::new();
        let preinjected = PreinjectedVitals {
            lcp: 0.0,
            lcp_element: None,
            long_tasks: vec![],
            tbt_available: supported,
            cls_available: supported,
            cls: 0.0,
            cls_shifts: vec![],
            inp_duration: 0.0,
        };
        record_metric_states(&log, vitals, observed, &preinjected);
        log.into_records()
            .into_iter()
            .map(|r| (r.collector, r.state, r.reason_code))
            .collect::<Vec<_>>()
    };
    let none = WebVitals::default();
    for (collector, state, reason) in states(&none, false, false) {
        assert_eq!(state, CollectionState::Failed, "{collector}");
        if collector == "performance.cls" || collector == "performance.tbt" {
            assert_eq!(reason.as_deref(), Some("observer_not_installed"));
        }
    }
    let unsupported = states(&none, true, false);
    assert!(unsupported
        .iter()
        .any(|(c, s, _)| c == "performance.cls" && *s == CollectionState::Unsupported));
    let measured = WebVitals {
        lcp: Some(VitalMetric::new(1000.0, 2500.0, 4000.0)),
        fcp: Some(VitalMetric::new(500.0, 1800.0, 3000.0)),
        cls: Some(VitalMetric::new(0.0, 0.1, 0.25)),
        tbt: Some(VitalMetric::new(0.0, 200.0, 600.0)),
        ..Default::default()
    };
    assert!(states(&measured, true, true)
        .iter()
        .all(|(_, s, _)| *s == CollectionState::Measured));
    let invalid = WebVitals {
        cls: Some(VitalMetric::new(f64::NAN, 0.1, 0.25)),
        ..measured
    };
    assert!(states(&invalid, true, true)
        .iter()
        .any(|(c, s, _)| c == "performance.cls" && *s == CollectionState::Failed));
}

/// The scroll pass records why it did not change the load CLS.
#[cfg(test)]
fn scroll_pass_counter_cases() {
    use crate::contracts::collection::CollectionState;
    let raw = |json: serde_json::Value| -> RawScrollPass { serde_json::from_value(json).unwrap() };
    let loaded = || WebVitals {
        cls: Some(VitalMetric::new(0.02, CLS_LIMITS.0, CLS_LIMITS.1)),
        ..Default::default()
    };
    let state = |json: serde_json::Value| {
        let mut v = loaded();
        let c = fold_scroll_pass(&mut v, raw(json));
        (c.state(), v)
    };
    // Not scrollable: not applicable, CLS untouched.
    let (s, v) = state(serde_json::json!({"applicable": false, "reason": "page_not_scrollable"}));
    assert_eq!(s, CollectionState::NotApplicable);
    assert_eq!(v.cls.unwrap().value, 0.02);
    assert!(v.scroll_pass.is_none());
    // Observer missing: a failure, not an empty page.
    let (s, _) =
        state(serde_json::json!({"applicable": false, "reason": "observer_not_installed"}));
    assert_eq!(s, CollectionState::Failed);
    // Browser without layout-shift entries.
    let (s, _) = state(serde_json::json!({"applicable": true, "clsAvailable": false}));
    assert_eq!(s, CollectionState::Unsupported);
    // Scrolled, nothing happened: a valid empty measurement.
    let (s, v) = state(serde_json::json!({"applicable": true, "clsAvailable": true, "shifts": []}));
    assert_eq!(s, CollectionState::Empty);
    assert_eq!(v.cls.unwrap().value, 0.02);
    // Scrolled, shifted: CLS is the larger of load and scroll.
    let (s, v) = state(serde_json::json!({
        "applicable": true, "clsAvailable": true, "loafAvailable": true,
        "shifts": [{"value": 0.3, "startTime": 9000.0, "sources": []}],
        "longFrames": [{"duration": 120.0, "blocking": 70.0}]
    }));
    assert_eq!(s, CollectionState::Measured);
    assert!((v.cls.as_ref().unwrap().value - 0.3).abs() < 1e-9);
    let pass = v.scroll_pass.unwrap();
    assert_eq!(pass.cls_load, 0.02);
    assert_eq!(pass.long_frames.unwrap().count, 1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(start: f64, duration: f64) -> LongTask {
        LongTask { start, duration }
    }

    #[test]
    fn tti_ends_with_the_last_task_before_a_quiet_window() {
        // FCP 1000; tasks end at 1300 and 2500; a task 6 s later lies after
        // the first 5 s quiet window and does not move TTI.
        let tasks = [
            task(1200.0, 100.0),
            task(2300.0, 200.0),
            task(8000.0, 300.0),
        ];
        assert_eq!(estimate_tti(1000.0, &tasks, 900.0), 2500.0);
        // No long task after FCP: TTI is FCP (or domInteractive, if later).
        assert_eq!(estimate_tti(1000.0, &[task(200.0, 300.0)], 1200.0), 1200.0);
    }

    #[test]
    fn tbt_counts_only_the_fcp_to_tti_window() {
        let tasks = [
            task(0.0, 400.0),    // before FCP (500): not counted
            task(450.0, 150.0),  // clipped to 500–600: 100 ms → 50 blocking
            task(1000.0, 120.0), // 70 blocking
            task(9000.0, 500.0), // after TTI: not counted
        ];
        let tti = estimate_tti(500.0, &tasks, 0.0);
        assert_eq!(tti, 1120.0);
        assert_eq!(total_blocking_time(500.0, tti, &tasks), 120.0);
    }

    #[test]
    fn no_long_task_gives_positive_zero_blocking_time() {
        let tbt = total_blocking_time(500.0, 900.0, &[]);
        assert_eq!(tbt, 0.0);
        assert!(tbt.is_sign_positive(), "printed as -0ms otherwise");
    }

    #[test]
    fn late_long_task_after_load_still_blocks() {
        // #770: a task long after `load` but before the quiet window counts —
        // the old load+100 ms cut-off dropped it.
        let tasks = [task(3_000.0, 250.0)];
        let tti = estimate_tti(800.0, &tasks, 600.0);
        assert_eq!(total_blocking_time(800.0, tti, &tasks), 200.0);
    }

    #[test]
    fn slow_static_page_is_no_tbt_warning() {
        // #770: a late LCP without long tasks is a valid measurement.
        let vitals = WebVitals {
            lcp: Some(VitalMetric::new(4_500.0, 2500.0, 4000.0)),
            tbt: Some(VitalMetric::new(0.0, 200.0, 600.0)),
            inp: Some(VitalMetric::new(50.0, 200.0, 500.0)),
            ..Default::default()
        };
        assert!(validate_metrics(&vitals).is_empty());
    }

    #[test]
    fn test_vital_metric_good() {
        let metric = VitalMetric::new(1500.0, 2500.0, 4000.0);
        assert!(metric.is_good());
        assert_eq!(metric.rating, "good");
    }

    #[test]
    fn test_vital_metric_needs_improvement() {
        let metric = VitalMetric::new(3000.0, 2500.0, 4000.0);
        assert!(!metric.is_good());
        assert_eq!(metric.rating, "needs-improvement");
    }

    #[test]
    fn test_vital_metric_poor() {
        let metric = VitalMetric::new(5000.0, 2500.0, 4000.0);
        assert!(!metric.is_good());
        assert_eq!(metric.rating, "poor");
    }

    #[test]
    fn test_measurement_context_defaults_to_lab_headless() {
        let metric = VitalMetric::new(1500.0, 2500.0, 4000.0);
        assert_eq!(metric.measurement, MeasurementContext::LabHeadless);
        assert!(!metric.is_estimated());

        let json = serde_json::to_string(&metric).unwrap();
        assert!(json.contains("\"measurement\":\"lab_headless\""));
    }

    #[test]
    fn test_estimated_marks_metric_as_estimated_lab() {
        let metric = VitalMetric::new(3000.0, 3800.0, 7300.0).estimated();
        assert_eq!(metric.measurement, MeasurementContext::EstimatedLab);
        assert!(metric.is_estimated());

        let json = serde_json::to_string(&metric).unwrap();
        assert!(json.contains("\"measurement\":\"estimated_lab\""));
    }

    #[test]
    fn test_web_vitals_good_count() {
        let vitals = WebVitals {
            lcp: Some(VitalMetric::new(2000.0, 2500.0, 4000.0)),
            fcp: Some(VitalMetric::new(1500.0, 1800.0, 3000.0)),
            cls: Some(VitalMetric::new(0.05, 0.1, 0.25)),
            ..Default::default()
        };

        assert_eq!(vitals.good_count(), 3);
        assert_eq!(vitals.available_count(), 3);
    }

    fn shift(value: f64, start_time_ms: f64) -> ClsShift {
        ClsShift {
            value,
            start_time_ms,
            sources: vec![],
        }
    }

    #[test]
    fn session_window_cls_matches_cwv_definition() {
        // No shifts -> 0.
        assert_eq!(session_window_cls(&[]), 0.0);

        // Shifts within one 5 s window, <1 s apart -> summed.
        let one_window = [shift(0.1, 500.0), shift(0.2, 1000.0), shift(0.05, 1500.0)];
        assert!((session_window_cls(&one_window) - 0.35).abs() < 1e-9);

        // A >1 s gap splits windows; CLS is the MAX window, not the sum.
        // Window A = 0.1+0.1 = 0.2; gap; Window B = 0.4 -> max 0.4 (cumulative
        // sum would be 0.6).
        let two_windows = [
            shift(0.1, 0.0),
            shift(0.1, 500.0),
            shift(0.4, 3000.0), // 2.5 s after previous shift -> new window
        ];
        assert!((session_window_cls(&two_windows) - 0.4).abs() < 1e-9);

        // Shifts spaced <1 s apart but spanning >5 s start a fresh window once
        // the 5 s cap is exceeded.
        let long_run: Vec<ClsShift> = (0..10).map(|i| shift(0.1, i as f64 * 800.0)).collect();
        // Window 1 covers 0..5000ms = 7 shifts (0,800,..,4800) = 0.7; the cap
        // resets at 5600ms, so a single window never sums all ten.
        let cls = session_window_cls(&long_run);
        assert!(cls < 1.0, "expected windowed value <1.0, got {cls}");
        assert!(cls >= 0.7 - 1e-9, "first window should sum ~0.7, got {cls}");
    }

    #[test]
    fn mark_throttled_mobile_tags_direct_metrics_only() {
        let mut v = WebVitals {
            lcp: Some(VitalMetric::new(3800.0, 2500.0, 4000.0)),
            cls: Some(VitalMetric::new(0.05, 0.1, 0.25)),
            tbt: Some(VitalMetric::new(450.0, 200.0, 600.0)),
            // Estimated metric: must keep its estimated provenance.
            speed_index: Some(VitalMetric::new(4200.0, 3400.0, 5800.0).estimated()),
            ..Default::default()
        };
        mark_throttled_mobile(&mut v);
        assert_eq!(
            v.lcp.unwrap().measurement,
            MeasurementContext::LabThrottledMobile
        );
        assert_eq!(
            v.cls.unwrap().measurement,
            MeasurementContext::LabThrottledMobile
        );
        assert_eq!(
            v.tbt.unwrap().measurement,
            MeasurementContext::LabThrottledMobile
        );
        // Estimated stays estimated.
        assert_eq!(
            v.speed_index.unwrap().measurement,
            MeasurementContext::EstimatedLab
        );
    }

    #[test]
    fn validate_metrics_speed_index_fallback() {
        let lcp_val = 3200.0;
        let vitals = WebVitals {
            lcp: Some(VitalMetric::new(lcp_val, 2500.0, 4000.0)),
            speed_index: Some(VitalMetric::new(lcp_val, 3800.0, 5800.0).estimated()),
            ..Default::default()
        };
        let warnings = validate_metrics(&vitals);
        assert!(
            warnings.contains(&"speed_index_fallback_to_lcp".to_string()),
            "must warn when SpeedIndex == LCP"
        );
    }

    #[test]
    fn validate_metrics_no_warnings_on_good_data() {
        let vitals = WebVitals {
            tbt: Some(VitalMetric::new(120.0, 200.0, 600.0)),
            lcp: Some(VitalMetric::new(2000.0, 2500.0, 4000.0)),
            speed_index: Some(VitalMetric::new(1800.0, 3800.0, 5800.0).estimated()),
            tti: Some(VitalMetric::new(3500.0, 3800.0, 7300.0).estimated()),
            inp: Some(VitalMetric::new(150.0, 200.0, 500.0).estimated()),
            ..Default::default()
        };
        let warnings = validate_metrics(&vitals);
        assert!(
            !warnings.contains(&"tbt_zero_heavy_page".to_string()),
            "no tbt_zero_heavy_page when TBT>0"
        );
        assert!(
            !warnings.contains(&"speed_index_fallback_to_lcp".to_string()),
            "no speed_index_fallback when SI != LCP"
        );
        assert!(
            !warnings.contains(&"inp_not_measured".to_string()),
            "no inp_not_measured when INP is present"
        );
    }

    #[test]
    fn validate_metrics_inp_always_warned_in_headless() {
        let vitals = WebVitals::default(); // no INP
        let warnings = validate_metrics(&vitals);
        assert!(
            warnings.contains(&"inp_not_measured".to_string()),
            "inp_not_measured must be present when inp is None"
        );
    }

    #[test]
    fn validate_metrics_lcp_not_measured_when_absent() {
        let vitals = WebVitals::default(); // no LCP
        let warnings = validate_metrics(&vitals);
        assert!(
            warnings.contains(&"lcp_not_measured".to_string()),
            "lcp_not_measured must be present when lcp is None (#285)"
        );
    }

    #[test]
    fn validate_metrics_no_lcp_warning_when_lcp_present() {
        let vitals = WebVitals {
            lcp: Some(VitalMetric::new(2000.0, 2500.0, 4000.0)),
            ..Default::default()
        };
        let warnings = validate_metrics(&vitals);
        assert!(
            !warnings.contains(&"lcp_not_measured".to_string()),
            "no lcp_not_measured when lcp is present"
        );
    }
}
