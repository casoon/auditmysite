//! `motion/reduced-motion-running` — endless animations that keep running
//! while `prefers-reduced-motion: reduce` is emulated.
//!
//! The stylesheet rule `motion/reduced-motion-ignored` (shared) reads the CSS
//! and cannot see animations a script creates after load or whose selector the
//! reduce block misses. This rule measures the running page instead: it
//! emulates the preference, lets the page react, and counts the endless
//! animations in `document.getAnimations()` that still run on a rendered
//! element. A visible pause/stop control on the page is taken as the
//! mechanism of WCAG 2.2.2 and silences the finding.
//!
//! Best practice, anchored to 2.2.2 (Pause, Stop, Hide): an endless animation
//! is moving content that lasts longer than five seconds, but whether it is
//! essential or merely decorative is a human decision, so the finding is a
//! review, not a violation. The emulation is switched on after load: a page
//! that reads the preference once at start-up and never listens for changes
//! is measured as it started, which the finding states.

use chromiumoxide::cdp::browser_protocol::emulation::{MediaFeature, SetEmulatedMediaParams};
use chromiumoxide::Page;
use tracing::warn;

use crate::wcag::types::{
    evaluate_or_fail, technical_rule_failure, RuleMetadata, Severity, Violation,
};
use crate::wcag::WcagLevel;

pub const REDUCED_MOTION_RUNNING_RULE: RuleMetadata = RuleMetadata {
    id: "2.2.2",
    name: "Endless animation ignores reduced motion",
    level: WcagLevel::A,
    severity: Severity::Low,
    description: "Endless animations must stop under prefers-reduced-motion: reduce or be pausable",
    help_url: "https://www.w3.org/WAI/WCAG22/Understanding/pause-stop-hide.html",
    axe_id: "motion/reduced-motion-running",
    tags: &["best-practice", "cat.motion"],
};

const SCRIPT: &str = include_str!("js/reduced_motion_running.js");
const MATCHES_REDUCE_JS: &str = "window.matchMedia('(prefers-reduced-motion: reduce)').matches";
/// Time for style recalculation and `change` listeners of the page to react.
const SETTLE_MS: u64 = 400;

async fn emulate(page: &Page, reduce: bool) -> Result<(), chromiumoxide::error::CdpError> {
    let features = if reduce {
        vec![MediaFeature {
            name: "prefers-reduced-motion".to_string(),
            value: "reduce".to_string(),
        }]
    } else {
        Vec::new()
    };
    page.execute(
        SetEmulatedMediaParams::builder()
            .media("")
            .features(features)
            .build(),
    )
    .await
    .map(|_| ())
}

pub async fn check_reduced_motion_running_with_page(page: &Page) -> Vec<Violation> {
    let rule = &REDUCED_MOTION_RUNNING_RULE;
    // `--display calm|text` already emulates reduce for the whole run: leave
    // it in place instead of replacing the feature list and dropping it.
    let already = match evaluate_or_fail(page, rule, MATCHES_REDUCE_JS).await {
        Ok(v) => v.as_bool().unwrap_or(false),
        Err(violations) => return violations,
    };
    if !already {
        if let Err(e) = emulate(page, true).await {
            warn!("Reduced-motion emulation failed: {e}");
            return vec![technical_rule_failure(rule, "emulation_failed")];
        }
        tokio::time::sleep(std::time::Duration::from_millis(SETTLE_MS)).await;
    }
    let js = [
        "(function() {",
        crate::accessibility::js_helpers::CSS_SELECTOR_JS,
        SCRIPT,
        "})()",
    ]
    .concat();
    let measured = evaluate_or_fail(page, rule, &js).await;
    if !already {
        if let Err(e) = emulate(page, false).await {
            warn!("Could not restore the media emulation: {e}");
        }
    }
    let value = match measured {
        Ok(v) => v,
        Err(violations) => return violations,
    };
    if value.get("control").and_then(|c| c.as_bool()) == Some(true) {
        return vec![];
    }
    value
        .get("running")
        .and_then(|r| r.as_array())
        .into_iter()
        .flatten()
        .filter_map(|g| {
            violation_for(
                g.get("name")?.as_str()?,
                g.get("selector")?.as_str()?,
                g.get("count")?.as_u64()?,
            )
        })
        .collect()
}

fn violation_for(name: &str, selector: &str, count: u64) -> Option<Violation> {
    let rule = &REDUCED_MOTION_RUNNING_RULE;
    let what = if name == "script" {
        "A script-driven animation".to_string()
    } else {
        format!("The CSS animation \"{name}\"")
    };
    let elements = if count == 1 {
        "1 element".to_string()
    } else {
        format!("{count} elements")
    };
    let message = format!(
        "{what} keeps running endlessly on {elements} with prefers-reduced-motion: reduce \
         emulated, and the page offers no visible pause or stop control. Users who asked \
         for less motion still get moving content that lasts longer than five seconds."
    );
    Some(
        Violation::new(
            rule.id,
            rule.name,
            rule.level,
            rule.severity,
            message,
            selector,
        )
        .with_selector(selector)
        .with_rule_id(rule.axe_id)
        .with_tags(rule.tags.iter().map(|s| s.to_string()).collect())
        .with_fix(
            "Stop or remove the animation inside @media (prefers-reduced-motion: reduce) for \
             every element that carries it (including elements created by script), or offer a \
             visible control that pauses it.",
        )
        .with_help_url(rule.help_url)
        .as_warning(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finding_is_a_low_review_with_the_rule_id() {
        let v = violation_for("dm-twinkle", "svg > circle", 50).unwrap();
        assert_eq!(v.rule_id.as_deref(), Some("motion/reduced-motion-running"));
        assert_eq!(v.kind, crate::wcag::types::Outcome::Review);
        assert_eq!(v.severity, Severity::Low);
        assert!(v.message.contains("50 elements"));
        assert!(v.tags.iter().any(|t| t == "best-practice"));
    }

    #[test]
    fn messages_are_canonical_english() {
        for name in ["dm-twinkle", "script"] {
            let v = violation_for(name, "div", 1).unwrap();
            let text = format!("{} {}", v.message, v.fix_suggestion.unwrap_or_default());
            assert!(!text.chars().any(|c| "äöüÄÖÜß".contains(c)), "{text}");
        }
    }

    #[test]
    fn script_embeds_the_pause_control_pattern() {
        assert!(SCRIPT.contains("getAnimations"));
        assert!(SCRIPT.contains("iterations !== Infinity"));
    }
}
