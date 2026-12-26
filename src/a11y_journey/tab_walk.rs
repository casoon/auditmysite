//! Tab-walk journey: press Tab N times and record where focus ends up.
//!
//! Records a reproducible `JourneyTrace` along with the per-step
//! `FocusSnapshot`s. The trace is the evidence; `evaluate::tab_walk()`
//! turns it into `InteractiveFinding`s.
//!
//! The walk starts at the start of the document and covers one pass of the
//! tab sequence: it ends when focus comes back to the element the walk
//! started with. When that happens on Tab from the last element of the tab
//! sequence, it is the browser's normal wrap-around and not part of the page's
//! tab order (#1316); a Shift+Tab from the first element tells the two apart.

use chromiumoxide::Page;

use crate::a11y_journey::finding::{JourneyStep, JourneyTrace};
use crate::accessibility::FocusSnapshot;
use crate::error::Result;
use crate::interaction::{focus, keyboard, stability};

/// Step result when focus did not move on Tab: the walk ends there.
pub const FOCUS_STUCK: &str = "focus_stuck";

/// Step result when Tab from the last element of the tab sequence brought
/// focus back to the first one: the browser's wrap-around, which completes the
/// walk and is no jump of the page's tab order.
pub const TAB_SEQUENCE_WRAPPED: &str = "tab_sequence_wrapped";

/// Step result when focus came back to the first element from an element that
/// is not the last of the tab sequence (a script moved it): the walk ends
/// there, and the evaluator counts the step as a backward jump.
pub const TAB_SEQUENCE_CLOSED_EARLY: &str = "tab_sequence_closed_early";

/// Record of one tab-walk run: the trace plus the rich `FocusSnapshot`
/// per step. Snapshots are kept alongside (not embedded in the trace)
/// so the JSON output stays compact.
pub struct TabWalkRecord {
    pub trace: JourneyTrace,
    /// `snapshots[i]` corresponds to `trace.steps[i]`.
    pub snapshots: Vec<FocusSnapshot>,
    /// Selectors of focusable elements as they appear in the DOM, captured
    /// *before* the walk starts. Used to detect reverse jumps in tab order.
    pub dom_order: Vec<String>,
}

/// Record a tab walk of up to `max_steps` Tab presses.
///
/// Stops early when focus comes back to the first element of the walk (one
/// full pass of the tab sequence) or stops changing (loop or trap detected).
/// The returned record is *evidence only*; findings come from the evaluator.
pub async fn record(page: &Page, max_steps: usize) -> Result<TabWalkRecord> {
    let record = walk(page, max_steps).await;
    focus::forget_unfocused_look(page).await;
    record
}

async fn walk(page: &Page, max_steps: usize) -> Result<TabWalkRecord> {
    let mut trace = JourneyTrace {
        journey: "tab_walk".to_string(),
        steps: Vec::with_capacity(max_steps),
    };
    let mut snapshots: Vec<FocusSnapshot> = Vec::with_capacity(max_steps);

    // Capture the DOM order of focusable elements *before* the walk so the
    // evaluator can detect reverse jumps. Empty list on JS failure — the
    // evaluator treats that as "no order data".
    let dom_order = focus::collect_focusable_dom_order(page).await;

    // Earlier steps leave the focus navigation starting point anywhere on
    // the page; without this the walk starts mid-page and wraps around.
    if !focus::move_to_document_start(page).await {
        tracing::debug!("tab walk: could not move the focus starting point to the document start");
    }
    if !focus::remember_unfocused_look(page).await {
        tracing::debug!("tab walk: could not record the unfocused look of the controls");
    }

    // Initial focus snapshot — usually body / no element.
    let start = focus::capture_focus(page).await?;
    trace.steps.push(JourneyStep {
        action: "start".to_string(),
        target: None,
        focus: start.selector.clone(),
        result: None,
        snapshot_label: Some("initial".to_string()),
    });
    let mut last_focus_selector = start.selector.clone();
    snapshots.push(start);

    // The first element the walk reached, and the last element it reached
    // before the current step (steps where no element has focus skipped).
    let mut first_element: Option<String> = None;
    let mut previous_element: Option<String> = None;

    for i in 0..max_steps {
        keyboard::press_tab(page).await?;
        stability::settle(page).await?;
        let snap = focus::capture_focus(page).await?;
        let current = snap.selector.clone();

        let back_at_first = current.is_some() && current == first_element;

        let result = if back_at_first {
            if previous_element.is_some()
                && previous_in_tab_sequence(page).await? == previous_element
            {
                Some(TAB_SEQUENCE_WRAPPED.to_string())
            } else {
                Some(TAB_SEQUENCE_CLOSED_EARLY.to_string())
            }
        } else if current == last_focus_selector {
            // Focus did not move — likely trapped or no further focusables.
            Some(FOCUS_STUCK.to_string())
        } else if current.is_none() {
            Some("focus_lost".to_string())
        } else {
            None
        };

        let walk_ends = back_at_first || result.as_deref() == Some(FOCUS_STUCK);

        trace.steps.push(JourneyStep {
            action: "tab".to_string(),
            target: None,
            focus: current.clone(),
            result,
            snapshot_label: Some(format!("after_tab_{}", i + 1)),
        });
        snapshots.push(snap);

        if walk_ends {
            break;
        }
        if current.is_some() {
            if first_element.is_none() {
                first_element = current.clone();
            }
            previous_element = current.clone();
        }
        last_focus_selector = current;
    }

    Ok(TabWalkRecord {
        trace,
        snapshots,
        dom_order,
    })
}

/// The element Shift+Tab reaches from the focused one: from the first element
/// of the tab sequence that is the last one. Focus may pass through the
/// browser's own controls on the way (no element focused), so a second
/// Shift+Tab follows when the first leaves no element focused.
async fn previous_in_tab_sequence(page: &Page) -> Result<Option<String>> {
    for _ in 0..2 {
        keyboard::press_shift_tab(page).await?;
        stability::settle(page).await?;
        let selector = focus::capture_focus(page).await?.selector;
        if selector.is_some() {
            return Ok(selector);
        }
    }
    Ok(None)
}
