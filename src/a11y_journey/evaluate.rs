//! Turns recorded journey traces + focus snapshots into
//! `InteractiveFinding`s.
//!
//! Each evaluator function takes the *evidence* from a journey runner
//! and produces findings without itself touching the browser. That keeps
//! the runtime side effects (CDP, JS evaluate, …) and the evaluation
//! logic in separate, testable units.
//!
//! Currently covers:
//! - hidden focusables (aria-hidden, inert, hidden-by-style)
//! - missing focus indicator (no outline / box-shadow / border on :focus)
//! - tab order vs. DOM order (`tab_walk_order`, separate evaluator)

use crate::a11y_journey::finding::{
    InteractiveFinding, InteractiveFindingKind, InteractiveFindingValues, JourneyTrace,
};
use crate::a11y_journey::tab_walk::{FOCUS_STUCK, TAB_SEQUENCE_CLOSED_EARLY, TAB_SEQUENCE_WRAPPED};
use crate::accessibility::{FocusIndicatorStatus, FocusSnapshot};
use crate::taxonomy::Severity;

/// Evaluate a tab-walk trace and its per-step focus snapshots.
///
/// Each element is judged once, on the step that first reached it; the steps
/// that end the walk come back to one already judged (#1401).
///
/// Pure function: deterministic given the inputs. No browser calls.
pub fn tab_walk(trace: &JourneyTrace, snapshots: &[FocusSnapshot]) -> Vec<InteractiveFinding> {
    let mut findings = Vec::new();
    let mut judged: std::collections::HashSet<&str> = std::collections::HashSet::new();

    // Walk steps + snapshots in lockstep. `trace.steps[i]` corresponds to
    // `snapshots[i]` by construction in `tab_walk::record`.
    for (step, snap) in trace.steps.iter().zip(snapshots.iter()) {
        // Hidden focusables are only meaningful for tab-press steps. The
        // "start" step records the initial state and isn't an interaction.
        if step.action != "tab" {
            continue;
        }
        let Some(selector) = &step.focus else {
            continue;
        };
        if !judged.insert(selector) {
            continue;
        }

        if snap.aria_hidden_chain {
            findings.push(InteractiveFinding::new(
                "HiddenFocusable",
                InteractiveFindingKind::HiddenFocusableAriaHidden,
                Some("keyboard/hidden-focusable".to_string()),
                Severity::High,
                trace.journey.clone(),
                None,
                step.snapshot_label.clone(),
                InteractiveFindingValues {
                    selector: Some(selector.clone()),
                    ..Default::default()
                },
            ));
        } else if snap.inert_chain {
            findings.push(InteractiveFinding::new(
                "HiddenFocusable",
                InteractiveFindingKind::HiddenFocusableInert,
                Some("keyboard/hidden-focusable".to_string()),
                Severity::High,
                trace.journey.clone(),
                None,
                step.snapshot_label.clone(),
                InteractiveFindingValues {
                    selector: Some(selector.clone()),
                    ..Default::default()
                },
            ));
        } else if snap.hidden_by_style {
            findings.push(InteractiveFinding::new(
                "HiddenFocusable",
                InteractiveFindingKind::HiddenFocusableStyle,
                // CSS-hidden elements (display:none / visibility:hidden / opacity:0) are a
                // different failure type from aria-hidden-focus — no existing static rule covers
                // this exact case, so there is nothing to reference.
                None,
                Severity::Medium,
                trace.journey.clone(),
                None,
                step.snapshot_label.clone(),
                InteractiveFindingValues {
                    selector: Some(selector.clone()),
                    ..Default::default()
                },
            ));
        } else if matches!(
            snap.focus_indicator,
            Some(FocusIndicatorStatus::NotDetected)
        ) {
            findings.push(InteractiveFinding::new(
                "FocusIndicator",
                InteractiveFindingKind::FocusIndicatorNotDetected,
                None,
                Severity::Medium,
                trace.journey.clone(),
                None,
                step.snapshot_label.clone(),
                InteractiveFindingValues {
                    selector: Some(selector.clone()),
                    ..Default::default()
                },
            ));
        } else if snap.media_control_missing_name {
            findings.push(InteractiveFinding::new(
                "MediaControls",
                InteractiveFindingKind::MediaControlsMissingName,
                None,
                Severity::Medium,
                trace.journey.clone(),
                None,
                step.snapshot_label.clone(),
                InteractiveFindingValues {
                    selector: Some(selector.clone()),
                    ..Default::default()
                },
            ));
        }
    }

    findings
}

/// Returns `true` when a DOM-order selector string denotes a native
/// `<video>` element — matches `__amsCssSelector`'s tag-first segment format
/// (e.g. `"video#hero"` or `"main > video:nth-of-type(1)"`).
fn is_video_selector(selector: &str) -> bool {
    selector
        .rsplit(" > ")
        .next()
        .is_some_and(|seg| seg.starts_with("video"))
}

/// Evaluate whether every native `<video controls>` element found in the
/// pre-walk DOM order was actually reached by the tab walk.
///
/// Only trusted when the walk stopped on its own — focus came back to the
/// first element after a full pass (`tab_sequence_wrapped`) or stopped moving
/// (`focus_stuck`), see `tab_walk::record` — rather than simply running out of
/// its step budget — otherwise a video positioned late in a long page could
/// be falsely flagged as unreachable merely because the walk never got that
/// far. Pure function — takes the evidence from the tab-walk runner.
pub fn video_controls_reachability(
    trace: &JourneyTrace,
    dom_order: &[String],
) -> Vec<InteractiveFinding> {
    let stopped_naturally = matches!(
        trace.steps.last().and_then(|s| s.result.as_deref()),
        Some(FOCUS_STUCK | TAB_SEQUENCE_WRAPPED | TAB_SEQUENCE_CLOSED_EARLY)
    );
    if !stopped_naturally {
        return Vec::new();
    }

    let focused: std::collections::HashSet<&str> = trace
        .steps
        .iter()
        .filter_map(|s| s.focus.as_deref())
        .collect();

    let unreachable: Vec<String> = dom_order
        .iter()
        .filter(|sel| is_video_selector(sel) && !focused.contains(sel.as_str()))
        .cloned()
        .collect();

    if unreachable.is_empty() {
        return Vec::new();
    }

    let count = unreachable.len();
    let examples = unreachable
        .iter()
        .take(3)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");

    vec![InteractiveFinding::new(
        "MediaControls",
        InteractiveFindingKind::MediaControlsNotReachable,
        None,
        Severity::High,
        trace.journey.clone(),
        None,
        None,
        InteractiveFindingValues {
            count: Some(count as u32),
            examples: Some(examples),
            truncated: Some(count > 3),
            ..Default::default()
        },
    )]
}

/// Evaluate tab order against the DOM order of focusable elements.
///
/// Emits a single Warning-severity finding when the tab sequence jumps
/// **backwards** relative to the DOM — that is, the focus moves to an
/// element that comes earlier in the DOM than the previously focused one.
/// Forward gaps (skipping elements) are ignored: Grid/Flex/Sticky layouts
/// make them too ambiguous to call. The browser's wrap-around from the last
/// element of the tab sequence to the first (`tab_sequence_wrapped`) is no
/// jump of the page's tab order (#1316), and neither is a step after focus
/// was lost. Each example names the element before the jump and the one it
/// jumped to.
///
/// Pure function — takes the evidence from the tab-walk runner.
pub fn tab_walk_order(trace: &JourneyTrace, dom_order: &[String]) -> Vec<InteractiveFinding> {
    if dom_order.is_empty() {
        return Vec::new();
    }

    // Build selector → DOM index lookup.
    let dom_index =
        |selector: &str| -> Option<usize> { dom_order.iter().position(|s| s == selector) };

    let mut last_dom_index: Option<usize> = None;
    let mut reverse_jumps: Vec<String> = Vec::new();

    for step in &trace.steps {
        if step.action != "tab" {
            continue;
        }
        if step.result.as_deref() == Some(TAB_SEQUENCE_WRAPPED) {
            continue;
        }
        let Some(selector) = &step.focus else {
            // Focus was lost: whatever Tab reaches next does not follow from
            // the previous element.
            last_dom_index = None;
            continue;
        };
        let Some(idx) = dom_index(selector) else {
            // Element not in our pre-walk focusable list — could be a
            // dynamically inserted control. Skip rather than flag.
            continue;
        };
        if let Some(prev) = last_dom_index {
            if idx < prev {
                reverse_jumps.push(format!("{} \u{2192} {}", dom_order[prev], selector));
            }
        }
        last_dom_index = Some(idx);
    }

    if reverse_jumps.is_empty() {
        return Vec::new();
    }

    // Aggregate one finding per page, not per jump — avoids spam on pages
    // with several legitimate-but-noisy layouts.
    let preview = reverse_jumps
        .iter()
        .take(3)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let count = reverse_jumps.len();

    vec![InteractiveFinding::new(
        "TabOrder",
        InteractiveFindingKind::TabOrderBackwardJumps,
        None,
        Severity::Medium,
        trace.journey.clone(),
        None,
        None,
        InteractiveFindingValues {
            count: Some(count as u32),
            examples: Some(preview),
            truncated: Some(count > 3),
            ..Default::default()
        },
    )]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y_journey::finding::JourneyStep;

    fn step_tab(selector: &str, label: &str) -> JourneyStep {
        JourneyStep {
            action: "tab".to_string(),
            target: None,
            focus: Some(selector.to_string()),
            result: None,
            snapshot_label: Some(label.to_string()),
        }
    }

    fn snap_with(aria: bool, inert: bool, hidden: bool) -> FocusSnapshot {
        snap_full(aria, inert, hidden, None)
    }

    fn snap_full(
        aria: bool,
        inert: bool,
        hidden: bool,
        indicator: Option<FocusIndicatorStatus>,
    ) -> FocusSnapshot {
        FocusSnapshot {
            selector: Some("a".to_string()),
            aria_hidden_chain: aria,
            inert_chain: inert,
            hidden_by_style: hidden,
            focus_indicator: indicator,
            ..Default::default()
        }
    }

    fn trace_with(steps: Vec<JourneyStep>) -> JourneyTrace {
        JourneyTrace {
            journey: "tab_walk".to_string(),
            steps,
        }
    }

    #[test]
    fn clean_walk_produces_no_findings() {
        let trace = trace_with(vec![step_tab("a#one", "after_tab_1")]);
        let snaps = vec![snap_with(false, false, false)];
        assert!(tab_walk(&trace, &snaps).is_empty());
    }

    #[test]
    fn aria_hidden_chain_emits_high_finding() {
        let trace = trace_with(vec![step_tab("a#one", "after_tab_1")]);
        let snaps = vec![snap_with(true, false, false)];
        let findings = tab_walk(&trace, &snaps);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].category, "HiddenFocusable");
        assert_eq!(findings[0].severity, Severity::High);
        assert!(findings[0].message.contains("aria-hidden"));
    }

    #[test]
    fn inert_chain_emits_high_finding() {
        let trace = trace_with(vec![step_tab("a#one", "after_tab_1")]);
        let snaps = vec![snap_with(false, true, false)];
        let findings = tab_walk(&trace, &snaps);
        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.contains("inert"));
    }

    #[test]
    fn hidden_by_style_emits_medium_finding() {
        let trace = trace_with(vec![step_tab("a#one", "after_tab_1")]);
        let snaps = vec![snap_with(false, false, true)];
        let findings = tab_walk(&trace, &snaps);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].severity, Severity::Medium);
    }

    #[test]
    fn aria_hidden_takes_precedence_over_inert() {
        // Both flags set — only the highest-priority finding is emitted.
        let trace = trace_with(vec![step_tab("a#one", "after_tab_1")]);
        let snaps = vec![snap_with(true, true, true)];
        let findings = tab_walk(&trace, &snaps);
        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.contains("aria-hidden"));
    }

    #[test]
    fn start_step_is_ignored() {
        let mut trace = trace_with(vec![]);
        trace.steps.push(JourneyStep {
            action: "start".to_string(),
            target: None,
            focus: Some("body".to_string()),
            result: None,
            snapshot_label: Some("initial".to_string()),
        });
        let snaps = vec![snap_with(true, false, false)];
        assert!(tab_walk(&trace, &snaps).is_empty());
    }

    #[test]
    fn focus_indicator_not_detected_emits_finding() {
        let trace = trace_with(vec![step_tab("a#one", "after_tab_1")]);
        let snaps = vec![snap_full(
            false,
            false,
            false,
            Some(FocusIndicatorStatus::NotDetected),
        )];
        let findings = tab_walk(&trace, &snaps);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].category, "FocusIndicator");
        assert_eq!(findings[0].severity, Severity::Medium);
        assert!(findings[0].message.contains("focus indicator"));
    }

    #[test]
    fn focus_indicator_detected_emits_no_finding() {
        let trace = trace_with(vec![step_tab("a#one", "after_tab_1")]);
        let snaps = vec![snap_full(
            false,
            false,
            false,
            Some(FocusIndicatorStatus::Detected),
        )];
        assert!(tab_walk(&trace, &snaps).is_empty());
    }

    #[test]
    fn focus_indicator_ambiguous_emits_no_finding() {
        // Ambiguous is suppressed in evaluation — too noisy to surface as a
        // finding. Phase 3 may aggregate it.
        let trace = trace_with(vec![step_tab("a#one", "after_tab_1")]);
        let snaps = vec![snap_full(
            false,
            false,
            false,
            Some(FocusIndicatorStatus::Ambiguous),
        )];
        assert!(tab_walk(&trace, &snaps).is_empty());
    }

    #[test]
    fn hidden_focusable_takes_precedence_over_indicator() {
        // If aria-hidden / inert / hidden-by-style fires, we don't also flag
        // missing indicator on the same element.
        let trace = trace_with(vec![step_tab("a#one", "after_tab_1")]);
        let snaps = vec![snap_full(
            true,
            false,
            false,
            Some(FocusIndicatorStatus::NotDetected),
        )];
        let findings = tab_walk(&trace, &snaps);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].category, "HiddenFocusable");
        assert_eq!(
            findings[0].maps_to_finding.as_deref(),
            Some("keyboard/hidden-focusable")
        );
    }

    // ── tab_walk_order tests ─────────────────────────────────────────────

    #[test]
    fn forward_walk_produces_no_order_finding() {
        let trace = trace_with(vec![
            step_tab("a", "after_tab_1"),
            step_tab("b", "after_tab_2"),
            step_tab("c", "after_tab_3"),
        ]);
        let dom = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert!(tab_walk_order(&trace, &dom).is_empty());
    }

    #[test]
    fn reverse_jump_emits_warning() {
        // Tab goes a → c → b (b is before c in DOM) → reverse jump on step 3.
        let trace = trace_with(vec![
            step_tab("a", "after_tab_1"),
            step_tab("c", "after_tab_2"),
            step_tab("b", "after_tab_3"),
        ]);
        let dom = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let findings = tab_walk_order(&trace, &dom);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].category, "TabOrder");
        assert_eq!(findings[0].severity, Severity::Medium);
        assert!(
            findings[0].message.contains("c \u{2192} b"),
            "the example names the element before the jump: {}",
            findings[0].message
        );
    }

    fn step_with_result(selector: &str, result: &str, label: &str) -> JourneyStep {
        JourneyStep {
            result: Some(result.to_string()),
            ..step_tab(selector, label)
        }
    }

    #[test]
    fn wrap_around_from_the_last_element_is_no_jump() {
        // #1316: last element → first element (skip link) is the browser's
        // tab cycle, not a backward jump of the page.
        let trace = trace_with(vec![
            step_tab("skip", "after_tab_1"),
            step_tab("b", "after_tab_2"),
            step_tab("c", "after_tab_3"),
            step_with_result("skip", TAB_SEQUENCE_WRAPPED, "after_tab_4"),
        ]);
        let dom = vec!["skip".to_string(), "b".to_string(), "c".to_string()];
        assert!(tab_walk_order(&trace, &dom).is_empty());
    }

    #[test]
    fn step_after_focus_was_lost_is_no_jump() {
        let trace = trace_with(vec![
            step_tab("b", "after_tab_1"),
            step_tab("c", "after_tab_2"),
            JourneyStep {
                focus: None,
                ..step_with_result("c", "focus_lost", "after_tab_3")
            },
            step_tab("skip", "after_tab_4"),
        ]);
        let dom = vec!["skip".to_string(), "b".to_string(), "c".to_string()];
        assert!(tab_walk_order(&trace, &dom).is_empty());
    }

    #[test]
    fn backward_jump_to_the_first_element_inside_the_page_is_flagged() {
        // A script moves focus from "b" back to the skip link before the
        // tab sequence reached "c": that is a backward jump.
        let trace = trace_with(vec![
            step_tab("skip", "after_tab_1"),
            step_tab("b", "after_tab_2"),
            step_with_result("skip", TAB_SEQUENCE_CLOSED_EARLY, "after_tab_3"),
        ]);
        let dom = vec!["skip".to_string(), "b".to_string(), "c".to_string()];
        let findings = tab_walk_order(&trace, &dom);
        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.contains("b \u{2192} skip"));
    }

    #[test]
    fn video_reachability_trusts_a_walk_that_wrapped() {
        let trace = trace_with(vec![
            step_tab("a", "after_tab_1"),
            step_with_result("a", TAB_SEQUENCE_WRAPPED, "after_tab_2"),
        ]);
        let dom = vec!["a".to_string(), "video#clip".to_string()];
        let findings = video_controls_reachability(&trace, &dom);
        assert_eq!(findings.len(), 1);
        assert_eq!(
            findings[0].kind,
            InteractiveFindingKind::MediaControlsNotReachable
        );
    }

    #[test]
    fn forward_gap_is_not_a_finding() {
        // Skipping "b" forward is allowed — Grid/Flex layouts.
        let trace = trace_with(vec![
            step_tab("a", "after_tab_1"),
            step_tab("c", "after_tab_2"),
        ]);
        let dom = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert!(tab_walk_order(&trace, &dom).is_empty());
    }

    #[test]
    fn empty_dom_order_produces_no_finding() {
        let trace = trace_with(vec![step_tab("a", "after_tab_1")]);
        assert!(tab_walk_order(&trace, &[]).is_empty());
    }

    #[test]
    fn unknown_selector_does_not_panic() {
        // Selector that's not in the DOM list — dynamic content. Skip rather
        // than flag.
        let trace = trace_with(vec![
            step_tab("a", "after_tab_1"),
            step_tab("z", "after_tab_2"),
        ]);
        let dom = vec!["a".to_string(), "b".to_string()];
        assert!(tab_walk_order(&trace, &dom).is_empty());
    }
}
