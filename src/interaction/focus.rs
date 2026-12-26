//! Focus tracking utilities.
//!
//! Builds the `FocusSnapshot` that accompanies each `AXSnapshot` in a
//! journey. Phase 2 adds focus-indicator detection via computed style.

use chromiumoxide::cdp::browser_protocol::dom::DescribeNodeParams;
use chromiumoxide::cdp::js_protocol::runtime::EvaluateParams;
use chromiumoxide::Page;
use serde_json::Value;

use crate::accessibility::{FocusIndicatorStatus, FocusSnapshot, Rect};
use crate::error::{AuditError, Result};

/// JS, das den **tatsächlich** fokussierten Knoten zurückgibt.
///
/// `document.activeElement` hält bei Fokus innerhalb eines Shadow Roots den
/// Host, nicht das fokussierte Element. Die Schleife steigt hinab, solange
/// ein Shadow Root ein eigenes `activeElement` führt.
const DEEP_ACTIVE_ELEMENT_JS: &str = include_str!("js/deep_active_element.js");

/// Die Backend-Node-ID des fokussierten Elements.
///
/// Ohne sie bleibt [`FocusSnapshot::active_backend_node_id`] leer, und jede
/// Aussage der Form „steht der Fokus innerhalb dieses Dialogs?" läuft ins
/// Leere: die Zugehörigkeit im Accessibility-Tree wird über Backend-IDs
/// entschieden, nicht über Selektortexte.
///
/// Zwei CDP-Aufrufe, deshalb nur bei einer Aufnahme und nicht bei jedem
/// Tab-Schritt. `None`, wenn kein Element fokussiert ist oder die Auflösung
/// fehlschlägt — beides ist „nicht beobachtet", kein Fokus auf `body`.
pub async fn capture_focus_backend_id(page: &Page) -> Option<i64> {
    let params = EvaluateParams::builder()
        .expression(DEEP_ACTIVE_ELEMENT_JS.to_string())
        .return_by_value(false)
        .build()
        .ok()?;
    let evaluated = page.execute(params).await.ok()?;
    let object_id = evaluated.result.result.object_id.clone()?;

    let describe = DescribeNodeParams::builder().object_id(object_id).build();
    let described = page.execute(describe).await.ok()?;
    Some(*described.result.node.backend_node_id.inner())
}

/// JS that returns a description of `document.activeElement`, including
/// visibility flags used by the journey evaluator. `null` when no element
/// has focus (or only body/documentElement, which we treat as "no focus").
const ACTIVE_ELEMENT_JS: &str = include_str!("js/active_element.js");

/// JS that collects all focusable elements on the page in DOM order and
/// returns their selectors. Used by the tab-walk evaluator to detect
/// reverse jumps in tab order.
///
/// Filter logic mirrors what the browser treats as keyboard-reachable:
/// - explicit interactive elements: `<a href>`, `<button>`, form controls
/// - any element with positive or zero `tabindex`
/// - `contenteditable` regions
/// - excludes `disabled` controls and `tabindex="-1"` (HTMLElement.tabIndex < 0)
const COLLECT_FOCUSABLES_JS: &str = include_str!("js/collect_focusables.js");

/// Collect the in-DOM-order selectors of all focusable elements on the
/// page. Used as the reference order by `evaluate::tab_walk_order`.
///
/// Returns an empty vector on evaluation failure rather than an error —
/// missing DOM-order data simply means we cannot detect out-of-order jumps.
pub async fn collect_focusable_dom_order(page: &Page) -> Vec<String> {
    let Ok(params) = EvaluateParams::builder()
        .expression(COLLECT_FOCUSABLES_JS.to_string())
        .return_by_value(true)
        .build()
    else {
        return Vec::new();
    };
    let Ok(result) = page.execute(params).await else {
        return Vec::new();
    };
    let Some(value) = result.result.result.value.clone() else {
        return Vec::new();
    };
    let Some(arr) = value.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| v.as_str().map(|s| s.to_string()))
        .collect()
}

/// JS that moves the sequential focus navigation starting point to the start
/// of the document (focus a temporary node at the top of `<body>`, then
/// remove it).
const FOCUS_START_JS: &str = include_str!("js/focus_start.js");

/// Put the sequential focus navigation starting point at the start of the
/// document, so the next Tab reaches the first element of the tab sequence.
///
/// Steps that ran before (clicks, scrolling, focus checks) leave the starting
/// point wherever they last touched the page; a tab walk from there starts in
/// the middle and wraps around (#1316). Returns `false` when the page has no
/// `<body>` or the evaluation fails; the walk then starts from wherever the
/// browser has it.
pub async fn move_to_document_start(page: &Page) -> bool {
    evaluate_bool(page, FOCUS_START_JS).await.unwrap_or(false)
}

async fn evaluate_bool(page: &Page, script: &str) -> Option<bool> {
    let params = EvaluateParams::builder()
        .expression(script.to_string())
        .return_by_value(true)
        .build()
        .ok()?;
    let result = page.execute(params).await.ok()?;
    result.result.result.value?.as_bool()
}

/// JS that records how the focusable elements, their labels and ancestors
/// look while nothing is focused.
const FOCUS_BASELINE_JS: &str = include_str!("js/focus_baseline.js");
const FOCUS_BASELINE_REMOVE_JS: &str = include_str!("js/focus_baseline_remove.js");

/// Remember the unfocused look of the page's controls, so that
/// [`detect_focus_indicator`] can tell what the focus changes (#1392). Call it
/// while nothing is focused. Without it, an indicator the focused element does
/// not draw itself is `Ambiguous`.
pub(crate) async fn remember_unfocused_look(page: &Page) -> bool {
    evaluate_bool(page, FOCUS_BASELINE_JS)
        .await
        .unwrap_or(false)
}

/// Drop what [`remember_unfocused_look`] left in the page.
pub(crate) async fn forget_unfocused_look(page: &Page) {
    let _ = evaluate_bool(page, FOCUS_BASELINE_REMOVE_JS).await;
}

/// JS that checks whether the currently focused element has a visible focus
/// indicator: its own outline or box-shadow, or a change the focus makes to
/// the element, its pseudo-elements, its label or an ancestor.
const FOCUS_INDICATOR_JS: &str = include_str!("js/focus_indicator.js");

/// Detect whether the currently focused element has a visible focus indicator.
///
/// Returns `None` if the evaluation fails (e.g. page navigating or no focus).
pub async fn detect_focus_indicator(page: &Page) -> Option<FocusIndicatorStatus> {
    focus_indicator(page, false).await
}

/// `label_stands_in`: the element is transparent and its label shows it, so
/// only the label can show the focus (#1401).
async fn focus_indicator(page: &Page, label_stands_in: bool) -> Option<FocusIndicatorStatus> {
    let script = FOCUS_INDICATOR_JS.replace("__LABEL_STANDS_IN__", &label_stands_in.to_string());
    let params = EvaluateParams::builder()
        .expression(script)
        .return_by_value(true)
        .build()
        .ok()?;
    let result = page.execute(params).await.ok()?;
    let value = result.result.result.value?;
    let s = value.as_str()?;
    Some(match s {
        "detected" => FocusIndicatorStatus::Detected,
        "not_detected" => FocusIndicatorStatus::NotDetected,
        _ => FocusIndicatorStatus::Ambiguous,
    })
}

/// Build a `FocusSnapshot` from the current page state.
///
/// Fills selector, bounding_box, visibility flags, and focus-indicator status.
pub async fn capture_focus(page: &Page) -> Result<FocusSnapshot> {
    let params = EvaluateParams::builder()
        .expression(ACTIVE_ELEMENT_JS.to_string())
        .return_by_value(true)
        .build()
        .map_err(|e| AuditError::InteractionFailed {
            reason: format!("evaluate build failed: {e}"),
        })?;

    let result = page
        .execute(params)
        .await
        .map_err(|e| AuditError::InteractionFailed {
            reason: format!("activeElement evaluate failed: {e}"),
        })?;

    // CommandResponse<EvaluateReturns>: .result → EvaluateReturns;
    // EvaluateReturns.result → RemoteObject; RemoteObject.value → Option<Value>.
    let value = match result.result.result.value.clone() {
        Some(v) => v,
        None => return Ok(FocusSnapshot::default()),
    };
    if value.is_null() {
        return Ok(FocusSnapshot::default());
    }

    let selector = value
        .get("selector")
        .and_then(Value::as_str)
        .map(|s| s.to_string());
    let bbox = match (
        value.get("x").and_then(Value::as_f64),
        value.get("y").and_then(Value::as_f64),
        value.get("w").and_then(Value::as_f64),
        value.get("h").and_then(Value::as_f64),
    ) {
        (Some(x), Some(y), Some(w), Some(h)) => Some(Rect {
            x: x as f32,
            y: y as f32,
            width: w as f32,
            height: h as f32,
        }),
        _ => None,
    };
    let aria_hidden_chain = value
        .get("ariaHiddenChain")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let inert_chain = value
        .get("inertChain")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let hidden_by_style = value
        .get("hiddenByStyle")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let in_viewport = value
        .get("inViewport")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let media_control_missing_name = value
        .get("mediaControlMissingName")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    // visible = element has non-zero box and is not hidden by style.
    let has_area = bbox.is_some_and(|b| b.width > 0.0 && b.height > 0.0);
    let visible = has_area && !hidden_by_style;

    let label_stands_in = value
        .get("labelStandsIn")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let focus_indicator = focus_indicator(page, label_stands_in).await;

    Ok(FocusSnapshot {
        active_backend_node_id: None,
        ax_node_id: None,
        selector,
        visible,
        in_viewport,
        focus_indicator,
        bounding_box: bbox,
        obscured_by: None,
        aria_hidden_chain,
        inert_chain,
        hidden_by_style,
        media_control_missing_name,
    })
}
