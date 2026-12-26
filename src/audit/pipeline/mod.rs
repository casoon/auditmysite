//! Audit Pipeline - Orchestrates the complete audit process
//!
//! Coordinates browser management, AXTree extraction, WCAG checking,
//! and report generation. Every audit runs two viewport passes (desktop 1280×800,
//! mobile 390×844) and blends results with 70 % mobile / 30 % desktop weighting.
//!
//! The synchronous post-processing of both passes lives in `assembly`, the
//! single-URL throttled performance passes in `throttled`. The run
//! configuration is in `config`, what one pass collected in `snapshot`, the
//! per-pass page setup in `viewport`, the navigation captures in `navigation`
//! and the rule runs of a pass in `run_rules`.

mod assembly;
mod config;
mod navigation;
mod run_rules;
mod snapshot;
mod throttled;
mod viewport;

use std::time::Instant;

use chromiumoxide::cdp::browser_protocol::network::{
    EnableParams as NetworkEnableParams, EventRequestWillBeSent, EventRequestWillBeSentExtraInfo,
};
use chromiumoxide::cdp::browser_protocol::page::SetBypassCspParams;
use chromiumoxide::cdp::browser_protocol::security::{
    EnableParams as SecurityEnableParams, EventVisibleSecurityStateChanged,
};
use chromiumoxide::Page;
use tracing::{debug, info, warn};

#[cfg(test)]
pub(crate) use self::assembly::audit_scope_from_config;
pub(crate) use self::assembly::shared_page_rule_refs;
use self::assembly::{
    aggregate_report, compute_viewport_site_quality, consolidate_module_runs,
    drop_single_viewport_redundant_roles, ensure_requested_module_runs, merge_wcag_violations,
    update_audit_quality, viewport_weighted_site_quality,
};
pub use self::config::PipelineConfig;
pub(crate) use self::config::DEFAULT_PERF_RUNS;
use self::navigation::{
    build_consent_privacy_snapshot, collect_certificate_details, collect_consent_cookie_signals,
    collect_navigation_snapshot, drain_main_document_request, MainDocumentRequest,
};
use self::run_rules::{page_rule_outcome, run_rules};
use self::snapshot::extract_snapshot;
pub(crate) use self::snapshot::SnapshotData;
use self::throttled::{
    apply_canonical_perf, attach_throttled_profile_subchecks, collect_throttled_performance,
};
use self::viewport::{
    capture_pass_screenshot, prepare_pass_collection, set_viewport, settle_animations,
};
use super::artifacts::{
    content_hash, save_artifacts, AuditArtifacts, CacheMeta, FetchArtifact, SnapshotArtifact,
};
use super::module::Viewport;
use super::normalized::normalize;
use super::report::{
    AuditReport, DualViewportResults, ViewportAuditData, ViewportScoreSet, ViewportScores,
};
use crate::accessibility::enrich_violations_with_page;
use crate::audit::scoring::AccessibilityScorer;
use crate::audit::Module;
use crate::browser::{
    consent::{handle_post_navigation, inject_consent_cookies},
    BrowserManager,
};
use crate::error::Result;
use crate::interaction::stability::{settle, wait_for_page_stability};
use crate::model::WcagLevel;
use crate::security::{analyze_security, SecurityAnalysis};
use crate::wcag;

// ── Public entry points ───────────────────────────────────────────────────────

/// Run a single-page dual-viewport audit.
pub async fn run_single_audit(
    url: &str,
    browser: &BrowserManager,
    config: &PipelineConfig,
) -> Result<AuditReport> {
    let start_time = Instant::now();
    info!("Starting audit for: {}", url);

    let page = browser.new_page().await?;
    debug!("Created new page");

    let result = audit_on_page(&page, url, browser, config, start_time).await;
    // Close it whether or not the audit succeeded: every page stays visible
    // (focus emulation), so one left open keeps executing its
    // scripts and slows down every later audit on the same browser.
    if let Err(e) = page.close().await {
        warn!("Failed to close audit page for {}: {}", url, e);
    }
    result
}

/// Re-derive the report's quality block after post-`audit_page` steps.
pub(crate) fn refresh_audit_quality(report: &mut AuditReport) {
    update_audit_quality(report);
}

/// Why the isolation pass cannot run, given the number of attributed
/// third-party origins (`None`: no baseline TBT or no attribution). A requested
/// check that is skipped still leaves this outcome in `module_runs` (#788).
pub(crate) fn isolation_skip_outcome(
    origins: Option<usize>,
) -> Option<crate::audit::collection::Collected<()>> {
    use crate::audit::collection::Collected;
    match origins {
        None => Some(Collected::Failed(
            "no_tbt_baseline_or_third_party_attribution",
        )),
        Some(0) => Some(Collected::NotApplicable("no_third_party_origins")),
        Some(_) => None,
    }
}

pub(crate) fn record_extra_outcome(
    report: &mut AuditReport,
    spec: &'static crate::audit::collection::CollectorSpec,
    outcome: crate::audit::collection::Collected<()>,
) {
    let log = crate::audit::collection::CollectionLog::new();
    log.record(spec, outcome);
    crate::audit::collection::fold_records(
        &mut report.accessibility.execution.module_runs,
        log.into_records(),
    );
}

/// The opt-in extra-reload checks (third-party isolation #531, SSR content gap
/// #534). Shared by the single-URL and the batch path, so a requested check
/// runs in both or leaves a recorded outcome (#788). The caller refreshes
/// `update_audit_quality` afterwards.
pub(crate) async fn run_extra_page_checks(
    page: &Page,
    url: &str,
    browser: &BrowserManager,
    config: &PipelineConfig,
    report: &mut AuditReport,
) {
    // Isolated third-party script impact (#531). Deliberately runs BEFORE
    // the throttled-performance pass below, so the baseline TBT it diffs
    // against is the normal, unthrottled audit_page measurement — not a
    // throttled LhMobile value the canonical-perf adoption might substitute
    // afterwards.
    if config.check_isolate_third_party_impact {
        let baseline = report.performance.as_ref().and_then(|p| {
            let baseline_tbt_ms = p.vitals.tbt.as_ref()?.value;
            let origins = p.third_party.as_ref()?.origins.clone();
            Some((baseline_tbt_ms, origins))
        });
        if let Some(outcome) = isolation_skip_outcome(baseline.as_ref().map(|(_, o)| o.len())) {
            record_extra_outcome(report, &crate::performance::third_party::ISOLATION, outcome);
        }
        if let Some((baseline_tbt_ms, origins)) = baseline {
            if !origins.is_empty() {
                let log = crate::audit::collection::CollectionLog::new();
                let impacts = log
                    .record(
                        &crate::performance::third_party::ISOLATION,
                        crate::performance::isolate_third_party_impact(
                            page,
                            browser,
                            url,
                            &origins,
                            baseline_tbt_ms,
                        )
                        .await,
                    )
                    .into_value()
                    .unwrap_or_default();
                crate::audit::collection::fold_records(
                    &mut report.accessibility.execution.module_runs,
                    log.into_records(),
                );
                if let Some(perf) = report.performance.as_mut() {
                    if let Some(third_party) = perf.third_party.as_mut() {
                        third_party.isolated_impact = impacts;
                    }
                }
                if let Err(e) = settle(page).await {
                    warn!(
                        "Browser settle failed after third-party isolation pass: {}",
                        e
                    );
                }
            }
        }
    }

    // Pre-consent privacy findings (#871): a visit in a clean browser
    // context of its own, independent of `page`. The module run is created
    // here because the check does not go through the catalog.
    if config.modules.contains(Module::Privacy) {
        run_privacy_check(url, browser, report).await;
    }

    // SSR/hydration content-gap check (#534). Runs after the third-party
    // isolation pass (if any) and before the throttled-performance passes,
    // same reasoning as #531: it needs one more full reload of the same
    // `page`, and `report.discoverability.content_visibility` (populated by
    // the catalog's derive phase inside `audit_page`) must already exist so
    // the finding can be appended to it.
    #[cfg(feature = "experimental")]
    if config.check_ssr_content {
        let log = crate::audit::collection::CollectionLog::new();
        let gap = log
            .record(
                &crate::content_visibility::ssr_gap::SSR_GAP,
                crate::content_visibility::ssr_gap::measure_ssr_content_gap(page, browser, url)
                    .await,
            )
            .into_value();
        crate::audit::collection::fold_records(
            &mut report.accessibility.execution.module_runs,
            log.into_records(),
        );
        if let Some(gap) = gap {
            if let Some(cv) = report.experimental.content_visibility.as_mut() {
                crate::content_visibility::append_ssr_content_gap_signal(cv, &gap);
            }
        }
        if let Err(e) = settle(page).await {
            warn!("Browser settle failed after SSR content-gap check: {}", e);
        }
    }
}

/// The privacy first visit and its findings (#871). A capture without a
/// value still yields an analysis whose checks read `not_measured`.
async fn run_privacy_check(url: &str, browser: &BrowserManager, report: &mut AuditReport) {
    use crate::privacy::{analyze_privacy, collect_first_visit, FirstVisitOptions, FIRST_VISIT};
    let log = crate::audit::collection::CollectionLog::new();
    let collected = collect_first_visit(browser, url, FirstVisitOptions::default()).await;
    let analysis = analyze_privacy(&collected);
    log.record(&FIRST_VISIT, collected);
    let runs = &mut report.accessibility.execution.module_runs;
    // The catalog never collects this module, so `audit_page` left a "no run
    // record" placeholder for it; this is its run.
    runs.retain(|run| run.module != "privacy");
    runs.push(crate::audit::ModuleRun {
        module: FIRST_VISIT.module.to_string(),
        status: crate::audit::ExecutionStatus::Completed,
        ..Default::default()
    });
    crate::audit::collection::fold_records(runs, log.into_records());
    report.experience.privacy = Some(analysis);
}

async fn audit_on_page(
    page: &Page,
    url: &str,
    browser: &BrowserManager,
    config: &PipelineConfig,
    start_time: Instant,
) -> Result<AuditReport> {
    let (mut report, snapshot) = audit_page(page, url, config, browser).await?;

    run_extra_page_checks(page, url, browser, config, &mut report).await;

    if config.modules.contains(Module::Performance) {
        let content_weight = report
            .performance
            .as_ref()
            .and_then(|p| p.content_weight.clone());
        let (throttled, canonical) =
            collect_throttled_performance(page, url, browser, config, content_weight.as_ref())
                .await;
        attach_throttled_profile_subchecks(&mut report, &throttled);
        report.throttled_performance = throttled;
        if let Some(canonical) = canonical {
            apply_canonical_perf(&mut report, canonical);
        }
    }

    update_audit_quality(&mut report);
    super::normalize_checked(&report)?;

    // Persist now that the report is final (post canonical-performance), so a
    // cache hit renders identically to this fresh run (#404).
    if config.persist_artifacts {
        persist_artifacts(url, config, &snapshot, &report);
    }

    let duration = start_time.elapsed();
    info!(
        "Audit completed for {} in {:?} (score: {})",
        url, duration, report.accessibility.score
    );

    Ok(report)
}

/// Audit a single page — dual-pass (desktop then mobile).
///
/// Handles its own viewport switching and URL navigation internally.
/// Callers must supply `browser` for re-navigation between passes.
///
/// Returns the report together with the captured `SnapshotData` so the caller
/// can persist the cache entry *after* any post-processing (e.g. the canonical
/// performance pass), keeping the cached report identical to a fresh render.
pub async fn audit_page(
    page: &Page,
    url: &str,
    config: &PipelineConfig,
    browser: &BrowserManager,
) -> Result<(AuditReport, SnapshotData)> {
    let start_time = Instant::now();
    // Threaded across both viewport passes: caps element-evidence crops at
    // MAX_ELEMENT_CROPS report-wide and captures each rule at most once
    // (desktop pass runs first, so it wins when a violation is confirmed in
    // both viewports — see `assembly::merge_wcag_violations`).
    let mut evidence_budget = crate::accessibility::ElementEvidenceBudget::new();
    let mut security_listener_failed = false;

    // Enable bypassing CSP on the page
    let _ = page.execute(SetBypassCspParams::new(true)).await;
    let mut security_events = if config.modules.contains(Module::Security) {
        match page
            .event_listener::<EventVisibleSecurityStateChanged>()
            .await
        {
            Ok(events) => {
                let _ = page.execute(SecurityEnableParams::default()).await;
                Some(events)
            }
            Err(e) => {
                warn!("Security CDP listener setup failed: {}", e);
                security_listener_failed = true;
                None
            }
        }
    } else {
        None
    };

    // ── Security: viewport-independent, fetch once ────────────────────────────
    // Security collections run outside the module catalog; they are folded
    // into the security run once it exists (#774).
    let security_collection = crate::audit::collection::CollectionLog::new();
    let mut security: Option<SecurityAnalysis> = if config.modules.contains(Module::Security) {
        match analyze_security(url, &security_collection).await {
            Ok(s) => Some(s),
            Err(e) => {
                warn!("Security analysis failed: {}", e);
                None
            }
        }
    } else {
        None
    };

    // ── Pre-navigation: inject consent cookies ────────────────────────────────
    if config.dismiss_consent {
        inject_consent_cookies(page, url).await;
    }

    // ── Pre-navigation: display mode (#653) ───────────────────────────────────
    // Stored choice + reduced motion for `--display`, and the body observer
    // behind `display/init-missing`. Persists across both viewport passes.
    crate::display::prepare_page(page, config.display_mode).await;

    // ── Pre-navigation: declared browser state (#787) ─────────────────────────
    if let Some(state) = &config.storage_state {
        state.apply(page, url).await;
    }

    // ── Desktop pass ──────────────────────────────────────────────────────────
    info!("Desktop pass starting for {}", url);
    set_viewport(page, Viewport::Desktop).await?;
    prepare_pass_collection(page, "desktop", config).await;
    let mut navigation_events = page.event_listener::<EventRequestWillBeSent>().await.ok();
    let mut navigation_extra_events = page
        .event_listener::<EventRequestWillBeSentExtraInfo>()
        .await
        .ok();
    let _ = page.execute(NetworkEnableParams::default()).await;
    let desktop_refresh = browser.navigate(page, url).await?;
    let main_document = match navigation_events.as_mut() {
        Some(events) => {
            let request =
                drain_main_document_request(events, navigation_extra_events.as_mut()).await;
            // The domain stays enabled: the page's extra request headers
            // (`Accept-Language`, `DNT`, `Sec-GPC`, set when the page was
            // created) only apply while it is, so disabling it sent the
            // mobile pass and every later reload without them (#1110).
            request
        }
        None => MainDocumentRequest::unobserved(),
    };
    drop(navigation_events);
    drop(navigation_extra_events);
    if let Some(sec) = &mut security {
        let https = sec.fetch.final_url.starts_with("https://");
        let details = if security_listener_failed {
            crate::audit::collection::Collected::Unsupported("security_listener_setup_failed")
        } else if !https {
            crate::audit::collection::Collected::NotApplicable("no_tls")
        } else {
            match collect_certificate_details(&mut security_events).await {
                Some(details) => crate::audit::collection::Collected::Measured(details),
                None => {
                    crate::audit::collection::Collected::Failed("certificate_state_unavailable")
                }
            }
        };
        if let Some(details) = security_collection
            .record(&crate::security::CERTIFICATE, details)
            .into_value()
        {
            sec.ssl.apply_certificate_details(details);
        }
    }

    let consent_cookies_before = collect_consent_cookie_signals(page).await;

    // ── Post-navigation: detect and optionally dismiss consent banner ─────────
    let mut consent_result = handle_post_navigation(page, config.dismiss_consent).await;
    let desktop_stability =
        wait_for_page_stability(page, "desktop", config.stability_budget_ms).await;
    if let Some(reason) = crate::audit::access_block::detect(page).await {
        return Err(crate::error::AuditError::AccessBlocked {
            url: url.to_string(),
            reason,
        });
    }
    if let Some(sec) = &mut security {
        crate::security::apply_meta_csp(sec, page, &security_collection).await;
    }
    let consent_privacy = Some(build_consent_privacy_snapshot(
        consent_cookies_before,
        collect_consent_cookie_signals(page).await,
    ));

    settle_animations(page, "desktop", config.stability_budget_ms).await;

    // Capture desktop screenshot
    let desktop_screenshot = capture_pass_screenshot(page, "Desktop").await;

    // Page-level collections outside the module catalog; folded into the
    // accessibility run once it exists (#777).
    let page_collection = crate::audit::collection::CollectionLog::new();
    let desktop_config = config.for_viewport(Viewport::Desktop);
    let mut desktop_snap = extract_snapshot(page, url, Viewport::Desktop, &desktop_config).await?;
    page_collection.record(
        &crate::audit::capture_collectors::AX_TREE,
        crate::audit::capture_collectors::ax_tree_collection(desktop_snap.ax_tree.len()),
    );
    let exclusion_selectors =
        crate::audit::exclusion::effective_selectors(&config.exclude_selectors);
    let mut exclusion_tally = crate::audit::exclusion::ExclusionTally::default();
    let desktop_exclusion =
        crate::audit::exclusion::resolve_scope(page, &exclusion_selectors).await;
    page_collection.record(
        &crate::audit::capture_collectors::EXCLUSION_SCOPE,
        desktop_exclusion.collection(),
    );
    exclusion_tally.record_scope(&desktop_exclusion);
    let (mut desktop_wcag, desktop_excluded, desktop_frames, desktop_visual) = run_rules(
        page,
        &mut desktop_snap,
        config,
        "desktop",
        &mut evidence_budget,
        &desktop_exclusion,
        desktop_screenshot.as_ref(),
    )
    .await;
    exclusion_tally.record_findings(crate::audit::exclusion::Pass::Desktop, &desktop_excluded);
    exclusion_tally.record_landmarks(desktop_exclusion.excluded_landmarks(&desktop_snap.ax_tree));

    // ── Mobile pass ───────────────────────────────────────────────────────────
    info!("Mobile pass starting for {}", url);
    set_viewport(page, Viewport::Mobile).await?;
    prepare_pass_collection(page, "mobile", config).await;
    let mobile_refresh = browser.navigate(page, url).await?;

    // ── Post-navigation: consent banner may reappear after mobile reload ──────
    let mobile_consent = handle_post_navigation(page, config.dismiss_consent).await;
    let mobile_stability =
        wait_for_page_stability(page, "mobile", config.stability_budget_ms).await;
    consent_result.merge(mobile_consent);
    page_collection.record(
        &crate::audit::capture_collectors::CONSENT_BANNER,
        crate::audit::capture_collectors::consent_collection(consent_result.status),
    );

    settle_animations(page, "mobile", config.stability_budget_ms).await;

    // Capture mobile screenshot
    let mobile_screenshot = capture_pass_screenshot(page, "Mobile").await;

    let mobile_config = config.for_viewport(Viewport::Mobile);
    let mut mobile_snap = extract_snapshot(page, url, Viewport::Mobile, &mobile_config).await?;
    page_collection.record(
        &crate::audit::capture_collectors::AX_TREE,
        crate::audit::capture_collectors::ax_tree_collection(mobile_snap.ax_tree.len()),
    );
    let mobile_exclusion = crate::audit::exclusion::resolve_scope(page, &exclusion_selectors).await;
    page_collection.record(
        &crate::audit::capture_collectors::EXCLUSION_SCOPE,
        mobile_exclusion.collection(),
    );
    exclusion_tally.record_scope(&mobile_exclusion);
    let (mut mobile_wcag, mobile_excluded, mobile_frames, mobile_visual) = run_rules(
        page,
        &mut mobile_snap,
        config,
        "mobile",
        &mut evidence_budget,
        &mobile_exclusion,
        mobile_screenshot.as_ref(),
    )
    .await;
    exclusion_tally.record_findings(crate::audit::exclusion::Pass::Mobile, &mobile_excluded);
    exclusion_tally.record_landmarks(mobile_exclusion.excluded_landmarks(&mobile_snap.ax_tree));

    // 1.4.10 Reflow — temporarily sets viewport to 320×256, then restores mobile.
    // Filtered by the finding's own axe_id ("css-overflow-hidden", REFLOW_RULE.axe_id)
    // with the same concrete ID used for RuleRun below, since
    // that's the id `[rules] disabled`/`enabled_only` in auditmysite.toml is
    // documented against and the one users actually see on the finding (#560).
    if matches!(config.wcag_level, WcagLevel::AA | WcagLevel::AAA)
        && config.rule_filter.should_run("css-overflow-hidden")
    {
        info!("Running reflow check at 320 CSS px...");
        let raw_reflow_findings = wcag::check_reflow_with_page(page).await;
        let (reflow_outcome, reflow_findings) = page_rule_outcome(
            "css-overflow-hidden",
            Some("1.4.10"),
            "mobile",
            raw_reflow_findings,
        );
        if !reflow_findings.is_empty() {
            info!("Found reflow violation at 320px");
        }
        mobile_wcag.rule_outcomes.push(reflow_outcome);
        mobile_wcag.extend_findings(reflow_findings);
        // check_reflow_with_page leaves the viewport at 320px — restore mobile
        if let Err(e) = set_viewport(page, Viewport::Mobile).await {
            warn!(
                "Failed to restore mobile viewport after reflow check: {}",
                e
            );
        }
    }

    // ── Merge ─────────────────────────────────────────────────────────────────
    drop_single_viewport_redundant_roles(&mut desktop_wcag, &mut mobile_wcag);
    let mut merged_wcag = merge_wcag_violations(&desktop_wcag, &mobile_wcag);

    // Page-level rules run once, on the mobile pass, but describe the page in
    // both viewports. Scoring desktop without them compared the two viewports
    // over different rule sets, so they count in both scores.
    let (desktop_acc, mobile_acc) = AccessibilityScorer::viewport_scores(
        &desktop_wcag.violations.iter().collect::<Vec<_>>(),
        &mobile_wcag.violations.iter().collect::<Vec<_>>(),
    );

    // The diagnostic site-quality values of a viewport start from its own
    // capped accessibility score; the displayed viewport scores stay before the
    // critical cap, which applies once to the blend (#1242).
    let (desktop_acc_capped, mobile_acc_capped) = AccessibilityScorer::viewport_capped_scores(
        &desktop_wcag.violations.iter().collect::<Vec<_>>(),
        &mobile_wcag.violations.iter().collect::<Vec<_>>(),
    );

    let desktop_perf_score = desktop_snap.performance.as_ref().map(|p| p.score.overall);
    let mobile_perf_score = mobile_snap.performance.as_ref().map(|p| p.score.overall);
    // No Web Vitals measured: a 0 here is no result (#QA-023) — drop it from
    // the blend as `module_scores` drops it from the site-quality score.
    // A module that lost a scoring collection is partial and drops out the
    // same way (#777).
    let measured = |p: &crate::audit::PerformanceResults| p.score.has_core_metrics();
    let desktop_perf_input = desktop_snap
        .performance
        .as_ref()
        .filter(|p| measured(p) && !desktop_snap.scoring_gap("performance"))
        .map(|p| p.score.overall);
    let mobile_perf_input = mobile_snap
        .performance
        .as_ref()
        .filter(|p| measured(p) && !mobile_snap.scoring_gap("performance"))
        .map(|p| p.score.overall);
    let mobile_seo_score = mobile_snap
        .seo
        .as_ref()
        .filter(|_| !mobile_snap.scoring_gap("seo"))
        .map(|s| s.score);
    let mobile_mf_score = mobile_snap
        .mobile
        .as_ref()
        .filter(|_| !mobile_snap.scoring_gap("mobile"))
        .map(|m| m.score);
    let mobile_hc_score = measured_html_conform_score(mobile_snap.html_conform.as_ref());

    let desktop_site_quality =
        compute_viewport_site_quality(desktop_acc_capped, &[("Performance", desktop_perf_input)]);
    let mobile_site_quality = compute_viewport_site_quality(
        mobile_acc_capped,
        &[
            ("Performance", mobile_perf_input),
            ("SEO", mobile_seo_score),
            ("Mobile", mobile_mf_score),
            ("HTML Conformance", mobile_hc_score),
        ],
    );
    let weighted_site_quality =
        viewport_weighted_site_quality(mobile_site_quality, desktop_site_quality);

    let viewport_scores = ViewportScores {
        desktop: ViewportScoreSet {
            accessibility: AccessibilityScorer::displayed_score(desktop_acc),
            performance: desktop_perf_score,
            site_quality: desktop_site_quality,
        },
        mobile: ViewportScoreSet {
            accessibility: AccessibilityScorer::displayed_score(mobile_acc),
            performance: mobile_perf_score,
            site_quality: mobile_site_quality,
        },
        weighted_site_quality,
    };
    let weighted_accessibility = viewport_scores.weighted_accessibility();

    let dual_viewport = DualViewportResults {
        desktop: ViewportAuditData {
            wcag_results: desktop_wcag,
            accessibility_score: desktop_acc,
            performance: desktop_snap.performance.clone(),
            seo: None,
            mobile: None,
            #[cfg(feature = "experimental")]
            ux: None,
            #[cfg(feature = "experimental")]
            journey: None,
            screenshot: desktop_screenshot.clone(),
            module_runs: consolidate_module_runs(&desktop_snap.module_runs),
        },
        mobile: ViewportAuditData {
            wcag_results: mobile_wcag,
            accessibility_score: mobile_acc,
            performance: mobile_snap.performance.clone(),
            seo: mobile_snap.seo.clone(),
            mobile: mobile_snap.mobile.clone(),
            #[cfg(feature = "experimental")]
            ux: mobile_snap.ux.clone(),
            #[cfg(feature = "experimental")]
            journey: mobile_snap.journey.clone(),
            screenshot: mobile_screenshot.clone(),
            module_runs: consolidate_module_runs(&mobile_snap.module_runs),
        },
    };

    // ── Build report ──────────────────────────────────────────────────────────
    // Use mobile pass as primary snapshot (mobile-first); desktop data lives in dual_viewport.
    let primary_snap = SnapshotData {
        ax_tree: mobile_snap.ax_tree.clone(),
        performance: mobile_snap.performance.clone(),
        seo: mobile_snap.seo.clone(),
        security,
        mobile: mobile_snap.mobile.clone(),
        #[cfg(feature = "experimental")]
        ux: mobile_snap.ux.clone(),
        #[cfg(feature = "experimental")]
        journey: mobile_snap.journey.clone(),
        html_conform: mobile_snap.html_conform.clone(),
        tech_stack: mobile_snap.tech_stack.clone(),
        best_practices: mobile_snap.best_practices.clone(),
        module_runs: desktop_snap
            .module_runs
            .iter()
            .chain(&mobile_snap.module_runs)
            .cloned()
            .collect(),
    };
    let mut primary_snap = primary_snap;
    if config.modules.contains(Module::Security) {
        primary_snap.module_runs.push(crate::audit::ModuleRun {
            module: "security".to_string(),
            status: if primary_snap.security.is_some() {
                crate::audit::ExecutionStatus::Completed
            } else {
                crate::audit::ExecutionStatus::Failed
            },
            reason_code: primary_snap
                .security
                .is_none()
                .then(|| "security_analysis_failed".to_string()),
            ..Default::default()
        });
        // The security run's own collections (headers, source maps,
        // certificate) decide whether it is complete (#774).
        crate::audit::collection::fold_records(
            &mut primary_snap.module_runs,
            security_collection.into_records(),
        );
    }

    // ── Pattern analysis — dedicated enrichment pass ──────────────────────────
    // Pattern violations come from the AXTree and reference real DOM nodes, so
    // they can be enriched with selectors just like WCAG violations. Running this
    // here (rather than inside aggregate_report) gives us access to the live page.
    let mut pattern_analysis = crate::patterns::analyze(&primary_snap.ax_tree);
    // Easy-language ("Leichte Sprache") availability needs raw DOM access
    // (CSS class names, <link hreflang> in <head>) not present in the
    // AXTree, so it runs as a separate async pass against the live page
    // rather than from the synchronous `analyze()` above (plan
    // 09-easy-language-detection.md).
    crate::patterns::easy_language::detect(
        page,
        &primary_snap.ax_tree,
        &mut pattern_analysis,
        &page_collection,
    )
    .await;
    // Help mechanisms (WCAG 3.2.6) likewise need the DOM: landmark regions
    // and `mailto:`/`tel:` targets. Recorded per page, compared in the batch.
    crate::patterns::help_mechanisms::detect(page, &mut pattern_analysis, &page_collection).await;
    let (mut pattern_violations, excluded_patterns) = crate::audit::exclusion::filter_findings(
        page,
        &mobile_exclusion,
        &primary_snap.ax_tree,
        pattern_analysis.violations.clone(),
    )
    .await;
    exclusion_tally.record_findings(crate::audit::exclusion::Pass::Mobile, &excluded_patterns);
    enrich_violations_with_page(page, &mut pattern_violations, &primary_snap.ax_tree).await;
    let (kept_patterns, demoted_patterns): (Vec<_>, Vec<_>) = pattern_violations
        .into_iter()
        .partition(|v| v.kind == crate::wcag::types::Outcome::Fail);
    merged_wcag.violations.extend(kept_patterns);
    merged_wcag.warnings.extend(demoted_patterns);

    // The navigation capture exists before the report is derived: modules
    // judge transport from it, not from the requested URL (#775).
    let (mut navigation, navigation_collection) = collect_navigation_snapshot(page, url).await;
    page_collection.record(
        &crate::audit::capture_collectors::NAVIGATION_SNAPSHOT,
        navigation_collection,
    );
    navigation.redirect_chain = main_document.redirect_chain;
    navigation.accept_language = main_document.accept_language;

    let mut report = aggregate_report(
        url,
        config,
        &primary_snap,
        merged_wcag,
        pattern_analysis,
        navigation,
        start_time.elapsed().as_millis() as u64,
    );
    // The screen-reader layer reads the mobile pass's tree, so the mobile
    // scope decides (#703) — before normalization derives the risk from it.
    if let Some(sr) = report.screen_reader_audit.as_mut() {
        let dropped = sr.apply_exclusion(|node_id| {
            mobile_exclusion.excludes_ax_node(node_id, &primary_snap.ax_tree)
        });
        exclusion_tally.record_screen_reader(dropped);
    }
    report.consent_banner_detected = consent_result.banner_detected;
    report.consent_banner_cmp = consent_result.cmp_name;
    report.consent_banner_dismissed = consent_result.dismissed;
    report.consent_privacy = consent_privacy;
    report.accessibility.execution.environment = crate::audit::ExecutionEnvironment {
        browser_version: browser.chrome_version().map(str::to_string),
        headless: browser.is_headless(),
        source: "live".to_string(),
    };
    report
        .accessibility
        .execution
        .scope
        .measurement_profile
        .browser = Some(browser.provenance().clone());
    report
        .accessibility
        .execution
        .scope
        .measurement_profile
        .accept_language = Some(browser.accept_language().to_string());
    // The transport the security analysis judges is the one the browser's
    // document used, not the probe's (#775).
    let document_https = report.document_is_https();
    if let Some(security) = report.security.as_mut() {
        crate::security::align_with_document_transport(security, document_https);
    }
    // The security headers come from a separate probe: they describe the
    // audited page only if the probe ended on the document the browser
    // loaded — same scheme and host after redirects (#775).
    if let Some(fetch) = report.security.as_ref().map(|s| s.fetch.clone()) {
        let log = crate::audit::collection::CollectionLog::new();
        log.record(
            &crate::security::DOCUMENT_MATCH,
            crate::security::document_match(
                &fetch,
                report
                    .accessibility
                    .execution
                    .navigation
                    .final_url
                    .as_deref(),
            ),
        );
        crate::audit::collection::fold_records(
            &mut report.accessibility.execution.module_runs,
            log.into_records(),
        );
    }
    // Second look at the status, in case the early check could not read the
    // page (see `access_block::detect`).
    if let Some(reason) = crate::audit::access_block::blocking_status(
        report
            .accessibility
            .execution
            .navigation
            .main_document_status,
    ) {
        return Err(crate::error::AuditError::AccessBlocked {
            url: url.to_string(),
            reason,
        });
    }
    report.accessibility.execution.navigation.stability = vec![desktop_stability, mobile_stability];
    page_collection.record(
        &crate::audit::capture_collectors::PAGE_STABILITY,
        crate::audit::capture_collectors::stability_collection(
            &report.accessibility.execution.navigation.stability,
        ),
    );
    // Before the journeys: they may operate the display toggle.
    report.accessibility.execution.display_modes =
        crate::display::detect(page, &page_collection).await;
    report.accessibility.execution.navigation.meta_refresh =
        [("desktop", desktop_refresh), ("mobile", mobile_refresh)]
            .into_iter()
            .filter_map(|(viewport, refresh)| {
                refresh.map(|refresh| crate::audit::ViewportMetaRefresh {
                    viewport: viewport.to_string(),
                    refresh,
                })
            })
            .collect();
    report.accessibility.execution.consent = crate::audit::ConsentAuditState {
        detected: report.consent_banner_detected,
        cmp: report.consent_banner_cmp.clone(),
        dismissal_requested: config.dismiss_consent,
        dismissed: report.consent_banner_dismissed,
        audited_content_state: if report.consent_banner_dismissed {
            crate::audit::AuditedContentState::AfterConsent
        } else if report.consent_banner_detected {
            crate::audit::AuditedContentState::BeforeConsent
        } else {
            crate::audit::AuditedContentState::Unknown
        },
        status: Some(consent_result.status),
        evidence: consent_result.evidence,
    };
    report.experience.visual = Some(crate::visual::VisualAudit {
        passes: vec![desktop_visual, mobile_visual],
    });
    report.dual_viewport = Some(dual_viewport);
    report.viewport_scores = Some(viewport_scores);
    // The viewport blend remains reproducible, with the same semantic caps
    // as normalization. A critical finding in either view bounds the raw
    // report too, so raw API consumers do not receive an inflated score.
    report.accessibility.score = AccessibilityScorer::cap_aggregated_score(
        weighted_accessibility,
        &report.accessibility.wcag_results.violations,
    ) as f32;
    report.accessibility.grade =
        AccessibilityScorer::calculate_grade(report.accessibility.score).to_string();

    if config.capture_screenshots {
        if let (Some(desktop), Some(mobile)) = (&desktop_screenshot, &mobile_screenshot) {
            report.page_screenshots = Some(crate::audit::report::PageScreenshots {
                desktop: desktop.bytes.clone(),
                mobile: mobile.bytes.clone(),
            });
            report.screenshot_status = crate::audit::ScreenshotStatus::Captured;
        } else {
            report.screenshot_status = crate::audit::ScreenshotStatus::Failed(
                "Failed to capture pass screenshots".to_string(),
            );
        }
    } else {
        report.screenshot_status = crate::audit::ScreenshotStatus::NotRequested;
    }

    // ── Accessibility-Journey-Layer (Phase 1 hook — no-op when `off`) ─────────
    // Single call site. Phases 2–5 extend the run() body, not this hook.
    let journey_ctx = crate::a11y_journey::RunContext {
        page,
        mode: config.interactive,
        allow_state_changes: config.allow_state_changes,
        patterns: report.patterns.as_ref(),
        ax_tree: &primary_snap.ax_tree,
        initial_url: url,
        locale: &config.lang,
        budget_ms: config.journey_budget_ms,
        #[cfg(feature = "experimental")]
        commerce: report.experimental.commerce.as_ref(),
    };
    match crate::a11y_journey::run(journey_ctx).await {
        Ok(Some(out)) => {
            let journey_partial =
                out.journey.execution.failed > 0 || out.journey.execution.budget_exhausted;
            crate::audit::capture_collectors::record_journeys(
                &page_collection,
                &out.journey.execution.runs,
            );
            report.accessibility_journey = Some(out.journey);
            report.interactive_findings = out.findings;
            let dropped = crate::audit::exclusion::filter_interactive_findings(
                page,
                &mobile_exclusion,
                &mut report.interactive_findings,
            )
            .await;
            exclusion_tally.record_interactive(dropped);
            report
                .accessibility
                .execution
                .module_runs
                .push(crate::audit::ModuleRun {
                    module: "accessibility_journey".to_string(),
                    status: if journey_partial {
                        crate::audit::ExecutionStatus::Partial
                    } else {
                        crate::audit::ExecutionStatus::Completed
                    },
                    reason_code: journey_partial.then(|| "journey_coverage_partial".to_string()),
                    ..Default::default()
                });
        }
        Ok(None) => {}
        Err(e) => {
            warn!("Accessibility-Journey-Layer failed: {}", e);
            report
                .accessibility
                .execution
                .module_runs
                .push(crate::audit::ModuleRun {
                    module: "accessibility_journey".to_string(),
                    status: crate::audit::ExecutionStatus::Failed,
                    reason_code: Some("journey_layer_failed".to_string()),
                    message: Some("The interactive audit could not be completed.".to_string()),
                    ..Default::default()
                });
        }
    }
    if config.interactive.is_enabled() {
        reset_tab_after_journeys(page).await;
    }
    report.accessibility.execution.exclusions = Some(exclusion_tally.into_report());
    let mut frame_coverage = crate::audit::frames::FrameCoverage::default();
    frame_coverage.record("desktop", &desktop_frames);
    frame_coverage.record("mobile", &mobile_frames);
    page_collection.record(
        &crate::audit::capture_collectors::FRAMES,
        crate::audit::capture_collectors::frames_collection(&frame_coverage),
    );
    report.accessibility.execution.frames = Some(frame_coverage);

    ensure_requested_module_runs(&mut report);
    if let Some(record) = crate::audit::capture_collectors::rule_execution_record(
        &report.accessibility.wcag_results.rule_outcomes,
    ) {
        page_collection.push(record);
    }
    crate::audit::collection::fold_records(
        &mut report.accessibility.execution.module_runs,
        page_collection.into_records(),
    );
    report.accessibility.execution.module_runs =
        consolidate_module_runs(&report.accessibility.execution.module_runs);
    update_audit_quality(&mut report);
    super::validation::normalize_checked_before_extra_checks(&report)?;

    // Persistence is deferred to the caller: the single-page path applies the
    // canonical (LhMobile) performance pass *after* audit_page returns, so
    // persisting here would cache a pre-canonical report that differs from a
    // fresh render (#404). The caller persists once the report is final.
    Ok((report, primary_snap))
}

/// The HTML-conformance score a viewport blend may use: an unchecked run
/// (`checked: false`, score 100 by contract) is no measurement and stays out
/// of the denominator, as in `module_scores` (#767).
pub(super) fn measured_html_conform_score(
    html: Option<&crate::html_conform::HtmlConformAnalysis>,
) -> Option<u32> {
    html.filter(|h| h.checked).map(|h| h.score)
}

/// Leave the page the journeys interacted with.
///
/// Journeys click triggers, open dialogs and move focus; what they open is not
/// always closable (www.dm.de: Escape closes none of its three info dialogs).
/// The later phases on this tab — third-party isolation, SSR gap, throttled
/// performance — start by configuring the tab *before* they reload the URL,
/// and on dm.de that ran against three open dialogs under CPU throttling: the
/// renderer stopped answering and every throttle profile timed out (73 s → 243 s,
/// Performance partial). Each of those phases navigates to the URL itself, so
/// nothing after the journeys needs the interacted state.
async fn reset_tab_after_journeys(page: &Page) {
    match tokio::time::timeout(std::time::Duration::from_secs(5), page.goto("about:blank")).await {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => warn!("Resetting the tab after the journeys failed: {}", e),
        Err(_) => warn!("Resetting the tab after the journeys timed out"),
    }
}

pub(crate) fn persist_artifacts(
    url: &str,
    config: &PipelineConfig,
    snapshot: &SnapshotData,
    report: &AuditReport,
) {
    let snapshot_artifact = SnapshotArtifact {
        ax_tree: snapshot.ax_tree.clone(),
        performance: snapshot.performance.clone(),
        seo: snapshot.seo.clone(),
        security: snapshot.security.clone(),
        mobile: snapshot.mobile.clone(),
        screen_reader_excluded_node_ids: report
            .screen_reader_audit
            .as_ref()
            .map(|sr| sr.excluded_node_ids.clone())
            .unwrap_or_default(),
        document: None,
        collected: None,
        locale: None,
        versions: None,
    }
    .with_collected(url, &config.lang, report);
    let hash = content_hash(&snapshot_artifact);
    let normalized = normalize(report).normalized;
    let wcag_level = report.wcag_level.to_string();
    let meta = CacheMeta {
        auditmysite_version: env!("CARGO_PKG_VERSION").to_string(),
        wcag_level: wcag_level.clone(),
        cached_at: report.timestamp,
        content_hash: hash.clone(),
        audit_signature: config.audit_signature(),
        fingerprint_version: crate::audit::artifacts::FINGERPRINT_VERSION,
    };
    let artifacts = AuditArtifacts {
        fetch: FetchArtifact {
            requested_url: url.to_string(),
            final_url: report
                .accessibility
                .execution
                .navigation
                .final_url
                .clone()
                .unwrap_or_else(|| report.url.clone()),
            status_code: report
                .accessibility
                .execution
                .navigation
                .main_document_status,
            fetched_at: report.timestamp,
            duration_ms: report.duration_ms,
        },
        snapshot: snapshot_artifact,
        audit: normalized,
        report: None,
        content_hash: hash,
        meta,
    };

    if let Err(e) = save_artifacts(url, &wcag_level, &artifacts) {
        warn!("Artifact persistence failed for {}: {}", url, e);
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests;
