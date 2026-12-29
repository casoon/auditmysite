//! Accessibility-Journey-Layer — runs interactive journeys against a page
//! after the static AXTree-based audit has finished.
//!
//! `run()` is the **single** pipeline hook; phases 2–5 extend its body
//! without changing the signature.
//!
//! # Boundary: detect, exercise, primitives (#938)
//!
//! This module is the **exercise** phase: it takes the `JourneyCandidate`s
//! that [`crate::patterns`] detected in the AXTree, drives each one in the
//! browser (one file per UI concept) and judges the state change. It does not
//! detect patterns itself and does not talk to CDP input directly: clicks,
//! keys, focus reads and settling come from [`crate::interaction`]. It imports
//! both; neither imports it (`tests/architecture_test.rs`).
//!
//! Not to be confused with [`crate::page_flow`], the static AXTree heuristic
//! behind the `journey` indicator (named `journey` until #938).
//!
//! Phase 2: tab-walk evaluation, skip-link, disclosure, modal, tabs, menu journeys.
//! Phase 3: form-error announcement, SPA-navigation detection, link/heading/landmark inventory.

#[cfg(feature = "experimental")]
pub mod add_to_cart;
pub mod disclosure_journey;
pub mod evaluate;
pub(crate) mod finding;
pub mod form_error;
pub mod link_inventory;
pub mod menu_journey;
pub mod modal_journey;
#[cfg(feature = "experimental")]
pub mod quantity_stepper;
pub mod skip_link;
pub mod spa_navigation;
pub mod tab_walk;
pub mod tabs_journey;

use std::time::Instant;

use chromiumoxide::cdp::js_protocol::runtime::EvaluateParams;
use chromiumoxide::Page;

use crate::a11y_journey::finding::{AccessibilityJourney, InteractiveFinding};
use crate::accessibility::AXTree;
#[cfg(feature = "experimental")]
use crate::commerce::{CommerceAnalysis, CommercePageKind};
use crate::error::Result;
use crate::model::InteractiveMode;
use crate::patterns::{JourneyCandidate, JourneyKind, PatternAnalysis};

/// Inputs the journey orchestrator needs. Kept narrow on purpose so the
/// pipeline only has to pass what is actually used.
pub struct RunContext<'a> {
    pub page: &'a Page,
    pub mode: InteractiveMode,
    /// Whether journeys that can submit a form or change a cart may run
    /// (`--allow-state-changes`).
    pub allow_state_changes: bool,
    /// Pattern analysis from the static phase — provides journey candidates.
    pub patterns: Option<&'a PatternAnalysis>,
    /// Initial AXTree snapshot — used by pure-analysis passes (link inventory,
    /// heading outline, landmark inventory) that don't need browser interaction.
    pub ax_tree: &'a AXTree,
    /// URL at audit start (used for SPA-navigation detection).
    pub initial_url: &'a str,
    /// Report locale (e.g. "de", "en") — drives which FTL stopword lists are
    /// loaded for link-text detection in addition to the always-merged defaults.
    pub locale: &'a str,
    /// Maximum wall-clock time the journey phase is allowed to consume.
    pub budget_ms: u64,
    /// Commerce analysis for this page, when derived (shop context detected).
    /// Used only to gate commerce-specific journeys (e.g. `AddToCart` to
    /// `CommercePageKind::ProductDetail`) — `patterns::analyze()` itself has
    /// no commerce context (it runs before the commerce module derives this).
    #[cfg(feature = "experimental")]
    pub commerce: Option<&'a CommerceAnalysis>,
}

/// Output of one journey run. The trace bundle and findings are kept
/// separate so the caller can route them to the right slots on
/// `AuditReport` / `NormalizedReport` (`accessibility_journey` vs.
/// `interactive_findings`).
#[derive(Default)]
pub struct RunOutput {
    pub journey: AccessibilityJourney,
    pub findings: Vec<InteractiveFinding>,
}

/// Default journey budget per URL (ms).
///
/// Gemessen an 48 Seiten ohne Grenze: mit 5 s liefen 22 % der Seiten
/// ins Limit und nur 55 % der Befunde wurden erfasst, weil allein der Tab-Walk
/// rund 2 s braucht. 15 s erfassen 92 % bei im Mittel +1 s je Seite — das
/// Budget greift nur auf schweren Seiten, der Median der Phase liegt bei 2,8 s.
pub const DEFAULT_BUDGET_MS: u64 = 15_000;

/// Harte Obergrenze je Journey (ms).
///
/// Die Deadline wird nur vor dem Start einer Journey geprüft. Hängt die Seite,
/// läuft jeder CDP-Aufruf in seinen eigenen 30-s-Timeout — auf www.dm.de
/// brauchte so eine einzelne Accordion-Journey 180 s. Die langsamste Journey
/// ohne Hänger lag bei 5,6 s (Modal).
const JOURNEY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Journeys that click controls able to change page or account state: a
/// submit button, an add-to-cart trigger, a quantity stepper (#787). They run
/// only with `--interactive full` *and* `--allow-state-changes`; every other
/// run is read-only. The measurement profile lists the permitted ones, with
/// the ids the JSON uses.
const STATE_CHANGING: [(JourneyKind, &str); 3] = [
    (JourneyKind::FormErrorSubmit, "form_error_submit"),
    (JourneyKind::AddToCart, "add_to_cart"),
    (JourneyKind::QuantityStepper, "quantity_stepper"),
];

/// Ids of the state-changing journeys a run permits; empty for a read-only
/// run.
pub fn state_changing_journeys(
    mode: InteractiveMode,
    allow_state_changes: bool,
) -> Vec<&'static str> {
    STATE_CHANGING
        .iter()
        .filter(|(kind, _)| journey_allowed(mode, *kind, allow_state_changes))
        .map(|(_, id)| *id)
        .collect()
}

fn is_state_changing(journey: JourneyKind) -> bool {
    STATE_CHANGING.iter().any(|(kind, _)| *kind == journey)
}

fn journey_allowed(mode: InteractiveMode, journey: JourneyKind, allow_state_changes: bool) -> bool {
    match mode {
        InteractiveMode::Off => false,
        InteractiveMode::Basic => !is_state_changing(journey),
        InteractiveMode::Full => allow_state_changes || !is_state_changing(journey),
    }
}

/// Commerce-specific gate for journeys that must never run outside their
/// intended shop context, on top of `journey_allowed`'s mode check — e.g.
/// `AddToCart`/`QuantityStepper` only make sense (and are only safe to
/// interpret) on a detected shop's product-detail page. Both are restricted
/// to `ProductDetail` only — `CommercePageKind::Cart` was removed (see its
/// doc comment): this tool has no cross-page cart/session state, so a cart
/// page reached cold is (almost) always empty, meaning a Cart-gated
/// `QuantityStepper` run would essentially never find a real line item to
/// test in practice.
#[cfg(feature = "experimental")]
fn commerce_gate_allows(journey: JourneyKind, commerce: Option<&CommerceAnalysis>) -> bool {
    match journey {
        JourneyKind::AddToCart | JourneyKind::QuantityStepper => commerce
            .map(|c| c.page_kind == CommercePageKind::ProductDetail)
            .unwrap_or(false),
        _ => true,
    }
}

/// Without the `experimental` feature there is no commerce analysis and no
/// add-to-cart or quantity-stepper journey (#1117): both stay skipped.
#[cfg(not(feature = "experimental"))]
fn commerce_gate_allows(journey: JourneyKind, _commerce: Option<&()>) -> bool {
    !matches!(
        journey,
        JourneyKind::AddToCart | JourneyKind::QuantityStepper
    )
}

/// Die Reihenfolge, in der Kandidaten abgearbeitet werden: absteigend nach
/// Konfidenz.
///
/// Das Zeitbudget schneidet die Liste hinten ab — gemessen an 160 Seiten
/// fielen so 122 von 1384 Kandidaten weg, 9 % der Seiten liefen ins Limit.
/// Wen es trifft, war bis dahin eine Frage der Erkennungsreihenfolge: die
/// nativen `<details>` etwa standen hinter allen ARIA-Auslösern und fielen
/// damit zuerst heraus. Muss geschnitten werden, sollen die unsichersten
/// Kandidaten fallen, nicht die zuletzt erkannten.
///
/// Stabil sortiert: innerhalb einer Konfidenzstufe bleibt die Reihenfolge der
/// Erkennung erhalten.
fn by_descending_confidence(candidates: &[JourneyCandidate]) -> Vec<&JourneyCandidate> {
    let mut ordered: Vec<&JourneyCandidate> = candidates.iter().collect();
    ordered.sort_by(|a, b| {
        b.confidence
            .partial_cmp(&a.confidence)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    ordered
}

/// Single entry point invoked from `audit/pipeline.rs::audit_page`.
///
/// Returns `None` for `--interactive=off` so the rest of the pipeline
/// pays zero cost. Otherwise records journeys, evaluates them, and
/// returns both pieces.
/// Selector and accessible name of the element a pattern journey operates.
async fn trigger_element(
    ctx: &RunContext<'_>,
    candidate: &JourneyCandidate,
) -> (Option<String>, Option<String>) {
    let Some(id) = candidate.trigger_backend_id else {
        return (None, None);
    };
    let name = ctx
        .ax_tree
        .node_by_backend_id(id)
        .and_then(|node| node.name.clone())
        .filter(|name| !name.trim().is_empty());
    (crate::accessibility::element_path(ctx.page, id).await, name)
}

pub async fn run(ctx: RunContext<'_>) -> Result<Option<RunOutput>> {
    if !ctx.mode.is_enabled() {
        return Ok(None);
    }

    let deadline = Instant::now() + std::time::Duration::from_millis(ctx.budget_ms);
    let mut out = RunOutput::default();
    out.journey.execution.mode = format!("{:?}", ctx.mode).to_lowercase();
    out.journey.execution.budget_ms = ctx.budget_ms;

    let max_steps = match ctx.mode {
        InteractiveMode::Off => 0,
        InteractiveMode::Basic => 25,
        InteractiveMode::Full => 60,
    };

    // ── Tab walk + evaluation ────────────────────────────────────────────────
    out.journey.execution.candidates_detected += 1;
    out.journey.execution.attempted += 1;
    match tokio::time::timeout(JOURNEY_TIMEOUT, tab_walk::record(ctx.page, max_steps)).await {
        Ok(Ok(record)) => {
            out.findings
                .extend(evaluate::tab_walk(&record.trace, &record.snapshots));
            out.findings
                .extend(evaluate::tab_walk_order(&record.trace, &record.dom_order));
            out.findings.extend(evaluate::video_controls_reachability(
                &record.trace,
                &record.dom_order,
            ));
            out.journey.focus_evidence = record.snapshots;
            out.journey.traces.push(record.trace);
            out.journey.execution.completed += 1;
            out.journey
                .execution
                .runs
                .push(crate::a11y_journey::finding::JourneyRun {
                    journey: "tab_walk".to_string(),
                    status: crate::model::ExecutionStatus::Completed,
                    reason_code: None,
                });
        }
        Ok(Err(e)) => {
            tracing::warn!("Tab-walk journey failed: {}", e);
            out.journey.execution.failed += 1;
            out.journey
                .execution
                .runs
                .push(crate::a11y_journey::finding::JourneyRun {
                    journey: "tab_walk".to_string(),
                    status: crate::model::ExecutionStatus::Failed,
                    reason_code: Some("tab_walk_failed".to_string()),
                });
        }
        Err(_) => {
            tracing::warn!("Tab-walk journey timed out after {:?}", JOURNEY_TIMEOUT);
            out.journey.execution.failed += 1;
            out.journey
                .execution
                .runs
                .push(crate::a11y_journey::finding::JourneyRun {
                    journey: "tab_walk".to_string(),
                    status: crate::model::ExecutionStatus::Failed,
                    reason_code: Some("journey_timeout".to_string()),
                });
        }
    }

    // ── Pattern-based journeys ───────────────────────────────────────────────
    if let Some(patterns) = ctx.patterns {
        #[cfg(feature = "experimental")]
        let commerce = ctx.commerce;
        #[cfg(not(feature = "experimental"))]
        let commerce: Option<&()> = None;
        let mut skip_link_idx = 0usize;
        let mut disclosure_idx = 0usize;
        let mut modal_idx = 0usize;
        let mut tabs_idx = 0usize;
        let mut menu_idx = 0usize;
        let mut form_idx = 0usize;
        #[cfg(feature = "experimental")]
        let mut add_to_cart_idx = 0usize;
        #[cfg(feature = "experimental")]
        let mut quantity_stepper_idx = 0usize;

        out.journey.execution.candidates_detected += patterns.journey_candidates.len();

        let ordered = by_descending_confidence(&patterns.journey_candidates);

        for (candidate_index, candidate) in ordered.iter().enumerate() {
            if Instant::now() >= deadline {
                tracing::info!("Journey budget exhausted, stopping pattern journeys early.");
                out.journey.execution.budget_exhausted = true;
                for remaining in &ordered[candidate_index..] {
                    out.journey.execution.skipped += 1;
                    out.journey
                        .execution
                        .runs
                        .push(crate::a11y_journey::finding::JourneyRun {
                            journey: format!("{:?}", remaining.required_journey).to_lowercase(),
                            status: crate::model::ExecutionStatus::Skipped,
                            reason_code: Some("budget_exhausted".to_string()),
                        });
                }
                break;
            }
            let skip_reason = if candidate.confidence < 0.7 {
                Some("low_confidence")
            } else if is_state_changing(candidate.required_journey)
                && ctx.mode == InteractiveMode::Full
                && !ctx.allow_state_changes
            {
                Some("state_change_not_allowed")
            } else if !journey_allowed(
                ctx.mode,
                candidate.required_journey,
                ctx.allow_state_changes,
            ) {
                Some("mode_excluded")
            } else if !commerce_gate_allows(candidate.required_journey, commerce) {
                Some("commerce_gate")
            } else {
                None
            };
            if let Some(reason) = skip_reason {
                out.journey.execution.skipped += 1;
                out.journey
                    .execution
                    .runs
                    .push(crate::a11y_journey::finding::JourneyRun {
                        journey: format!("{:?}", candidate.required_journey).to_lowercase(),
                        status: crate::model::ExecutionStatus::Skipped,
                        reason_code: Some(reason.to_string()),
                    });
                continue;
            }

            out.journey.execution.attempted += 1;

            let journey = async {
                // Read before the interaction: it may remove the trigger.
                let (selector, name) = trigger_element(&ctx, candidate).await;
                let (trace, mut findings) = match candidate.required_journey {
                    JourneyKind::SkipLinkActivate => {
                        let idx = skip_link_idx;
                        skip_link_idx += 1;
                        skip_link::test(ctx.page, candidate, idx).await
                    }
                    JourneyKind::DisclosureToggle | JourneyKind::AccordionToggle => {
                        let idx = disclosure_idx;
                        disclosure_idx += 1;
                        disclosure_journey::test(ctx.page, candidate, idx).await
                    }
                    JourneyKind::ModalOpen => {
                        let idx = modal_idx;
                        modal_idx += 1;
                        modal_journey::test(ctx.page, candidate, idx).await
                    }
                    JourneyKind::TabsNavigate => {
                        let idx = tabs_idx;
                        tabs_idx += 1;
                        tabs_journey::test(ctx.page, candidate, idx).await
                    }
                    JourneyKind::MenuOpen => {
                        let idx = menu_idx;
                        menu_idx += 1;
                        menu_journey::test(ctx.page, candidate, idx).await
                    }
                    JourneyKind::FormErrorSubmit => {
                        let idx = form_idx;
                        form_idx += 1;
                        form_error::test(ctx.page, candidate, idx).await
                    }
                    #[cfg(feature = "experimental")]
                    JourneyKind::AddToCart => {
                        let idx = add_to_cart_idx;
                        add_to_cart_idx += 1;
                        add_to_cart::test(ctx.page, candidate, idx).await
                    }
                    #[cfg(feature = "experimental")]
                    JourneyKind::QuantityStepper => {
                        let idx = quantity_stepper_idx;
                        quantity_stepper_idx += 1;
                        quantity_stepper::test(ctx.page, candidate, idx).await
                    }
                    // `commerce_gate_allows` skips both before this point.
                    #[cfg(not(feature = "experimental"))]
                    JourneyKind::AddToCart | JourneyKind::QuantityStepper => {
                        unreachable!(
                            "commerce journeys are skipped without the experimental feature"
                        )
                    }
                }?;
                for finding in &mut findings {
                    if finding.values.selector.is_none() {
                        finding.values.selector = selector.clone();
                        finding.values.element_name = name.clone();
                    }
                }
                Ok::<_, crate::error::AuditError>((trace, findings))
            };

            match tokio::time::timeout(JOURNEY_TIMEOUT, journey).await {
                Ok(Ok((trace, findings))) => {
                    out.journey.execution.completed += 1;
                    out.journey
                        .execution
                        .runs
                        .push(crate::a11y_journey::finding::JourneyRun {
                            journey: trace.journey.clone(),
                            status: crate::model::ExecutionStatus::Completed,
                            reason_code: None,
                        });
                    out.journey.traces.push(trace);
                    out.findings.extend(findings);
                }
                Ok(Err(e)) => {
                    tracing::warn!("Journey {:?} failed: {}", candidate.required_journey, e);
                    out.journey.execution.failed += 1;
                    out.journey
                        .execution
                        .runs
                        .push(crate::a11y_journey::finding::JourneyRun {
                            journey: format!("{:?}", candidate.required_journey).to_lowercase(),
                            status: crate::model::ExecutionStatus::Failed,
                            reason_code: Some("journey_execution_failed".to_string()),
                        });
                }
                Err(_) => {
                    tracing::warn!(
                        "Journey {:?} timed out after {:?}",
                        candidate.required_journey,
                        JOURNEY_TIMEOUT
                    );
                    out.journey.execution.failed += 1;
                    out.journey
                        .execution
                        .runs
                        .push(crate::a11y_journey::finding::JourneyRun {
                            journey: format!("{:?}", candidate.required_journey).to_lowercase(),
                            status: crate::model::ExecutionStatus::Failed,
                            reason_code: Some("journey_timeout".to_string()),
                        });
                }
            }
        }
    }

    // ── SPA-Navigation detection (Phase 3) ───────────────────────────────────
    // Full mode only: emits findings when actual SPA navigation is observed.
    if matches!(ctx.mode, InteractiveMode::Full) && Instant::now() < deadline {
        out.journey.execution.candidates_detected += 1;
        out.journey.execution.attempted += 1;
        match tokio::time::timeout(
            JOURNEY_TIMEOUT,
            spa_navigation::run(ctx.page, ctx.initial_url),
        )
        .await
        {
            Ok(Ok(Some((trace, findings)))) => {
                out.journey.execution.completed += 1;
                out.journey
                    .execution
                    .runs
                    .push(crate::a11y_journey::finding::JourneyRun {
                        journey: trace.journey.clone(),
                        status: crate::model::ExecutionStatus::Completed,
                        reason_code: None,
                    });
                out.journey.traces.push(trace);
                out.findings.extend(findings);
            }
            Ok(Ok(None)) => {
                out.journey.execution.skipped += 1;
                out.journey
                    .execution
                    .runs
                    .push(crate::a11y_journey::finding::JourneyRun {
                        journey: "spa_navigation".to_string(),
                        status: crate::model::ExecutionStatus::NotApplicable,
                        reason_code: Some("no_spa_candidate".to_string()),
                    });
            }
            Ok(Err(e)) => {
                tracing::warn!("SPA-navigation journey failed: {}", e);
                out.journey.execution.failed += 1;
                out.journey
                    .execution
                    .runs
                    .push(crate::a11y_journey::finding::JourneyRun {
                        journey: "spa_navigation".to_string(),
                        status: crate::model::ExecutionStatus::Failed,
                        reason_code: Some("spa_navigation_failed".to_string()),
                    });
            }
            Err(_) => {
                tracing::warn!(
                    "SPA-navigation journey timed out after {:?}",
                    JOURNEY_TIMEOUT
                );
                out.journey.execution.failed += 1;
                out.journey
                    .execution
                    .runs
                    .push(crate::a11y_journey::finding::JourneyRun {
                        journey: "spa_navigation".to_string(),
                        status: crate::model::ExecutionStatus::Failed,
                        reason_code: Some("journey_timeout".to_string()),
                    });
            }
        }
    } else if matches!(ctx.mode, InteractiveMode::Full) {
        out.journey.execution.budget_exhausted = true;
        out.journey.execution.candidates_detected += 1;
        out.journey.execution.skipped += 1;
        out.journey
            .execution
            .runs
            .push(crate::a11y_journey::finding::JourneyRun {
                journey: "spa_navigation".to_string(),
                status: crate::model::ExecutionStatus::Skipped,
                reason_code: Some("budget_exhausted".to_string()),
            });
    }

    // ── Link/Heading/Landmark inventory (Phase 3, Stufe B — pure AXTree) ────
    // Full mode only. No browser interaction, so it can run even if budget is exhausted.
    if matches!(ctx.mode, InteractiveMode::Full) {
        // Generic-link-text detection follows the *page's* language, not the
        // report language (#406) — a German page keeps being scanned with
        // German stopwords even when the report is rendered in English.
        let page_locale = eval_string(
            ctx.page,
            "document.documentElement.getAttribute('lang') || \
             document.documentElement.getAttribute('xml:lang') || ''",
        )
        .await
        .unwrap_or_default();
        out.findings.extend(link_inventory::analyse(
            ctx.ax_tree,
            &page_locale,
            ctx.locale,
        ));
    }

    Ok(Some(out))
}

/// Evaluate `js` and read back a `bool` result. Shared by the journey
/// submodules that each need a tiny amount of page-state probing.
pub(super) async fn eval_bool(page: &Page, js: &str) -> Option<bool> {
    let params = EvaluateParams::builder()
        .expression(js.to_string())
        .return_by_value(true)
        .build()
        .ok()?;
    let result = page.execute(params).await.ok()?;
    result.result.result.value?.as_bool()
}

/// Evaluate `js` and read back a `String` result (`None` for `null`/absent).
pub(super) async fn eval_string(page: &Page, js: &str) -> Option<String> {
    let params = EvaluateParams::builder()
        .expression(js.to_string())
        .return_by_value(true)
        .build()
        .ok()?;
    let result = page.execute(params).await.ok()?;
    result.result.result.value?.as_str().map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn state_changing_journeys_need_full_and_an_explicit_opt_in() {
        for allow in [false, true] {
            assert!(state_changing_journeys(InteractiveMode::Off, allow).is_empty());
            assert!(state_changing_journeys(InteractiveMode::Basic, allow).is_empty());
        }
        // `full` alone is read-only: the clicks are an opt-in.
        assert!(state_changing_journeys(InteractiveMode::Full, false).is_empty());
        assert_eq!(
            state_changing_journeys(InteractiveMode::Full, true),
            ["form_error_submit", "add_to_cart", "quantity_stepper"]
        );
        // The profile list and the gate are one fact.
        for (kind, id) in STATE_CHANGING {
            assert!(!journey_allowed(InteractiveMode::Basic, kind, true), "{id}");
            assert!(!journey_allowed(InteractiveMode::Full, kind, false), "{id}");
            assert!(journey_allowed(InteractiveMode::Full, kind, true), "{id}");
        }
        // Read-only journeys of `full` stay on without the opt-in.
        assert!(journey_allowed(
            InteractiveMode::Full,
            JourneyKind::DisclosureToggle,
            false
        ));
    }

    use super::*;

    fn candidate(confidence: f32, backend: i64) -> JourneyCandidate {
        JourneyCandidate {
            pattern_kind: crate::patterns::PatternKind::Disclosure,
            trigger_backend_id: Some(backend),
            controlled_backend_id: None,
            confidence,
            required_journey: JourneyKind::DisclosureToggle,
        }
    }

    /// Schneidet das Budget, sollen die unsichersten Kandidaten fallen — nicht
    /// die zuletzt erkannten. Vorher standen die nativen `<details>` (0.9)
    /// hinter jedem ARIA-Auslöser (0.7) und fielen als Erste heraus.

    #[test]
    fn kandidaten_laufen_nach_konfidenz_absteigend() {
        let list = vec![
            candidate(0.7, 1),
            candidate(0.9, 2),
            candidate(0.8, 3),
            candidate(0.9, 4),
        ];
        let ordered: Vec<i64> = by_descending_confidence(&list)
            .iter()
            .filter_map(|c| c.trigger_backend_id)
            .collect();
        // 0.9 zuerst, in Erkennungsreihenfolge; dann 0.8, dann 0.7.
        assert_eq!(ordered, vec![2, 4, 3, 1]);
    }

    #[test]
    fn basic_mode_excludes_full_only_journeys() {
        assert!(journey_allowed(
            InteractiveMode::Basic,
            JourneyKind::SkipLinkActivate,
            false
        ));
        assert!(journey_allowed(
            InteractiveMode::Basic,
            JourneyKind::ModalOpen,
            false
        ));
        assert!(!journey_allowed(
            InteractiveMode::Basic,
            JourneyKind::FormErrorSubmit,
            true
        ));
    }

    #[test]
    fn full_mode_allows_full_scope_journeys() {
        assert!(journey_allowed(
            InteractiveMode::Full,
            JourneyKind::FormErrorSubmit,
            true
        ));
    }

    #[test]
    fn compact_focus_evidence_is_part_of_public_journey_json() {
        let journey = crate::a11y_journey::finding::AccessibilityJourney {
            execution: crate::a11y_journey::finding::JourneyExecution {
                mode: "basic".to_string(),
                budget_ms: 1_000,
                candidates_detected: 1,
                attempted: 1,
                completed: 1,
                ..Default::default()
            },
            traces: Vec::new(),
            focus_evidence: vec![crate::accessibility::FocusSnapshot {
                selector: Some("#submit".to_string()),
                visible: true,
                in_viewport: true,
                focus_indicator: Some(crate::accessibility::FocusIndicatorStatus::Detected),
                ..Default::default()
            }],
        };

        let value = serde_json::to_value(journey).unwrap();
        assert_eq!(value["execution"]["completed"], 1);
        assert_eq!(value["focus_evidence"][0]["selector"], "#submit");
        assert_eq!(value["focus_evidence"][0]["visible"], true);
    }
}
