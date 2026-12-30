//! Integration tests for the auditmysite audit pipeline.
//!
//! These tests require Chrome/Chromium to be installed and are marked `#[ignore]`
//! so they don't run in CI by default. Run with:
//!   cargo test --test integration_test -- --ignored
// The infallible `normalize` is the deprecated 1.x compatibility API; these tests
// exercise the model it derives, not the migration path.
#![allow(deprecated)]

mod common;

use std::path::PathBuf;
use std::sync::Arc;

use auditmysite::audit::{Module, ModuleSet};
use auditmysite::{audit_page, BrowserManager, BrowserOptions, PipelineConfig, WcagLevel};

/// Serve a local HTML file over HTTP on a random port.
/// Returns the URL (e.g. "http://127.0.0.1:PORT") and a shutdown handle.
///
/// The server itself lives in `common::fixture_server` — six copies of it
/// existed, all carrying the same race.
fn serve_fixture(filename: &str) -> (String, Arc<std::sync::atomic::AtomicBool>) {
    let fixture_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(filename);
    let html = std::fs::read_to_string(&fixture_path)
        .unwrap_or_else(|e| panic!("Failed to read fixture {}: {}", fixture_path.display(), e));

    let fixture = common::fixture_server::serve_html(html);
    (fixture.url.clone(), fixture.shutdown.clone())
}

async fn ci_browser() -> BrowserManager {
    let opts = BrowserOptions {
        no_sandbox: std::env::var("CI").is_ok(),
        ..Default::default()
    };
    BrowserManager::with_options(opts)
        .await
        .expect("Browser launch failed")
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn foundation_missing_observers_are_not_perfect_zero_metrics() {
    use auditmysite::performance::{extract_web_vitals, prepare_vitals_collection};
    let fixture = common::fixture_server::serve_html(
        "<!doctype html><html lang=en><title>Vitals</title><main><h1>Vitals fixture</h1></main></html>".into(),
    );
    let manager = ci_browser().await;
    let unprepared = manager.new_page().await.unwrap();
    manager.navigate(&unprepared, &fixture.url).await.unwrap();
    let log = auditmysite::audit::collection::CollectionLog::new();
    let missing = extract_web_vitals(&unprepared, &log).await.unwrap();
    assert!(
        missing.tbt.is_none(),
        "no observer must not mean zero blocking time"
    );
    assert!(
        missing.cls.is_none(),
        "no observer must not mean zero layout shift"
    );
    // #769: the state of each metric says why it is missing.
    let records = log.into_records();
    let state = |id: &str| {
        records
            .iter()
            .find(|r| r.collector == id)
            .map(|r| (r.state, r.reason_code.clone()))
            .unwrap_or_else(|| panic!("no record for {id}: {records:?}"))
    };
    use auditmysite::audit::collection::CollectionState;
    assert_eq!(state("performance.observers").0, CollectionState::Failed);
    for metric in ["performance.tbt", "performance.cls"] {
        assert_eq!(
            state(metric),
            (
                CollectionState::Failed,
                Some("observer_not_installed".to_string())
            )
        );
    }
    unprepared.close().await.unwrap();

    let prepared = manager.new_page().await.unwrap();
    prepare_vitals_collection(&prepared).await.unwrap();
    manager.navigate(&prepared, &fixture.url).await.unwrap();
    let log = auditmysite::audit::collection::CollectionLog::new();
    let measured = extract_web_vitals(&prepared, &log).await.unwrap();
    assert!(log
        .into_records()
        .iter()
        .filter(
            |r| ["performance.tbt", "performance.cls", "performance.fcp"]
                .contains(&r.collector.as_str())
        )
        .all(|r| r.state == CollectionState::Measured));
    assert!(
        measured.tbt.is_some(),
        "supported observer must preserve a measured zero"
    );
    assert!(
        measured.cls.is_some(),
        "supported observer must preserve a measured zero"
    );
    prepared.close().await.unwrap();
    fixture.stop();
}

/// Load a fixture with the vitals observers and return its web vitals.
async fn vitals_of(
    manager: &BrowserManager,
    html: String,
    slow_network: bool,
) -> auditmysite::performance::WebVitals {
    use auditmysite::performance::{extract_web_vitals, prepare_vitals_collection};
    let fixture = common::fixture_server::serve_html(html);
    let page = manager.new_page().await.unwrap();
    if slow_network {
        auditmysite::browser::throttle::apply_throttling(
            &page,
            auditmysite::browser::ThrottleProfile::Slow3G,
        )
        .await
        .unwrap();
    }
    prepare_vitals_collection(&page).await.unwrap();
    manager.navigate(&page, &fixture.url).await.unwrap();
    let vitals = extract_web_vitals(&page, &auditmysite::audit::collection::CollectionLog::new())
        .await
        .unwrap();
    page.close().await.unwrap();
    fixture.stop();
    vitals
}

/// #770: LCP is the last candidate, also one painted after `load` — the old
/// load+100 ms cut-off kept the small initial text as LCP.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn lcp_includes_a_hero_rendered_after_load() {
    let manager = ci_browser().await;
    let vitals = vitals_of(
        &manager,
        r#"<!doctype html><html lang=en><title>Late hero</title><main><p>Loading</p></main>
        <script>addEventListener('load', () => setTimeout(() => {
          const hero = document.createElement('h1');
          hero.style.fontSize = '64px';
          hero.textContent = 'A large hero headline that renders late '.repeat(6);
          document.querySelector('main').append(hero);
        }, 600));</script></html>"#
            .into(),
        false,
    )
    .await;
    let load = vitals.load_time.expect("load time");
    let lcp = vitals.lcp.expect("lcp").value;
    assert!(
        lcp > load + 400.0,
        "LCP {lcp} must include the late hero (load {load})"
    );
}

/// #770: a long task after `load` but before the quiet window blocks — the
/// old cut-off dropped every task that started after load+100 ms.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn tbt_counts_a_long_task_after_load() {
    let manager = ci_browser().await;
    let vitals = vitals_of(
        &manager,
        r#"<!doctype html><html lang=en><title>Late task</title><main><h1>Late task</h1></main>
        <script>addEventListener('load', () => setTimeout(() => {
          const end = performance.now() + 300;
          while (performance.now() < end) {}
        }, 400));</script></html>"#
            .into(),
        false,
    )
    .await;
    let tbt = vitals.tbt.expect("tbt").value;
    assert!(
        tbt >= 150.0,
        "the 300 ms task after load must block: TBT {tbt}"
    );
}

/// #770: a static page on a slow network has a late LCP and no long tasks.
/// TBT 0 is a measurement, and no warning calls it implausible.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn slow_static_page_measures_zero_blocking_time() {
    let manager = ci_browser().await;
    // A render-blocking stylesheet on the throttled connection holds the
    // first paint until it has arrived (the fixture answers every path with
    // the same ~110 KB document). No script runs at any point.
    let body = "Static text without any script. ".repeat(3500);
    let vitals = vitals_of(
        &manager,
        format!(
            "<!doctype html><html lang=en><title>Slow static</title>\
             <link rel=stylesheet href=/blocking.css><main><p>{body}</p></main></html>"
        ),
        true,
    )
    .await;
    assert_eq!(vitals.tbt.as_ref().map(|m| m.value), Some(0.0));
    let lcp = vitals.lcp.as_ref().expect("lcp").value;
    assert!(lcp > 1000.0, "slow transfer must delay LCP: {lcp}");
    assert!(auditmysite::performance::validate_metrics(&vitals)
        .iter()
        .all(|w| !w.contains("tbt")));
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn foundation_desktop_critical_caps_raw_and_exported_accessibility() {
    assert_critical_in_one_viewport_caps("narrow.matches ? 'Menu' : ''", true).await;
}

/// #772, the other direction: a critical barrier that only the mobile pass
/// sees limits the exported statement just the same.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn foundation_mobile_critical_caps_raw_and_exported_accessibility() {
    assert_critical_in_one_viewport_caps("narrow.matches ? '' : 'Menu'", false).await;
}

/// The empty button label appears in one viewport only; the page is clean in
/// the other. `label_expr` is the script expression for the button text.
async fn assert_critical_in_one_viewport_caps(label_expr: &str, desktop_critical: bool) {
    let html = r#"<!doctype html><html lang=en><meta name=viewport content="width=device-width, initial-scale=1"><title>Viewport cap fixture</title><main><h1>Viewport cap fixture</h1><button id=control></button></main><script>
    const narrow = matchMedia('(max-width: 700px)');
    function update() { document.getElementById('control').textContent = LABEL; }
    narrow.addEventListener('change', update); update();
    </script></html>"#
        .replace("LABEL", label_expr);
    let fixture = common::fixture_server::serve_html(html);
    let manager = ci_browser().await;
    let page = manager.new_page().await.unwrap();
    manager.navigate(&page, &fixture.url).await.unwrap();
    let (report, _) = audit_page(&page, &fixture.url, &default_config(), &manager)
        .await
        .unwrap();
    let scores = report.viewport_scores.as_ref().unwrap();
    let (critical, clean) = if desktop_critical {
        (scores.desktop.accessibility, scores.mobile.accessibility)
    } else {
        (scores.mobile.accessibility, scores.desktop.accessibility)
    };
    // The viewport scores are before the critical cap (#1242): the clean
    // viewport is untouched, the page score carries the cap of both.
    assert!(
        critical < clean && clean > 49,
        "fixture must isolate the critical defect to one viewport: {scores:?}"
    );
    assert!(report.accessibility.score <= 49.0);
    let normalized = auditmysite::audit::normalize(&report);
    assert_eq!(
        report.accessibility.score.round() as u32,
        normalized.normalized.score
    );
    // #772: grade and verdict follow the capped score, not the
    // uncapped mobile pass.
    let capped = normalized.normalized.score as f32;
    assert_eq!(
        normalized.normalized.grade,
        auditmysite::audit::AccessibilityScorer::calculate_grade(capped)
    );
    assert_eq!(
        normalized.normalized.decision.verdict,
        auditmysite::audit::Verdict::Fail
    );
    auditmysite::output::UnifiedReport::single(&normalized, &report)
        .to_json(false)
        .unwrap();
    page.close().await.unwrap();
    fixture.stop();
}

/// A stylesheet is unminified by its source, a GIF is a video candidate by its
/// frames: neither the transfer size nor the file name says so (#1435).
#[tokio::test]
#[ignore = "needs Chrome"]
async fn minification_and_gifs_are_judged_by_the_loaded_files() {
    use common::routing_server::{serve_routes, Route, Transport};
    let gif = |frames: usize| {
        let mut bytes = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\xff\xff\x00\x00\x00".to_vec();
        for _ in 0..frames {
            bytes.extend(b"\x21\xf9\x04\x00\x0a\x00\x00\x00");
            bytes.extend(b"\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x44\x01\x00");
        }
        bytes.push(0x3b);
        bytes
    };
    let html = r#"<!doctype html><html lang=en><title>Files</title>
<link rel=stylesheet href=/source.css><link rel=stylesheet href=/built.css>
<main><h1>Files</h1><img src=/spacer.gif alt=""><img src=/moving.gif alt="Moving"></main></html>"#;
    let source = ".card {\n    color: #222222;\n    margin: 0;\n}\n".repeat(400);
    let built = ".card{color:#222;margin:0}".repeat(800);
    let fixture = serve_routes(
        vec![
            Route::new("/", 200, html).header("Content-Type", "text/html"),
            Route::new("/source.css", 200, source).header("Content-Type", "text/css"),
            Route::new("/built.css", 200, built).header("Content-Type", "text/css"),
            Route::new("/spacer.gif", 200, gif(1)).header("Content-Type", "image/gif"),
            Route::new("/moving.gif", 200, gif(3)).header("Content-Type", "image/gif"),
        ],
        Transport::Http,
    );
    let url = format!("{}/", fixture.url);
    let manager = ci_browser().await;
    let page = manager.new_page().await.unwrap();
    let config = default_config().with_modules(
        ModuleSet::none()
            .with(Module::Seo)
            .with(Module::Performance),
    );
    let (report, _) = audit_page(&page, &url, &config, &manager).await.unwrap();

    let performance = report.performance.expect("performance measured");
    let minification = performance.minification.expect("minification measured");
    let styles: Vec<&str> = minification
        .unminified_styles
        .iter()
        .map(|asset| asset.url.as_str())
        .collect();
    assert_eq!(styles, [format!("{}/source.css", fixture.url)]);

    let seo = report.discoverability.seo.expect("SEO measured");
    let health = seo.page_health.expect("page health measured");
    assert_eq!(health.gif_images, 1);
}

/// Two triggers with the same defect are two findings that each name their
/// element (#1436).
#[tokio::test]
#[ignore = "needs Chrome"]
async fn journey_findings_name_the_element_they_operated() {
    let html = r#"<!doctype html><html lang=en><title>Disclosures</title><main><h1>Disclosures</h1>
<ul><li><button aria-expanded=false>Delivery</button><p hidden>We deliver within two days.</p></li>
<li><button aria-expanded=false>Returns</button><p hidden>You can return it for a month.</p></li></ul>
<script>document.querySelectorAll('button').forEach(b =>
  b.addEventListener('click', () => { const p = b.nextElementSibling; p.hidden = !p.hidden; }));</script>
</main></html>"#;
    let fixture = common::fixture_server::serve_html(html.to_string());
    let config = default_config().with_interactive(auditmysite::cli::InteractiveMode::Full);
    let manager = ci_browser().await;
    let page = manager.new_page().await.unwrap();
    let (report, _) = audit_page(&page, &fixture.url, &config, &manager)
        .await
        .unwrap();

    let elements: Vec<(&str, &str)> = report
        .interactive_findings
        .iter()
        .filter(|f| f.journey.starts_with("disclosure"))
        .map(|f| {
            (
                f.values.selector.as_deref().unwrap_or(""),
                f.values.element_name.as_deref().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(
        elements,
        [
            ("ul > li:nth-of-type(1) > button", "Delivery"),
            ("ul > li:nth-of-type(2) > button", "Returns"),
        ],
        "{:?}",
        report.interactive_findings
    );
}

/// #775: the main document's redirects are captured once, with the requested
/// URL and the URL it was served from; modules read the served document, not
/// the requested URL. (The `http:` → `https:` direction needs a certificate
/// Chrome trusts; its transport decision is pinned by the module unit tests
/// `*_follows_the_served_document`, this test pins the capture they rely on.)
#[tokio::test]
#[ignore = "needs Chrome"]
async fn foundation_redirect_chain_is_captured_once_for_all_modules() {
    use common::routing_server::{serve_routes, Route, Transport};
    let page_html = r#"<!doctype html><html lang=en><meta name=viewport content="width=device-width, initial-scale=1"><title>Final</title><main><h1>Final</h1></main></html>"#;
    let fixture = serve_routes(
        vec![
            Route::new("/start", 301, "").header("Location", "/middle"),
            Route::new("/middle", 302, "").header("Location", "/final"),
            Route::new("/final", 200, page_html).header("Content-Type", "text/html"),
        ],
        Transport::Http,
    );
    let requested = format!("{}/start", fixture.url);
    let manager = ci_browser().await;
    let page = manager.new_page().await.unwrap();
    let (report, _) = audit_page(&page, &requested, &default_config(), &manager)
        .await
        .unwrap();

    let nav = &report.accessibility.execution.navigation;
    assert_eq!(nav.requested_url, requested);
    assert_eq!(
        nav.final_url.as_deref(),
        Some(format!("{}/final", fixture.url).as_str())
    );
    assert_eq!(nav.redirect_count, 2);
    // #1110: the language the request carried is recorded as sent.
    assert!(
        nav.accept_language
            .as_deref()
            .is_some_and(|language| language.starts_with("en-US")),
        "{:?}",
        nav.accept_language
    );
    let hops: Vec<_> = nav
        .redirect_chain
        .iter()
        .map(|h| (h.url.clone(), h.status))
        .collect();
    assert_eq!(
        hops,
        vec![
            (requested.clone(), 301),
            (format!("{}/middle", fixture.url), 302)
        ]
    );
    assert_eq!(report.document_url(), format!("{}/final", fixture.url));
    assert!(!report.document_is_https());
    page.close().await.unwrap();
    fixture.stop();
}

/// #766: different rules at the same element in the two viewport passes both
/// survive the merge with their own viewport tag, and the same inner selector
/// in two frames stays two findings (the composite frame selector keeps them
/// apart; CDP frame ids differ between the passes and are no identity).
#[tokio::test]
#[ignore = "needs Chrome"]
async fn foundation_viewport_merge_keeps_rules_and_frames_apart() {
    let fixture = common::fixture_server::serve_html(r#"<!doctype html><html lang=en><meta name=viewport content="width=device-width, initial-scale=1"><title>Viewport merge fixture</title><main><h1>Viewport merge fixture</h1><button id=probe>Probe</button><iframe title="First frame" srcdoc="<!doctype html><html lang=en><title>a</title><main><button></button></main></html>"></iframe><iframe title="Second frame" srcdoc="<!doctype html><html lang=en><title>b</title><main><button></button></main></html>"></iframe></main><script>
    const narrow = matchMedia('(max-width: 700px)');
    function update() {
      const probe = document.getElementById('probe');
      probe.removeAttribute('role');
      probe.removeAttribute('aria-pressed');
      if (narrow.matches) { probe.setAttribute('aria-pressed', 'maybe'); }
      else { probe.setAttribute('role', 'bogus'); }
    }
    narrow.addEventListener('change', update); update();
    </script></html>"#.into());
    let manager = ci_browser().await;
    let page = manager.new_page().await.unwrap();
    manager.navigate(&page, &fixture.url).await.unwrap();
    let (report, _) = audit_page(&page, &fixture.url, &default_config(), &manager)
        .await
        .unwrap();
    let violations = &report.accessibility.wcag_results.violations;
    let at_probe = |rule: &str| {
        violations
            .iter()
            .find(|v| {
                v.rule_id.as_deref() == Some(rule)
                    && v.selector.as_deref().is_some_and(|s| s.contains("probe"))
            })
            .unwrap_or_else(|| panic!("{rule} at #probe missing: {violations:#?}"))
    };
    assert!(at_probe("aria/role-invalid")
        .tags
        .iter()
        .any(|t| t == "desktop-only"));
    assert!(at_probe("aria/attribute-value-invalid")
        .tags
        .iter()
        .any(|t| t == "mobile-only"));

    let frame_buttons: Vec<_> = violations
        .iter()
        .filter(|v| {
            v.rule_id.as_deref() == Some("buttons/name-missing")
                && v.selector.as_deref().is_some_and(|s| s.contains("[frame]"))
        })
        .collect();
    assert_eq!(frame_buttons.len(), 2, "one per frame: {frame_buttons:#?}");
    assert_ne!(frame_buttons[0].selector, frame_buttons[1].selector);
    assert!(frame_buttons
        .iter()
        .all(|v| v.tags.iter().any(|t| t == "both-viewports")));

    // The normalized report keeps both rules as their own findings.
    let normalized = auditmysite::audit::normalize(&report);
    for rule in ["aria/role-invalid", "aria/attribute-value-invalid"] {
        assert!(
            normalized
                .normalized
                .findings
                .iter()
                .any(|f| f.rule_id == rule),
            "{rule} missing in the normalized findings"
        );
    }
    auditmysite::output::UnifiedReport::single(&normalized, &report)
        .to_json(false)
        .unwrap();
    page.close().await.unwrap();
    fixture.stop();
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn chrome_axtree_exposes_svg_graphics_roles_and_the_rule_checks_names() {
    let (url, shutdown) = serve_fixture("svg_graphics_roles.html");
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");
    let tree = auditmysite::accessibility::extract_ax_tree(&page)
        .await
        .expect("AXTree extraction failed");
    let roles = tree
        .iter()
        .filter_map(|node| node.role.as_deref())
        .collect::<Vec<_>>();
    assert!(
        roles
            .iter()
            .any(|role| { matches!(*role, "graphics-document" | "graphics-symbol") }),
        "Chrome AXTree did not expose a graphics-* role: {roles:?}"
    );
    // Seit #690 prueft `svg/name-missing` aus dem geteilten Bestand das
    // `<svg>` selbst, gleich welche Rolle es traegt: das benannte
    // graphics-document besteht, das unbenannte graphics-symbol nicht.
    let doc = auditmysite::accessibility::fetch_dom_document(&page, &tree)
        .await
        .expect("DOM extraction failed");
    let results = auditmysite::wcag::shared::run_shared_rules(&doc, "en");
    let svg: Vec<_> = results
        .violations
        .iter()
        .filter(|v| v.rule_id.as_deref() == Some("svg/name-missing"))
        .collect();
    assert_eq!(svg.len(), 1, "{svg:?}");
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn default_config() -> PipelineConfig {
    let mut config = PipelineConfig::default()
        .with_wcag_level(WcagLevel::AA)
        .with_modules(ModuleSet::none())
        .with_interactive(auditmysite::cli::InteractiveMode::Off);
    config.lang = "de".to_string();
    config
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_wcag_parity_gaps_on_stable_fixture() {
    let (url, shutdown) = serve_fixture("parity_gaps.html");

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    // Der fehlende Titel ist seit #690 `document/title-missing` aus dem
    // geteilten Bestand; die eigene Regel prueft nur noch auf einen
    // nichtssagenden Titel und schweigt hier.
    let direct_title_findings = auditmysite::wcag::rules::check_page_titled_with_page(&page).await;
    assert!(
        direct_title_findings.is_empty(),
        "document-title must leave a missing title to the shared rule; got {direct_title_findings:?}"
    );

    let mut config = default_config();
    config.persist_artifacts = false;

    let (report, _snapshot) = audit_page(&page, &url, &config, &manager)
        .await
        .expect("Audit failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    let normalized = auditmysite::audit::normalize(&report).normalized;
    let axe_ids: std::collections::BTreeSet<_> = normalized
        .findings
        .iter()
        .filter_map(|finding| finding.axe_id.as_deref())
        .collect();
    let raw_rule_ids: Vec<_> = report
        .accessibility
        .wcag_results
        .violations
        .iter()
        .map(|v| (v.rule.as_str(), v.rule_id.as_deref()))
        .collect();

    assert!(
        axe_ids.contains("document/title-missing"),
        "missing title fixture should trigger document/title-missing; got {axe_ids:?}; raw {raw_rule_ids:?}"
    );
    // `landmarks/main-missing` is best practice without a criterion (#779):
    // a review hint, never a normalized WCAG finding.
    assert!(
        !axe_ids.contains("landmarks/main-missing"),
        "best practice must not be a WCAG finding; got {axe_ids:?}"
    );
    // Since #694 `landmarks/not-unique` is a review hint (WAI-ARIA asks for
    // distinct names only as SHOULD): it lands in the warnings, not in the
    // normalized findings.
    let review_ids: Vec<_> = report
        .accessibility
        .wcag_results
        .warnings
        .iter()
        .filter_map(|v| v.rule_id.as_deref())
        .collect();
    // One occurrence per defect: the missing main once, each of the two
    // same-named navs once (the AX and a former DOM check both reported them).
    let count = |id: &str| {
        raw_rule_ids
            .iter()
            .filter(|(_, rule_id)| *rule_id == Some(id))
            .count()
    };
    assert_eq!(
        review_ids
            .iter()
            .filter(|id| **id == "landmarks/main-missing")
            .count(),
        1,
        "missing main must be reported once as a hint; got {review_ids:?}"
    );
    assert_eq!(count("landmarks/main-missing"), 0, "raw {raw_rule_ids:?}");
    assert_eq!(
        count("document/title-missing"),
        1,
        "missing title must be reported once; raw {raw_rule_ids:?}"
    );
    assert_eq!(
        count("document-title"),
        0,
        "missing title must not be reported twice; raw {raw_rule_ids:?}"
    );
    assert_eq!(
        review_ids
            .iter()
            .filter(|id| **id == "landmarks/not-unique")
            .count(),
        2,
        "each duplicate nav must be reported once; review {review_ids:?}"
    );
    assert!(
        axe_ids.contains("keyboard/hidden-focusable"),
        "focusable element in aria-hidden subtree should trigger keyboard/hidden-focusable; got {axe_ids:?}"
    );
}

/// A text still animating when the capture runs (a 10 s animation that holds
/// opacity 0.2 outlasts the settle budget) is not judged on that frame: no
/// contrast violation, one `contrast/text-undetermined` hint that says its
/// contrast was not judged (a11y-rules 0.31.10, #706).
#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_contrast_of_an_animating_text_is_not_judged() {
    let (url, shutdown) = serve_fixture("long_finite_animation.html");
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let (report, _snapshot) = audit_page(&page, &url, &default_config(), &manager)
        .await
        .expect("Audit failed");
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    let contrast = |list: &[auditmysite::wcag::Violation]| -> Vec<(String, Option<String>)> {
        list.iter()
            .filter(|v| {
                v.rule_id
                    .as_deref()
                    .is_some_and(|id| id.starts_with("contrast/"))
            })
            .map(|v| (v.rule_id.clone().unwrap_or_default(), v.selector.clone()))
            .collect()
    };
    let results = &report.accessibility.wcag_results;
    assert!(
        contrast(&results.violations).is_empty(),
        "contrast judged on a frame of the animation: {:?}",
        contrast(&results.violations)
    );
    assert_eq!(
        contrast(&results.not_testables),
        vec![(
            "contrast/text-undetermined".to_string(),
            Some("p#notice".to_string())
        )],
        "the animating text is recorded as not judged"
    );
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_perfect_page_scores_high() {
    let (url, shutdown) = serve_fixture("perfect.html");

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let (report, _snapshot) = audit_page(&page, &url, &default_config(), &manager)
        .await
        .expect("Audit failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    // A well-structured page should score above 70 (no score suppression)
    assert!(
        report.accessibility.score >= 70.0,
        "Perfect page scored only {:.1}, expected >= 70",
        report.accessibility.score
    );

    // Should have few or no critical violations
    let critical_count = report
        .accessibility
        .wcag_results
        .violations
        .iter()
        .filter(|v| v.severity == auditmysite::Severity::Critical)
        .count();
    assert!(
        critical_count == 0,
        "Perfect page has {} critical violations",
        critical_count
    );
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_many_violations_page_scores_low() {
    let (url, shutdown) = serve_fixture("many_violations.html");

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let (report, _snapshot) = audit_page(&page, &url, &default_config(), &manager)
        .await
        .expect("Audit failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    // Page with many issues should score below 70
    assert!(
        report.accessibility.score < 70.0,
        "Violation-heavy page scored {:.1}, expected < 70",
        report.accessibility.score
    );

    // Should have multiple violations
    assert!(
        report.accessibility.wcag_results.violations.len() >= 3,
        "Expected at least 3 violations, got {}",
        report.accessibility.wcag_results.violations.len()
    );
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_full_audit_with_all_modules() {
    let (url, shutdown) = serve_fixture("perfect.html");

    let config = default_config().with_modules(
        ModuleSet::none()
            .with(Module::Performance)
            .with(Module::Seo)
            .with(Module::Security)
            .with(Module::Mobile),
    );

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let (report, _snapshot) = audit_page(&page, &url, &config, &manager)
        .await
        .expect("Audit failed");

    let normalized = auditmysite::audit::normalize(&report);
    auditmysite::output::UnifiedReport::single(&normalized, &report)
        .to_json(false)
        .expect("full pipeline must preserve export invariants");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    // All modules should have results
    assert!(
        report.performance.is_some(),
        "Performance results should be present"
    );
    assert!(
        report.discoverability.seo.is_some(),
        "SEO results should be present"
    );
    assert!(
        report.security.is_some(),
        "Security results should be present"
    );
    assert!(
        report.experience.mobile.is_some(),
        "Mobile results should be present"
    );

    // Site-quality score should be calculated
    let overall = auditmysite::audit::normalize(&report)
        .normalized
        .site_quality_score;
    assert!(
        overall > 0 && overall <= 100,
        "Site-quality score {} out of range",
        overall
    );
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_output_formats() {
    let (url, shutdown) = serve_fixture("perfect.html");

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let (report, _snapshot) = audit_page(&page, &url, &default_config(), &manager)
        .await
        .expect("Audit failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    // JSON output should be valid JSON (v2.0 envelope)
    let normalized = auditmysite::audit::normalize(&report);
    let json = auditmysite::format_json_normalized(&normalized, &report, true)
        .expect("JSON formatting failed");
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("Invalid JSON output");
    assert_eq!(
        parsed.get("schema_version").and_then(|v| v.as_str()),
        Some("2.2"),
        "JSON should contain schema_version 2.2"
    );
    let pages = parsed
        .get("pages")
        .expect("JSON should contain pages array");
    let page = pages
        .get(0)
        .expect("pages array should have at least one entry");
    assert!(
        page.get("url").is_some(),
        "page entry should contain url field"
    );
    assert!(
        page.get("accessibility_score").is_some(),
        "page entry should contain accessibility_score field"
    );
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_mobile_issues_detected() {
    let (url, shutdown) = serve_fixture("mobile_issues.html");

    let config = default_config().with_modules(ModuleSet::none().with(Module::Mobile));

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let (report, _snapshot) = audit_page(&page, &url, &config, &manager)
        .await
        .expect("Audit failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    let mobile = report
        .experience
        .mobile
        .expect("Mobile analysis should be present");

    // Missing viewport should be detected
    assert!(
        !mobile.viewport.has_viewport,
        "Should detect missing viewport"
    );

    // Should have mobile issues
    assert!(
        !mobile.issues.is_empty(),
        "Should detect mobile issues, got none"
    );

    // Score should be penalized
    assert!(
        mobile.score < 100,
        "Mobile score should be < 100 with issues, got {}",
        mobile.score
    );
}

/// Errors the browser logs itself — a 404 image, a CSP violation — never pass
/// through `console.error` or `window.onerror`; they only arrive through the
/// CDP Log domain. A page that triggers both must report them.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn console_errors_include_what_the_browser_logs_itself() {
    let (url, shutdown) = serve_fixture("browser_logged_errors.html");
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    auditmysite::best_practices::prepare_console_collection(&page)
        .await
        .expect("console collection setup");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");
    let collected = auditmysite::best_practices::take_console_results(&page).await;
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
    let analysis = collected.into_value().expect("console collected");
    let texts: Vec<&str> = analysis.errors.iter().map(|m| m.message.as_str()).collect();
    assert!(
        texts.iter().any(|t| t.contains("Content Security Policy")),
        "CSP violation missing: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Failed to load resource")),
        "failed resource load missing: {texts:?}"
    );
    assert_eq!(analysis.error_count, analysis.errors.len());
}

/// HTML compares the `name` of a `<meta>` ASCII case-insensitively, so
/// `name="Description"` is the description. tele-media-gmbh.de writes it that
/// way; the SEO check reported it missing, and a `Viewport` tag would have
/// made a responsive page read as "no mobile layout".
#[tokio::test]
#[ignore = "needs Chrome"]
async fn meta_names_are_read_regardless_of_case() {
    let (url, shutdown) = serve_fixture("meta_names_mixed_case.html");
    let config =
        default_config().with_modules(ModuleSet::none().with(Module::Seo).with(Module::Mobile));
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");
    let (report, _snapshot) = audit_page(&page, &url, &config, &manager)
        .await
        .expect("Audit failed");
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
    let seo = report.discoverability.seo.expect("seo analysis");
    assert!(
        seo.meta
            .description
            .as_deref()
            .is_some_and(|d| d.contains("capital D")),
        "description not read: {:?}",
        seo.meta.description
    );
    assert_eq!(seo.meta.robots.as_deref(), Some("noindex"));
    assert!(seo.meta.viewport.is_some(), "viewport not read");
    let mobile = report.experience.mobile.expect("mobile analysis");
    assert!(
        mobile.viewport.has_viewport,
        "mobile did not see the viewport"
    );
}

async fn mobile_of(fixture: &'static str) -> auditmysite::MobileFriendliness {
    let (url, shutdown) = serve_fixture(fixture);
    let config = default_config().with_modules(ModuleSet::none().with(Module::Mobile));
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");
    let (report, _snapshot) = audit_page(&page, &url, &config, &manager)
        .await
        .expect("Audit failed");
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
    report
        .experience
        .mobile
        .expect("Mobile analysis should be present")
}

/// A page without viewport meta and without media queries has no mobile
/// layout: a phone renders it at the 980 px fallback and zooms it out, so
/// nothing overflows and the old flat penalty left it at 80, "Good". It must
/// land in the Critical band, and its content must not count as fitting the
/// device. A responsive page keeps its perfect score.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn page_without_mobile_layout_scores_critical_and_responsive_page_does_not() {
    let desktop_only = mobile_of("no_mobile_layout.html").await;
    assert!(!desktop_only.viewport.has_viewport);
    assert!(!desktop_only.content_sizing.uses_media_queries);
    // The page is wider than the device (≈980 px layout on a 390 px phone):
    // it only fits by being shrunk, so sizes are judged as they reach the eye.
    assert!(
        desktop_only.content_sizing.has_horizontal_scroll,
        "layout wider than the device is overflow"
    );
    assert!(!desktop_only.content_sizing.fits_viewport);
    assert!(
        desktop_only.font_sizes.base_font_size < 8.0,
        "16 px text on a zoomed-out page renders at ≈6 px, got {}",
        desktop_only.font_sizes.base_font_size
    );
    assert!(desktop_only.font_sizes.legible_percentage < 50.0);
    assert!(
        desktop_only.touch_targets.small_targets > 0,
        "a 48 px link renders at ≈19 px: {:?}",
        desktop_only.touch_targets
    );
    assert!(
        desktop_only.score < 40,
        "no mobile layout must score in the Critical band, got {}",
        desktop_only.score
    );

    let responsive = mobile_of("responsive_layout.html").await;
    assert!(responsive.viewport.has_viewport);
    assert!(responsive.content_sizing.uses_media_queries);
    assert!(responsive.content_sizing.fits_viewport);
    assert!(responsive.issues.is_empty(), "{:?}", responsive.issues);
    assert_eq!(responsive.score, 100);
}

/// "little visible text in the upper area of the page" is a claim
/// about the rendered page, and is now measured there. The old proxy — the
/// first 50 nodes of the accessibility tree in document order — said the
/// opposite on both of these fixtures: tree order puts the heading first
/// either way, so neither page could be told from the other.
#[tokio::test]
#[ignore = "needs Chrome"]
#[cfg(feature = "experimental")]
async fn test_early_text_is_measured_above_the_fold_not_in_tree_order() {
    async fn flagged(fixture: &'static str) -> bool {
        use auditmysite::page_flow::FrictionKind;

        let (url, shutdown) = serve_fixture(fixture);
        let manager = ci_browser().await;
        let page = manager.new_page().await.expect("New page failed");
        manager
            .navigate(&page, &url)
            .await
            .expect("Navigation failed");
        // `Module::Seo` is the JourneyModule's gate; the module itself is an
        // experimental indicator (#916).
        let mut config = default_config();
        config.modules = config.modules.with(Module::Seo);
        config.experimental = vec![auditmysite::audit::ExperimentalIndicator::Journey];
        let (report, _snapshot) = audit_page(&page, &url, &config, &manager)
            .await
            .expect("Audit failed");
        shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
        report
            .experimental
            .journey
            .expect("journey analysis present")
            .friction_points
            .iter()
            .any(|f| matches!(f.kind, FrictionKind::LittleEarlyText))
    }

    // Text pushed below a 3000px hero — the visitor meets nothing.
    assert!(
        flagged("early_text_below_fold.html").await,
        "a page whose text starts below the fold must be flagged"
    );
    // Heading and paragraph at the top.
    assert!(
        !flagged("early_text_above_fold.html").await,
        "a page that opens with a heading and a paragraph must not be flagged"
    );
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_modern_contrast_resolution() {
    let (url, shutdown) = serve_fixture("modern_contrast.html");

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let (report, _snapshot) = audit_page(&page, &url, &default_config(), &manager)
        .await
        .expect("Audit failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    // Let's debug print violations to see what we found
    for violation in &report.accessibility.wcag_results.violations {
        println!(
            "Violation: rule={}, selector={:?}, message={}",
            violation.rule, violation.selector, violation.message
        );
    }

    // Filter violations by contrast rule "1.4.3"
    let contrast_violations: Vec<_> = report
        .accessibility
        .wcag_results
        .violations
        .iter()
        .filter(|v| v.rule == "1.4.3")
        .collect();

    // We expect exactly one contrast violation (the deliberate failure box)
    assert!(
        !contrast_violations.is_empty(),
        "Should have detected the deliberate contrast violation"
    );

    // The deliberate violation is inside the container with class modern-low-contrast-fail, or element with class low-contrast-text
    let has_deliberate_violation = contrast_violations.iter().any(|v| {
        v.selector
            .as_deref()
            .map(|s| {
                s.contains("low-contrast-text")
                    || s.contains("violation-fail-box")
                    || s.contains("modern-low-contrast-fail")
            })
            .unwrap_or(false)
    });
    assert!(
        has_deliberate_violation,
        "Deliberate contrast violation was not identified correctly"
    );

    // Ensure that none of the passing boxes (tailwind, oklch, transparency) were flagged as contrast violations.
    let has_false_positives = contrast_violations.iter().any(|v| {
        if let Some(ref s) = v.selector {
            s.contains("tailwind-pass-box")
                || s.contains("oklch-pass-box")
                || s.contains("transparency-pass-box")
                || s.contains("tailwind-space-separated-pass")
                || s.contains("oklch-pass")
                || s.contains("transparent-text-pass")
        } else {
            false
        }
    });
    assert!(
        !has_false_positives,
        "Detected false positives in modern contrast color checks"
    );
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_image_contrast_pixel_sampling() {
    let (url, shutdown) = serve_fixture("image_contrast.html");

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let (report, _snapshot) = audit_page(&page, &url, &default_config(), &manager)
        .await
        .expect("Audit failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    // Filter contrast rule "1.4.3" violations and warnings
    let contrast_violations: Vec<_> = report
        .accessibility
        .wcag_results
        .violations
        .iter()
        .filter(|v| v.rule == "1.4.3")
        .collect();

    let contrast_warnings: Vec<_> = report
        .accessibility
        .wcag_results
        .warnings
        .iter()
        .filter(|v| v.rule == "1.4.3")
        .collect();

    // Debug output
    for v in &contrast_violations {
        println!(
            "Confirmed Violation: selector={:?}, message={}",
            v.selector, v.message
        );
    }
    for w in &contrast_warnings {
        println!(
            "NeedsReview Warning: selector={:?}, message={}",
            w.selector, w.message
        );
    }

    // Assertions for pass-text: should be absent from both violations and warnings
    let has_pass_violation = contrast_violations.iter().any(|v| {
        v.selector
            .as_deref()
            .map(|s| s.contains("pass-text") || s.contains("gradient-pass-box"))
            .unwrap_or(false)
    });
    let has_pass_warning = contrast_warnings.iter().any(|w| {
        w.selector
            .as_deref()
            .map(|s| s.contains("pass-text") || s.contains("gradient-pass-box"))
            .unwrap_or(false)
    });
    assert!(
        !has_pass_violation,
        "The dark-gradient text should not be a confirmed violation"
    );
    assert!(
        !has_pass_warning,
        "The dark-gradient text should not be a manual review warning (should pass completely)"
    );

    // Assertions for fail-text: should be present in violations, but absent from warnings
    let has_fail_violation = contrast_violations.iter().any(|v| {
        v.selector
            .as_deref()
            .map(|s| s.contains("fail-text") || s.contains("gradient-fail-box"))
            .unwrap_or(false)
    });
    let has_fail_warning = contrast_warnings.iter().any(|w| {
        w.selector
            .as_deref()
            .map(|s| s.contains("fail-text") || s.contains("gradient-fail-box"))
            .unwrap_or(false)
    });
    assert!(
        has_fail_violation,
        "The light-gradient text should be a confirmed violation"
    );
    assert!(
        !has_fail_warning,
        "The light-gradient text should not be a manual review warning (it should fail)"
    );

    // Assertions for warn-text: should be present in warnings, but absent from violations
    let has_warn_violation = contrast_violations.iter().any(|v| {
        v.selector
            .as_deref()
            .map(|s| s.contains("warn-text") || s.contains("gradient-warn-box"))
            .unwrap_or(false)
    });
    let has_warn_warning = contrast_warnings.iter().any(|w| {
        w.selector
            .as_deref()
            .map(|s| s.contains("warn-text") || s.contains("gradient-warn-box"))
            .unwrap_or(false)
    });
    assert!(
        !has_warn_violation,
        "The split-gradient text should not be a confirmed violation"
    );
    assert!(
        has_warn_warning,
        "The split-gradient text should be a manual review warning"
    );
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_opacity_overlay_contrast_pixel_sampling() {
    // Regression for #527: an uncertain-background element (opacity stack,
    // translucent overlay sibling, or an actual <img> behind text) whose
    // CSS-derived colors look fine in isolation must still be pixel-sampled
    // and surfaced, instead of silently producing zero findings.
    let (url, shutdown) = serve_fixture("opacity_overlay_contrast.html");

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let (report, _snapshot) = audit_page(&page, &url, &default_config(), &manager)
        .await
        .expect("Audit failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    let contrast_violations: Vec<_> = report
        .accessibility
        .wcag_results
        .violations
        .iter()
        .filter(|v| v.rule == "1.4.3")
        .collect();
    let contrast_warnings: Vec<_> = report
        .accessibility
        .wcag_results
        .warnings
        .iter()
        .filter(|v| v.rule == "1.4.3")
        .collect();

    for v in &contrast_violations {
        println!(
            "Confirmed Violation: selector={:?}, message={}",
            v.selector, v.message
        );
    }
    for w in &contrast_warnings {
        println!(
            "NeedsReview Warning: selector={:?}, message={}",
            w.selector, w.message
        );
    }

    let is_flagged = |needle: &str| -> bool {
        let in_violations = contrast_violations
            .iter()
            .filter(|v| v.selector.as_deref().is_some_and(|s| s.contains(needle)))
            .count();
        let in_warnings = contrast_warnings
            .iter()
            .filter(|w| w.selector.as_deref().is_some_and(|s| s.contains(needle)))
            .count();
        assert!(
            in_violations + in_warnings <= 1,
            "{needle} must be flagged at most once across violations+warnings, got {} violations and {} warnings",
            in_violations,
            in_warnings
        );
        in_violations + in_warnings == 1
    };

    assert!(
        is_flagged("opacity-text") || is_flagged("opacity-box"),
        "opacity-stacked text must now be flagged (previously missed entirely)"
    );
    assert!(
        is_flagged("overlay-text") || is_flagged("overlay-box"),
        "text under a translucent overlay sibling must now be flagged"
    );
    assert!(
        is_flagged("img-text") || is_flagged("img-box"),
        "text layered over an actual <img> must now be flagged"
    );
}

/// #343 — catalog-driven audit produces a complete report structure.
#[tokio::test]
#[ignore = "needs Chrome"]
#[cfg(feature = "experimental")]
async fn test_catalog_driven_audit_complete_structure() {
    let (url, shutdown) = serve_fixture("perfect.html");

    // The derived indicators are experimental (#916): content_visibility
    // brings source_quality and ai_visibility.
    let config = default_config()
        .with_modules(
            ModuleSet::none()
                .with(Module::Performance)
                .with(Module::Seo)
                .with(Module::Mobile),
        )
        .with_experimental(vec![
            auditmysite::audit::ExperimentalIndicator::ContentVisibility,
        ]);

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let (report, _snapshot) = auditmysite::audit_page(&page, &url, &config, &manager)
        .await
        .expect("Audit failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    assert!(
        report.experimental.source_quality.is_some(),
        "source_quality must be populated"
    );
    assert!(
        report.experimental.ai_visibility.is_some(),
        "ai_visibility must be populated"
    );
    assert!(
        report.experimental.content_visibility.is_some(),
        "content_visibility must be populated"
    );
    assert!(
        report.discoverability.source_quality.is_none()
            && report.discoverability.ai_visibility.is_none()
            && report.discoverability.content_visibility.is_none(),
        "the ordinary report fields do not carry experimental results"
    );
    assert!(report.accessibility.score >= 0.0 && report.accessibility.score <= 100.0);
}

/// #345 — a page that causes a sub-analysis to fail does not abort the audit.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_partial_module_failure_does_not_abort_audit() {
    let (url, shutdown) = serve_fixture("many_violations.html");

    let config = default_config().with_modules(
        ModuleSet::none()
            .with(Module::Performance)
            .with(Module::Seo)
            .with(Module::Security)
            .with(Module::Mobile),
    );

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let (report, _snapshot) = auditmysite::audit_page(&page, &url, &config, &manager)
        .await
        .expect("Audit must succeed even when sub-analyses fail");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    assert!(
        !report.accessibility.wcag_results.violations.is_empty()
            || report.accessibility.wcag_results.passes > 0,
        "WCAG results must be present"
    );
}

/// #346 — auditing two URLs sequentially with the same BrowserManager succeeds.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_sequential_two_url_audit() {
    let (url1, shutdown1) = serve_fixture("perfect.html");
    let (url2, shutdown2) = serve_fixture("many_violations.html");

    let manager = ci_browser().await;

    let page1 = manager.new_page().await.expect("page 1 failed");
    manager.navigate(&page1, &url1).await.expect("nav 1 failed");
    let (report1, _snapshot) = auditmysite::audit_page(&page1, &url1, &default_config(), &manager)
        .await
        .expect("audit 1 failed");

    let page2 = manager.new_page().await.expect("page 2 failed");
    manager.navigate(&page2, &url2).await.expect("nav 2 failed");
    let (report2, _snapshot) = auditmysite::audit_page(&page2, &url2, &default_config(), &manager)
        .await
        .expect("audit 2 failed");

    shutdown1.store(true, std::sync::atomic::Ordering::Relaxed);
    shutdown2.store(true, std::sync::atomic::Ordering::Relaxed);

    assert!(
        report1.accessibility.score > report2.accessibility.score,
        "perfect page ({:.1}) should beat violations page ({:.1})",
        report1.accessibility.score,
        report2.accessibility.score
    );
}

/// #347 — JSON output from a catalog-driven audit validates against the v2.0 envelope.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_catalog_audit_json_envelope_v2() {
    let (url, shutdown) = serve_fixture("perfect.html");

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let (report, _snapshot) = auditmysite::audit_page(&page, &url, &default_config(), &manager)
        .await
        .expect("Audit failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    let normalized = auditmysite::audit::normalize(&report);
    let json = auditmysite::format_json_normalized(&normalized, &report, true)
        .expect("JSON formatting failed");
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("invalid JSON");

    assert_eq!(
        parsed["schema_version"].as_str(),
        Some("2.2"),
        "schema_version must be 2.2"
    );
    assert_eq!(
        parsed["report_type"].as_str(),
        Some("single"),
        "report_type must be single"
    );
    let pages = parsed["pages"].as_array().expect("pages must be array");
    assert!(!pages.is_empty(), "pages must have at least one entry");
    assert!(pages[0]["url"].is_string(), "page entry must have url");
    assert!(
        pages[0]["accessibility_score"].is_number(),
        "page entry must have accessibility_score"
    );
}

/// Regression test for #513: `label-in-name/mismatch` (shared rule since #692)
/// must not flag a mismatch caused purely by `textContent`'s lack of
/// whitespace at element boundaries, must downgrade a compound widget's
/// plausible-but-unverifiable mismatch to a warning rather than an
/// auto-confirmed violation, and must still catch a genuine label/name
/// mismatch.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_label_in_name_false_positives() {
    let (url, shutdown) = serve_fixture("label_in_name.html");

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let (report, _snapshot) = audit_page(&page, &url, &default_config(), &manager)
        .await
        .expect("Audit failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    let wcag = &report.accessibility.wcag_results;
    let findings: Vec<_> = wcag
        .violations
        .iter()
        .chain(&wcag.warnings)
        .filter(|v| v.rule_id.as_deref() == Some("label-in-name/mismatch"))
        .collect();

    let whitespace_boundary = findings.iter().find(|v| v.message.contains("Loads slowly"));
    assert!(
        whitespace_boundary.is_none(),
        "adjacent-element whitespace gap must not be flagged as a mismatch; got {findings:?}"
    );

    let compound_widget = findings
        .iter()
        .find(|v| v.message.contains("Site is slow"))
        .expect("compound widget with a concise aria-label should still surface a finding");
    assert_eq!(
        compound_widget.kind,
        auditmysite::wcag::types::Outcome::Review,
        "compound widget mismatch should be a warning, not an auto-confirmed violation; got {compound_widget:?}"
    );

    let genuine_mismatch = findings
        .iter()
        .find(|v| v.message.contains("Submit order"))
        .expect("a genuine label/name mismatch must still be caught");
    assert_eq!(
        genuine_mismatch.kind,
        auditmysite::wcag::types::Outcome::Fail,
        "genuine mismatch should stay a confirmed violation; got {genuine_mismatch:?}"
    );
}

/// #652: an undersized link passes 2.5.8 and 2.5.5 when another visible,
/// non-inert, non-aria-hidden link to the same destination meets the size
/// ("Equivalent" exception). A fragment into another document is ignored, one
/// into the current page is not. Hidden, undersized and `href="#"` equivalents
/// do not count. Seit #698 aus `a11y-rules` (`targets/size`,
/// `targets/size-enhanced`) über den DOMSnapshot der Seite.
#[tokio::test]
#[ignore]
async fn test_target_size_equivalent_link_exception() {
    let fixture = common::fixture_server::serve_html(common::detection_corpus::fixture_html(
        "target_size_equivalent",
    ));
    let (url, shutdown) = (fixture.url.clone(), fixture.shutdown.clone());

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let doc = auditmysite::accessibility::fetch_dom_document_with_layout(
        &page,
        &auditmysite::accessibility::AXTree::default(),
    )
    .await
    .expect("DOM capture failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    let rendered = doc.rendered().expect("document without layout");
    let report = a11y_rules::run_full(&rendered);
    let selectors = |rule: &str| -> Vec<String> {
        report
            .findings
            .iter()
            .filter(|f| f.rule_id == rule)
            .filter_map(|f| f.location.node.as_deref()?.parse::<u32>().ok())
            .filter_map(|i| doc.node_at(a11y_dom::NodeId(i)))
            .filter_map(|n| a11y_dom::Node::attr(n, "id").map(|id| format!("a#{id}")))
            .collect()
    };
    let minimum = selectors("targets/size");
    assert_eq!(
        minimum,
        [
            "a#hidden-only",
            "a#both-small",
            "a#no-eq",
            "a#page-fragment",
            "a#hash"
        ],
        "2.5.8 findings"
    );
    let enhanced = selectors("targets/size-enhanced");
    assert!(
        !enhanced.contains(&"a#eq-small".to_string())
            && !enhanced.contains(&"a#doc-fragment".to_string())
            && enhanced.contains(&"a#contact-lone".to_string()),
        "2.5.5 findings: {enhanced:?}"
    );
}

/// #766: a review the two viewport passes see differently keeps its viewport
/// tag through the merge. `#wide-small` is undersized only above 700 px,
/// `#always-small` in both. They sit side by side, so the spacing exception
/// of 2.5.8 does not apply.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn foundation_viewport_merge_tags_a_review_seen_in_one_viewport() {
    let fixture = common::fixture_server::serve_html(r#"<!doctype html><html lang=en><meta name=viewport content="width=device-width, initial-scale=1"><title>Target size fixture</title><style>
    a { display: inline-block; box-sizing: border-box; }
    #wide-small, #always-small { width: 10px; height: 10px; }
    #wide-small { width: 48px; height: 48px; }
    @media (min-width: 701px) { #wide-small { width: 10px; height: 10px; } }
    </style><main><h1>Target size fixture</h1><a id=wide-small href=/one aria-label="One"></a><a id=always-small href=/two aria-label="Two"></a></main></html>"#.into());
    let manager = ci_browser().await;
    let page = manager.new_page().await.unwrap();
    manager.navigate(&page, &fixture.url).await.unwrap();
    let (report, _) = audit_page(&page, &fixture.url, &default_config(), &manager)
        .await
        .unwrap();
    let results = &report.accessibility.wcag_results;
    let tags_of = |id: &str| -> Vec<String> {
        results
            .violations
            .iter()
            .chain(&results.warnings)
            .filter(|v| {
                v.rule_id.as_deref() == Some("targets/size")
                    && v.selector.as_deref().is_some_and(|s| s.contains(id))
            })
            .flat_map(|v| v.tags.clone())
            .collect()
    };
    assert_eq!(tags_of("always-small"), ["both-viewports"], "{results:#?}");
    assert_eq!(tags_of("wide-small"), ["desktop-only"], "{results:#?}");
    // Decision level (#766): the merged reviews reach the export with their
    // viewport, and — being reviews, not failures — leave the verdict at pass
    // without a reason, so the decision cannot drift from the merge.
    let normalized = auditmysite::audit::normalize(&report);
    let json: serde_json::Value = serde_json::from_str(
        &auditmysite::output::UnifiedReport::single(&normalized, &report)
            .to_json(false)
            .unwrap(),
    )
    .unwrap();
    let page_json = &json["pages"][0];
    let viewport_of = |id: &str| -> Vec<String> {
        page_json["accessibility_assessments"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| {
                a["rule_id"] == "targets/size"
                    && a["selector"].as_str().is_some_and(|s| s.contains(id))
            })
            .map(|a| a["viewport"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(
        viewport_of("always-small"),
        ["both-viewports"],
        "{page_json}"
    );
    assert_eq!(viewport_of("wide-small"), ["desktop-only"], "{page_json}");
    assert_eq!(page_json["decision"]["verdict"], "pass");
    assert_eq!(
        page_json["decision"]["reasons"].as_array().unwrap().len(),
        0
    );
    page.close().await.unwrap();
    fixture.stop();
}

/// Regression test for a batch-mode hang investigation: `wait_for_stable`
/// (called from `set_viewport` before every navigation, twice per audited
/// page) issued an `awaitPromise: true` `Runtime.evaluate` CDP command with
/// no timeout wrapper of its own — unlike its sibling `wait_for_page_stability`
/// in the same file, which already bounds the equivalent call. A live batch
/// run against real concurrent pages sharing one `BrowserManager` showed one
/// page's `wait_for_stable` call staying pending for ~30s (matching
/// chromiumoxide's internal command timeout) while sibling pages progressed
/// normally — silently eating into that page's overall per-audit timeout
/// budget under concurrency (`--url-file`/`--sitemap` batch mode with
/// concurrency >= 2). `wait_for_stable` now wraps its CDP call in
/// `tokio::time::timeout(duration_ms + 500ms, ..)`, matching the existing
/// pattern. This test asserts N concurrent `wait_for_stable` calls across
/// separate pages of the same browser complete well within that bound
/// instead of being allowed to silently run unbounded.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_concurrent_wait_for_stable_stays_within_its_timeout_budget() {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let manager = Arc::new(ci_browser().await);
    let duration_ms: u64 = 150;

    let mut tasks = Vec::new();
    for _ in 0..3 {
        let manager = Arc::clone(&manager);
        tasks.push(tokio::spawn(async move {
            let page = manager.new_page().await.expect("New page failed");
            let start = Instant::now();
            auditmysite::interaction::stability::wait_for_stable(&page, duration_ms)
                .await
                .expect("wait_for_stable failed");
            start.elapsed()
        }));
    }

    // Bounded generously above wait_for_stable's own `duration_ms + 500ms`
    // ceiling (650ms here), well under the ~30s worst case this regression
    // test guards against.
    let budget = Duration::from_millis(duration_ms + 500 + 4_000);
    // The outer bound is a hang guard for the whole task, and the task also
    // creates a page — which is not what this test measures. It used to carry
    // `budget`, so on a loaded machine the suite failed here with
    // "exceeded its bounded timeout" when page creation, not
    // `wait_for_stable`, had used up the time. Reproduced on the unchanged
    // code: 2 of 2 full `--ignored` runs. `elapsed` below is measured around
    // `wait_for_stable` alone and stays the real assertion.
    let hang_guard = Duration::from_secs(60);
    for task in tasks {
        let elapsed = tokio::time::timeout(hang_guard, task)
            .await
            .expect("wait_for_stable hung under concurrency")
            .expect("task panicked");
        assert!(
            elapsed < budget,
            "wait_for_stable took {elapsed:?}, expected well under {budget:?}"
        );
    }
}

// ── Video caption / transcript / keyboard-operability deepening ───────────
// (video-caption-checks plan): 1.2.1/1.2.2 track resolution, 1.2.8
// transcript-link enrichment, and native <video controls> keyboard
// operability via the tab-walk journey.

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_video_caption_track_resolving_is_a_confirmed_pass() {
    let (url, shutdown) = serve_fixture("video_captions_resolving.html");
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let findings = auditmysite::wcag::rules::check_video_caption_tracks_with_page(&page).await;

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    assert_eq!(
        findings.len(),
        1,
        "expected exactly one finding: {findings:?}"
    );
    assert_eq!(
        findings[0].kind,
        auditmysite::wcag::types::Outcome::Pass,
        "a resolving <track kind=\"captions\"> file should confirm a pass: {:?}",
        findings[0]
    );
    assert!(findings[0].message.contains("resolving"));
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_video_without_track_is_left_to_the_shared_rule() {
    let (url, shutdown) = serve_fixture("video_no_track.html");
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let findings = auditmysite::wcag::rules::check_video_caption_tracks_with_page(&page).await;

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    // A video without a caption track is media/video-captions-missing
    // (#1182); video-caption judges only track files and embeds.
    assert!(
        findings.is_empty(),
        "a video with no track element belongs to the shared rule, not video-caption: \
         {findings:?}"
    );
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_video_embed_iframe_gets_platform_specific_manual_review_message() {
    let (url, shutdown) = serve_fixture("video_embed_iframe.html");
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let findings = auditmysite::wcag::rules::check_video_caption_tracks_with_page(&page).await;

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    assert_eq!(
        findings.len(),
        1,
        "expected exactly one finding: {findings:?}"
    );
    assert_eq!(
        findings[0].kind,
        auditmysite::wcag::types::Outcome::Untested
    );
    assert!(
        findings[0].message.contains("embedded video player"),
        "a YouTube-style embed with no native <video> should get its own message: {:?}",
        findings[0]
    );
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_media_alternative_enriches_message_with_nearby_transcript_link() {
    let (url, shutdown) = serve_fixture("video_transcript_link.html");
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let findings = auditmysite::wcag::rules::check_media_alternative_with_page(&page).await;

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    assert_eq!(
        findings.len(),
        1,
        "expected exactly one finding: {findings:?}"
    );
    assert_eq!(
        findings[0].kind,
        auditmysite::wcag::types::Outcome::Untested,
        "presence of a transcript link is evidence, not a confirmed pass: {:?}",
        findings[0]
    );
    assert!(
        findings[0].message.contains("Read the full transcript"),
        "expected the found transcript link text in the message: {:?}",
        findings[0]
    );
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_media_alternative_default_message_without_transcript_link() {
    let (url, shutdown) = serve_fixture("video_no_track.html");
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let findings = auditmysite::wcag::rules::check_media_alternative_with_page(&page).await;

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    assert_eq!(
        findings.len(),
        1,
        "expected exactly one finding: {findings:?}"
    );
    assert!(findings[0]
        .message
        .contains("Verify that a full text alternative"));
}

/// Runs the tab walk on a fixture after focus was left on its last control,
/// as earlier audit steps do, and returns the trace results and the
/// messages of the tab-order findings.
async fn tab_walk_order_on(fixture: &str) -> (Vec<Option<String>>, Vec<String>) {
    let (url, shutdown) = serve_fixture(fixture);
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");
    page.evaluate("(() => { const b = document.querySelector('button'); b.focus(); b.blur(); })()")
        .await
        .expect("moving the focus starting point failed");

    let record = auditmysite::a11y_journey::tab_walk::record(&page, 20)
        .await
        .expect("tab walk failed");
    let findings =
        auditmysite::a11y_journey::evaluate::tab_walk_order(&record.trace, &record.dom_order);
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
    let results = record
        .trace
        .steps
        .iter()
        .map(|s| s.result.clone())
        .collect();
    (results, findings.into_iter().map(|f| f.message).collect())
}

/// #1316: the walk starts at the document start even when earlier steps left
/// the focus starting point at the end, and the browser's wrap-around from
/// the last control back to the skip link is no backward jump.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_tab_walk_wrap_around_is_not_a_backward_jump() {
    let (results, findings) = tab_walk_order_on("tab_order_wrap.html").await;
    assert_eq!(
        results.last().cloned().flatten().as_deref(),
        Some(auditmysite::a11y_journey::tab_walk::TAB_SEQUENCE_WRAPPED),
        "the walk ends at the wrap-around: {results:?}"
    );
    assert!(
        !results.iter().any(|r| r.as_deref() == Some("focus_stuck")),
        "the walk starts at the document start: {results:?}"
    );
    assert!(findings.is_empty(), "{findings:?}");
}

/// Links of identical cards nested deeper than six levels below the element
/// that tells them apart get distinct paths, so a later card link is not
/// mistaken for the first one and reported as a backward jump.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_tab_walk_identical_deep_cards_are_no_backward_jump() {
    let (results, findings) = tab_walk_order_on("tab_order_deep_cards.html").await;
    assert_eq!(
        results.last().cloned().flatten().as_deref(),
        Some(auditmysite::a11y_journey::tab_walk::TAB_SEQUENCE_WRAPPED),
        "the walk ends at the wrap-around: {results:?}"
    );
    assert!(findings.is_empty(), "{findings:?}");
}

/// A script that sends focus back to the skip link before the tab sequence
/// reached its end is a backward jump, named with the element before it.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_tab_walk_scripted_jump_to_first_element_is_flagged() {
    let (_, findings) = tab_walk_order_on("tab_order_scripted_jump.html").await;
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert!(
        findings[0].contains("#b \u{2192} html > body > a"),
        "{}",
        findings[0]
    );
}

#[tokio::test]
#[ignore = "needs Chrome"]
async fn test_video_controls_missing_name_flagged_during_tab_walk() {
    let (url, shutdown) = serve_fixture("video_controls_keyboard.html");
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let record = auditmysite::a11y_journey::tab_walk::record(&page, 5)
        .await
        .expect("tab walk failed");
    let findings = auditmysite::a11y_journey::evaluate::tab_walk(&record.trace, &record.snapshots);

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    let media_finding = findings
        .iter()
        .find(|f| f.category == "MediaControls")
        .unwrap_or_else(|| {
            panic!(
                "expected a MediaControls finding for the nameless <video controls>: {findings:?}"
            )
        });
    assert_eq!(
        media_finding.kind,
        auditmysite::audit::normalized::InteractiveFindingKind::MediaControlsMissingName
    );
}

/// Eine Live-Region, die von Anfang an leer im Markup steht, wird gefüllt und
/// kurz darauf wieder geleert — der Normalfall bei Formularfehlern, und der
/// Fall, an dem die vorherige Prüfung scheiterte.
///
/// Sie fragte `live_after && !live_before`: *existiert* jetzt eine Region, die
/// vorher nicht existierte. Bei der empfohlenen Umsetzung — Container leer im
/// Markup, damit Screenreader ihn beim Aufbau des Baums registrieren — ist die
/// Antwort immer „nein". Ergebnis war ein `FormErrorInvalidWithoutLiveRegion`
/// mit Severity High auf einer Seite, die alles richtig macht.
///
/// Gemessen wird jetzt über `interaction::live_regions`: beobachtet, **dass**
/// die Region Inhalt bekommen hat. Der Test pinnt beides — die Beobachtung
/// greift, und der Fehlalarm bleibt aus.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn transiente_live_region_wird_beobachtet_und_erzeugt_keinen_fehlalarm() {
    use auditmysite::audit::normalized::InteractiveFindingKind;
    use auditmysite::patterns::{JourneyCandidate, JourneyKind, PatternKind};

    let (url, shutdown) = serve_fixture("live_region_transient_error.html");
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let tree = auditmysite::accessibility::extract_ax_tree(&page)
        .await
        .expect("AXTree extraction failed");
    let submit = tree
        .iter()
        .find(|n| {
            n.role.as_deref() == Some("button")
                && n.name
                    .as_deref()
                    .is_some_and(|name| name.contains("Absenden"))
        })
        .and_then(|n| n.backend_dom_node_id)
        .expect("Absenden-Button im AXTree");

    let candidate = JourneyCandidate {
        pattern_kind: PatternKind::Form,
        trigger_backend_id: Some(submit),
        controlled_backend_id: None,
        confidence: 0.9,
        required_journey: JourneyKind::FormErrorSubmit,
    };

    let (trace, findings) = auditmysite::a11y_journey::form_error::test(&page, &candidate, 0)
        .await
        .expect("form_error journey failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    let state = trace
        .steps
        .iter()
        .find(|s| s.action == "check_error_state")
        .and_then(|s| s.result.clone())
        .unwrap_or_default();
    assert!(
        state.contains("announced:true"),
        "die gefüllte Live-Region muss beobachtet werden, Trace: {state:?}"
    );
    assert!(
        state.contains("assertive:true"),
        "role=\"alert\" ist assertive, Trace: {state:?}"
    );
    assert!(
        !findings
            .iter()
            .any(|f| f.kind == InteractiveFindingKind::FormErrorInvalidWithoutLiveRegion),
        "eine korrekt angekündigte Meldung darf keinen Befund erzeugen: {findings:?}"
    );
}

/// Ein korrekt umgesetztes Menü darf keinen Befund erzeugen.
///
/// Das Muster kam im Seitenkorpus **nicht vor** — und das hatte einen Grund:
/// `patterns::disclosure_menu` fragte die CDP-Eigenschaft als `"haspopup"` ab,
/// sie heißt `hasPopup`. Über 171 gelaufene Seiten lief deshalb keine einzige
/// Menü-Journey. Dieser Test hält beides fest: dass der Kandidat entsteht und
/// dass ein korrektes Menü still bleibt.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn korrektes_menue_erzeugt_keine_befunde() {
    use auditmysite::patterns::{JourneyCandidate, JourneyKind, PatternKind};

    let (url, shutdown) = serve_fixture("dialog_and_menu_journeys.html");
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let tree = auditmysite::accessibility::extract_ax_tree(&page)
        .await
        .expect("AXTree extraction failed");
    let trigger = tree
        .iter()
        .find(|n| {
            n.role.as_deref() == Some("button")
                && n.name.as_deref().is_some_and(|name| name.contains("Menue"))
        })
        .expect("Menue-Button im AXTree");
    assert_eq!(
        trigger.haspopup(),
        Some("menu"),
        "die CDP-Eigenschaft heißt hasPopup, nicht haspopup"
    );

    let candidate = JourneyCandidate {
        pattern_kind: PatternKind::Menu,
        trigger_backend_id: trigger.backend_dom_node_id,
        controlled_backend_id: None,
        confidence: 0.8,
        required_journey: JourneyKind::MenuOpen,
    };
    let (trace, findings) = auditmysite::a11y_journey::menu_journey::test(&page, &candidate, 0)
        .await
        .expect("menu journey failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    let step = |action: &str| {
        trace
            .steps
            .iter()
            .find(|s| s.action == action)
            .and_then(|s| s.result.clone())
            .unwrap_or_default()
    };
    assert_eq!(
        step("check_menu_open"),
        "menu_open",
        "Zustandswechsel am Auslöser plus sichtbar gewordenes Menü: {trace:?}"
    );
    assert_eq!(
        step("check_focus_in_menu"),
        "focus_in_menu",
        "der Fokus wandert auf den ersten Eintrag: {trace:?}"
    );
    assert_eq!(step("check_menu_closed"), "menu_closed", "{trace:?}");
    assert!(
        findings.is_empty(),
        "ein korrektes Menü darf nichts melden: {findings:?}"
    );
}

/// Ein korrekt umgesetzter modaler Dialog darf keinen Befund erzeugen.
///
/// Auch dieses Muster kam im Korpus nicht vor, aus zwei Gründen: derselbe
/// `hasPopup`-Fehler, und `patterns::modal_dialog` stieg aus, wenn beim Laden
/// kein Dialog im Baum stand — bei einem geschlossenen `<dialog>` also immer.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn korrekter_modaler_dialog_erzeugt_keine_befunde() {
    use auditmysite::patterns::{JourneyCandidate, JourneyKind, PatternKind};

    let (url, shutdown) = serve_fixture("dialog_and_menu_journeys.html");
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let tree = auditmysite::accessibility::extract_ax_tree(&page)
        .await
        .expect("AXTree extraction failed");

    // Der geschlossene <dialog> steht nicht im Baum — der Auslöser muss
    // trotzdem zum Kandidaten werden.
    assert!(
        !tree
            .iter()
            .any(|n| matches!(n.role.as_deref(), Some("dialog") | Some("alertdialog"))),
        "ein geschlossener <dialog> ist nicht gerendert"
    );
    let analysis = auditmysite::patterns::analyze(&tree);
    assert!(
        analysis
            .journey_candidates
            .iter()
            .any(|c| c.required_journey == JourneyKind::ModalOpen),
        "der Auslöser mit aria-haspopup=\"dialog\" muss angeboten werden: {:?}",
        analysis.journey_candidates
    );

    let trigger = tree
        .iter()
        .find(|n| {
            n.role.as_deref() == Some("button")
                && n.name
                    .as_deref()
                    .is_some_and(|name| name.contains("Hinweis"))
        })
        .and_then(|n| n.backend_dom_node_id)
        .expect("Dialog-Button im AXTree");

    let candidate = JourneyCandidate {
        pattern_kind: PatternKind::Modal,
        trigger_backend_id: Some(trigger),
        controlled_backend_id: None,
        confidence: 0.85,
        required_journey: JourneyKind::ModalOpen,
    };
    let (trace, findings) = auditmysite::a11y_journey::modal_journey::test(&page, &candidate, 0)
        .await
        .expect("modal journey failed");

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    let step = |action: &str| {
        trace
            .steps
            .iter()
            .find(|s| s.action == action)
            .and_then(|s| s.result.clone())
            .unwrap_or_default()
    };
    assert_eq!(step("check_dialog_opened"), "dialog_opened", "{trace:?}");
    assert_eq!(
        step("check_dialog_modal"),
        "modal",
        "showModal() setzt `modal` im Accessibility-Tree: {trace:?}"
    );
    assert_eq!(
        step("check_focus_in_dialog"),
        "focus_inside_dialog",
        "der Browser verlegt den Fokus in den modalen Dialog: {trace:?}"
    );
    assert!(
        findings.is_empty(),
        "ein korrekter modaler Dialog darf nichts melden: {findings:?}"
    );
}

/// Runs one journey on a fresh load of `fixture`, started from the control
/// whose name is `trigger`.
async fn run_named_journey(
    manager: &BrowserManager,
    url: &str,
    trigger: &str,
    kind: auditmysite::patterns::JourneyKind,
) -> (
    auditmysite::audit::normalized::JourneyTrace,
    Vec<auditmysite::audit::normalized::InteractiveFindingKind>,
) {
    use auditmysite::a11y_journey::{form_error, modal_journey, tabs_journey};
    use auditmysite::patterns::{JourneyCandidate, JourneyKind, PatternKind};

    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, url)
        .await
        .expect("Navigation failed");
    let tree = auditmysite::accessibility::extract_ax_tree(&page)
        .await
        .expect("AXTree extraction failed");
    let candidate = JourneyCandidate {
        pattern_kind: PatternKind::Modal,
        trigger_backend_id: Some(
            tree.iter()
                .find(|n| {
                    matches!(n.role.as_deref(), Some("button" | "tab"))
                        && n.name.as_deref() == Some(trigger)
                })
                .and_then(|n| n.backend_dom_node_id)
                .unwrap_or_else(|| panic!("no control named {trigger:?}")),
        ),
        controlled_backend_id: None,
        confidence: 0.9,
        required_journey: kind,
    };
    let (trace, findings) = match kind {
        JourneyKind::ModalOpen => modal_journey::test(&page, &candidate, 0).await,
        JourneyKind::TabsNavigate => tabs_journey::test(&page, &candidate, 0).await,
        JourneyKind::FormErrorSubmit => form_error::test(&page, &candidate, 0).await,
        other => panic!("{other:?} is not driven here"),
    }
    .expect("journey failed");
    page.close().await.ok();
    (trace, findings.into_iter().map(|f| f.kind).collect())
}

/// Runs every case and reports all deviations at once.
async fn assert_journey_findings(
    fixture: &str,
    kind: auditmysite::patterns::JourneyKind,
    cases: &[(
        &str,
        &[auditmysite::audit::normalized::InteractiveFindingKind],
    )],
) {
    let (url, shutdown) = serve_fixture(fixture);
    let manager = ci_browser().await;
    let mut wrong = Vec::new();
    for (trigger, expected) in cases {
        let (trace, found) = run_named_journey(&manager, &url, trigger, kind).await;
        if found != *expected {
            wrong.push(format!(
                "{trigger}: expected {expected:?}, found {found:?}\n{trace:#?}"
            ));
        }
    }
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// WCAG 2.1.2 is about focus that cannot leave by keyboard. A non-modal dialog
/// is a trap only when neither Tab, Shift+Tab nor Escape leads out; the APG
/// lets it contain its tab sequence. A modal dialog has to hold the focus.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn dialog_journey_reports_a_trap_only_when_focus_cannot_leave() {
    use auditmysite::audit::normalized::InteractiveFindingKind::{
        FocusTrapBackgroundNotHidden, FocusTrapEscapeNotClosing, FocusTrapEscaped,
    };
    assert_journey_findings(
        "dialog_focus_containment.html",
        auditmysite::patterns::JourneyKind::ModalOpen,
        &[
            ("Open free", &[]),
            ("Open contained", &[]),
            ("Open one-way", &[]),
            ("Open date", &[]),
            ("Open last", &[]),
            (
                "Open trap",
                &[FocusTrapEscapeNotClosing, FocusTrapBackgroundNotHidden],
            ),
            (
                "Open single",
                &[FocusTrapEscapeNotClosing, FocusTrapBackgroundNotHidden],
            ),
            ("Open stuck", &[FocusTrapEscapeNotClosing]),
            ("Open leaky", &[FocusTrapEscaped]),
        ],
    )
    .await;
}

/// The APG tab pattern: ArrowRight/ArrowLeft in a horizontal list,
/// ArrowDown/ArrowUp in one with `aria-orientation="vertical"`.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn tabs_journey_presses_the_key_of_the_declared_orientation() {
    use auditmysite::audit::normalized::InteractiveFindingKind::TabsSelectionNotMoved;
    assert_journey_findings(
        "tablist_orientation.html",
        auditmysite::patterns::JourneyKind::TabsNavigate,
        &[
            ("Vertical one", &[]),
            ("Horizontal one", &[]),
            ("Dead one", &[TabsSelectionNotMoved]),
            ("Wrong one", &[TabsSelectionNotMoved]),
            ("Undeclared one", &[TabsSelectionNotMoved]),
        ],
    )
    .await;
}

/// The browser's own validation message names the error and moves the focus to
/// the field. A form is silent when that message is off, suppressed or cannot
/// be shown, and the page says nothing itself.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn form_error_journey_accepts_the_browsers_own_message() {
    use auditmysite::audit::normalized::InteractiveFindingKind::FormErrorSilentFailure;
    assert_journey_findings(
        "native_form_validation.html",
        auditmysite::patterns::JourneyKind::FormErrorSubmit,
        &[
            ("Send native", &[]),
            ("Send report", &[]),
            ("Send marked", &[]),
            ("Send silent", &[FormErrorSilentFailure]),
            ("Send checked", &[FormErrorSilentFailure]),
            ("Send suppressed", &[FormErrorSilentFailure]),
            ("Send hidden", &[FormErrorSilentFailure]),
        ],
    )
    .await;
}

/// Die Skip-Link-Journey prüft, ob der Fokus am Sprungziel ankommt — nicht nur,
/// ob er `body` verlassen hat.
///
/// Die vorherige Prüfung meldete ein nicht fokussierbares `<main>` als Fehler,
/// obwohl der Browser den Startpunkt der Tab-Navigation versetzt und der
/// nächste Tab im Inhalt landet; und sie ließ einen Fokus durchgehen, der
/// irgendwohin sprang, nur nicht zum Ziel.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn skip_link_journey_prueft_das_sprungziel() {
    use auditmysite::audit::normalized::InteractiveFindingKind;
    use auditmysite::patterns::{JourneyCandidate, JourneyKind, PatternKind};

    let cases = [
        ("skip_link_focusable_target.html", "focus_on_target", false),
        (
            "skip_link_non_focusable_target.html",
            "tab_reaches_target",
            false,
        ),
        ("skip_link_missing_target.html", "target_missing", true),
        (
            "skip_link_focus_before_target.html",
            "focus_before_target",
            true,
        ),
        ("skip_link_no_fragment_inert.html", "focus_not_moved", true),
    ];

    let manager = ci_browser().await;
    for (fixture, expected_result, expect_finding) in cases {
        let (url, shutdown) = serve_fixture(fixture);
        let page = manager.new_page().await.expect("New page failed");
        manager
            .navigate(&page, &url)
            .await
            .expect("Navigation failed");

        let tree = auditmysite::accessibility::extract_ax_tree(&page)
            .await
            .expect("AXTree extraction failed");
        let link = tree
            .iter()
            .find(|n| {
                n.role.as_deref() == Some("link")
                    && n.name.as_deref() == Some("Zum Inhalt springen")
            })
            .and_then(|n| n.backend_dom_node_id)
            .expect("Skip-Link im AXTree");

        let candidate = JourneyCandidate {
            pattern_kind: PatternKind::SkipLink,
            trigger_backend_id: Some(link),
            controlled_backend_id: None,
            confidence: 0.9,
            required_journey: JourneyKind::SkipLinkActivate,
        };
        let (trace, findings) = auditmysite::a11y_journey::skip_link::test(&page, &candidate, 0)
            .await
            .expect("skip_link journey failed");
        shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

        let result = trace
            .steps
            .iter()
            .rev()
            .find(|s| s.action.starts_with("check_focus"))
            .and_then(|s| s.result.clone());
        assert_eq!(
            result.as_deref(),
            Some(expected_result),
            "{fixture}: {trace:?}"
        );
        let has_finding = findings
            .iter()
            .any(|f| f.kind == InteractiveFindingKind::SkipLinkFocusNotMoved);
        assert_eq!(has_finding, expect_finding, "{fixture}: {findings:?}");
    }
}

/// Natives `<details>`/`<summary>` erreicht die Disclosure-Journey — genau
/// einmal je Auslöser, mit dem umgebenden `<details>` als gesteuertem Bereich.
///
/// Früher bot `patterns::disclosure_menu` nur Elemente mit
/// `aria-expanded` an. Danach bekam ein `<summary>` zwei Kandidaten — einen aus
/// `disclosure_menu`, einen aus `accordion` —, und die Journey lief zweimal.
/// `<details name>` trägt die Rolle `DisclosureTriangleGrouped`, die weder der
/// Bereichsbestimmung noch dem Akkordeon bekannt war.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn natives_details_erreicht_die_disclosure_journey() {
    use auditmysite::patterns::JourneyKind;

    let (url, shutdown) = serve_fixture("details_disclosure.html");
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &url)
        .await
        .expect("Navigation failed");

    let tree = auditmysite::accessibility::extract_ax_tree(&page)
        .await
        .expect("AXTree extraction failed");
    let summaries: Vec<(String, i64)> = tree
        .iter()
        .filter(|n| {
            matches!(
                n.role.as_deref(),
                Some("DisclosureTriangle") | Some("DisclosureTriangleGrouped")
            )
        })
        .map(|n| {
            (
                n.role.clone().unwrap_or_default(),
                n.backend_dom_node_id.expect("summary mit Backend-ID"),
            )
        })
        .collect();
    assert_eq!(summaries.len(), 3, "drei <summary> im Baum: {summaries:?}");
    assert!(
        summaries
            .iter()
            .any(|(role, _)| role == "DisclosureTriangleGrouped"),
        "<details name> trägt die Gruppenrolle: {summaries:?}"
    );

    let analysis = auditmysite::patterns::analyze(&tree);
    assert!(
        analysis
            .recognized
            .iter()
            .filter(|r| r.pattern == "Accordion")
            .all(|r| r.message.contains(" 0 non-button triggers")),
        "ein natives <summary> ist kein falscher Auslöser: {:?}",
        analysis.recognized
    );

    for (role, summary) in summaries {
        let candidates: Vec<_> = analysis
            .journey_candidates
            .iter()
            .filter(|c| c.trigger_backend_id == Some(summary))
            .collect();
        assert_eq!(
            candidates.len(),
            1,
            "{role}: genau ein Kandidat je Auslöser: {candidates:?}"
        );
        let candidate = candidates[0];
        assert_eq!(candidate.required_journey, JourneyKind::DisclosureToggle);
        assert!((candidate.confidence - 0.9).abs() < f32::EPSILON);

        let (trace, findings) =
            auditmysite::a11y_journey::disclosure_journey::test(&page, candidate, 0)
                .await
                .expect("disclosure journey failed");

        let step = |action: &str| {
            trace
                .steps
                .iter()
                .find(|s| s.action == action)
                .and_then(|s| s.result.clone())
                .unwrap_or_default()
        };
        assert_eq!(step("initial_state"), "collapsed", "{role}: {trace:?}");
        assert_eq!(step("controlled_region"), "scoped", "{role}: {trace:?}");
        assert_eq!(
            step("check_expanded"),
            "diff:state+content",
            "{role}: {trace:?}"
        );
        assert_eq!(
            step("check_collapsed"),
            "diff:state+content",
            "{role}: {trace:?}"
        );
        assert!(
            findings.is_empty(),
            "{role}: ein natives <details> darf nichts melden: {findings:?}"
        );
    }

    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// What Chrome's tree says about a disclosure: the content of `<details>` sits in
/// its own slot next to the `<summary>` (#1402), and a modal dialog takes its
/// trigger out of the tree (#1411).
#[tokio::test]
#[ignore = "needs Chrome"]
async fn disclosure_journey_reads_details_slots_and_modal_dialogs() {
    let nav = "<nav aria-label='Main'><a href='/a/'>Regions</a> <a href='/b/'>Places</a></nav>";
    let opener = "<button type='button' id='open' aria-expanded='false'>Search</button>";
    let script = |open: &str| {
        format!("<script>document.getElementById('open').onclick = e => {{ {open} }}</script>")
    };
    let without_content = Some("StateTransition");
    let cases = [
        (
            format!("<details><summary style='list-style:none'>Menu</summary>{nav}</details>"),
            "diff:state+content",
            None,
        ),
        (
            format!("<details><summary>Menu</summary>{nav}</details>"),
            "diff:state+content",
            None,
        ),
        (
            "<details><summary>Menu</summary></details>".to_string(),
            "diff:state_only",
            without_content,
        ),
        (
            "<details><summary style='list-style:none'>Menu</summary></details>".to_string(),
            "diff:state_only",
            without_content,
        ),
        (
            format!(
                "{opener}<dialog id='d' aria-label='Search'><button>Close</button></dialog>{}",
                script("d.showModal(); e.target.setAttribute('aria-expanded', 'true')")
            ),
            "diff:modal_dialog_opened",
            None,
        ),
        (
            format!(
                "{opener}<div id='d' hidden><p>Results</p></div>{}",
                script("d.hidden = false")
            ),
            "diff:content_only",
            Some("StateTransition"),
        ),
        (
            format!("{opener}{}", script("e.target.remove()")),
            "diff:trigger_not_in_tree",
            None,
        ),
    ];
    let manager = ci_browser().await;
    for (body, expected, finding) in cases {
        let fixture = common::fixture_server::serve_html(format!(
            "<!doctype html><html lang='en'><head><meta charset='utf-8'><title>Disclosure</title>\
             </head><body><main><h1>Disclosure</h1>{body}</main></body></html>"
        ));
        let page = manager.new_page().await.unwrap();
        manager.navigate(&page, &fixture.url).await.unwrap();
        let tree = auditmysite::accessibility::extract_ax_tree(&page)
            .await
            .unwrap();
        let analysis = auditmysite::patterns::analyze(&tree);
        let candidate = analysis
            .journey_candidates
            .iter()
            .find(|c| c.required_journey == auditmysite::patterns::JourneyKind::DisclosureToggle)
            .unwrap_or_else(|| panic!("no candidate: {body}"));
        let (trace, findings) =
            auditmysite::a11y_journey::disclosure_journey::test(&page, candidate, 0)
                .await
                .unwrap();
        let result = trace
            .steps
            .iter()
            .find(|s| s.action == "check_expanded")
            .and_then(|s| s.result.as_deref());
        assert_eq!(result, Some(expected), "{body}: {trace:?}");
        assert_eq!(
            findings.first().map(|f| f.category.as_str()),
            finding,
            "{body}: {findings:?}"
        );
        page.close().await.unwrap();
        fixture.stop();
    }
}

/// Batch pages run side by side in one browser. Each must be visible and
/// focused like a single-URL run, or requestAnimationFrame never fires and
/// focus-based checks measure something else.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn parallel_pages_are_visible_and_focused() {
    use chromiumoxide::cdp::js_protocol::runtime::EvaluateParams;

    // Parallel batch pages get focus emulation (see `BatchConfig`).
    let manager = BrowserManager::with_options(BrowserOptions {
        no_sandbox: std::env::var("CI").is_ok(),
        focus_emulation: true,
        ..Default::default()
    })
    .await
    .expect("Browser launch failed");
    let mut pages = Vec::new();
    for _ in 0..3 {
        pages.push(manager.new_page().await.expect("New page failed"));
    }
    for (i, page) in pages.iter().enumerate() {
        let visible: String = page
            .evaluate("document.visibilityState")
            .await
            .expect("evaluate")
            .into_value()
            .expect("string");
        let focused: bool = page
            .evaluate("document.hasFocus()")
            .await
            .expect("evaluate")
            .into_value()
            .expect("bool");
        let raf = EvaluateParams::builder()
            .expression("new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))")
            .await_promise(true)
            .build()
            .expect("params");
        let frames =
            tokio::time::timeout(std::time::Duration::from_secs(2), page.execute(raf)).await;
        assert_eq!(visible, "visible", "page {i}");
        assert!(focused, "page {i} has no focus");
        assert!(matches!(frames, Ok(Ok(_))), "page {i}: no animation frame");
    }
}

/// #651: a page that gets no browser page in time is retried one at a time
/// after the parallel phase instead of vanishing from the batch. One pool
/// slot, two parallel workers and a 1 s pool wait make the second page time
/// out on the pool for certain — the capacity shortfall heavy WebGL pages
/// caused in production.
///
/// Runs on an 8 MiB thread like the CLI's main thread: in a debug build the
/// batch future overflows the test harness's 2 MiB thread stack.
#[test]
#[ignore]
fn batch_retries_pool_timeouts_serially() {
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime")
                .block_on(batch_retries_pool_timeouts_serially_body())
        })
        .expect("test thread")
        .join()
        .expect("test body panicked");
}

async fn batch_retries_pool_timeouts_serially_body() {
    use auditmysite::{run_concurrent_batch, Args, BatchConfig};
    use clap::Parser;

    let (url, shutdown) = serve_fixture("perfect.html");
    let urls: Vec<String> = ["a", "b", "c"]
        .iter()
        .map(|path| format!("{url}/{path}"))
        .collect();

    let args = Args::parse_from(["auditmysite", "--url-file", "unused.txt", "-c", "2"]);
    let mut config = BatchConfig::from(&args);
    config.pool_config.max_pages = 1;
    config.pool_config.acquire_timeout_secs = 1;
    config.pool_config.browser_options.no_sandbox = std::env::var("CI").is_ok();
    config.pipeline.persist_artifacts = false;

    let progress_calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let progress: auditmysite::audit::ProgressCallback = {
        let calls = Arc::clone(&progress_calls);
        Arc::new(move |current, total, url: &str, error: Option<&str>| {
            calls.lock().unwrap().push((
                current,
                total,
                url.to_string(),
                error.map(str::to_string),
            ));
        })
    };

    let batch = run_concurrent_batch(urls.clone(), &config, Some(progress))
        .await
        .expect("batch runs");
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    assert!(batch.errors.is_empty(), "errors: {:?}", batch.errors);
    let audited: Vec<&str> = batch.reports.iter().map(|r| r.url.as_str()).collect();
    assert_eq!(audited, urls.iter().map(String::as_str).collect::<Vec<_>>());

    // Every page is reported exactly once and as a success: a deferred page
    // is not announced as failed before its serial retry.
    let calls = progress_calls.lock().unwrap();
    assert_eq!(calls.len(), 3, "progress: {calls:?}");
    assert!(calls
        .iter()
        .all(|(_, total, _, error)| *total == 3 && error.is_none()));
    assert_eq!(
        calls
            .iter()
            .map(|(current, ..)| *current)
            .collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
}

/// #788: requested extra checks run in batch mode too — each requested check
/// is in the scope and has a recorded subcheck run, never a silent no-op.
#[test]
#[ignore]
fn batch_runs_requested_ssr_gap_check() {
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime")
                .block_on(batch_runs_requested_ssr_gap_check_body())
        })
        .expect("test thread")
        .join()
        .expect("test body panicked");
}

async fn batch_runs_requested_ssr_gap_check_body() {
    use auditmysite::{run_concurrent_batch, Args, BatchConfig};
    use clap::Parser;

    let (url, shutdown) = serve_fixture("perfect.html");
    let args = Args::parse_from([
        "auditmysite",
        "--url-file",
        "unused.txt",
        "--modules",
        "seo",
        "--experimental",
        "content-visibility",
        "--check-ssr-content",
    ]);
    let mut config = BatchConfig::from(&args);
    config.pool_config.browser_options.no_sandbox = std::env::var("CI").is_ok();
    config.pipeline.persist_artifacts = false;

    let batch = run_concurrent_batch(vec![format!("{url}/a")], &config, None)
        .await
        .expect("batch runs");
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    assert!(batch.errors.is_empty(), "errors: {:?}", batch.errors);
    let execution = &batch.reports[0].accessibility.execution;
    assert_eq!(
        execution.scope.requested_subchecks,
        vec!["content_visibility.ssr_gap".to_string()]
    );
    let run = execution
        .module_runs
        .iter()
        .find(|run| run.module == "content_visibility")
        .expect("content_visibility run");
    assert!(
        run.subchecks
            .iter()
            .any(|s| s.subcheck == "content_visibility.ssr_gap"),
        "subchecks: {:?}",
        run.subchecks
    );
}

/// #788: a requested third-party isolation pass in batch mode leaves a
/// recorded outcome even when it cannot measure anything (the fixture has no
/// third-party origins), and the page's scope carries it with the measurement
/// profile — one contract for single and batch.
#[test]
#[ignore]
fn batch_records_requested_isolation_outcome() {
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime")
                .block_on(batch_records_requested_isolation_outcome_body())
        })
        .expect("test thread")
        .join()
        .expect("test body panicked");
}

async fn batch_records_requested_isolation_outcome_body() {
    use auditmysite::{run_concurrent_batch, Args, BatchConfig};
    use clap::Parser;

    let (url, shutdown) = serve_fixture("perfect.html");
    let args = Args::parse_from([
        "auditmysite",
        "--url-file",
        "unused.txt",
        "--modules",
        "performance",
        "--isolate-third-party-impact",
    ]);
    let mut config = BatchConfig::from(&args);
    config.pool_config.browser_options.no_sandbox = std::env::var("CI").is_ok();
    config.pipeline.persist_artifacts = false;

    let batch = run_concurrent_batch(vec![format!("{url}/a")], &config, None)
        .await
        .expect("batch runs");
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    assert!(batch.errors.is_empty(), "errors: {:?}", batch.errors);
    let execution = &batch.reports[0].accessibility.execution;
    assert_eq!(
        execution.scope.requested_subchecks,
        vec!["performance.third_party_isolation".to_string()]
    );
    assert!(execution.scope.measurement_profile.version > 0);
    let run = execution
        .module_runs
        .iter()
        .find(|run| run.module == "performance")
        .expect("performance run");
    let sub = run
        .subchecks
        .iter()
        .find(|s| s.subcheck == "performance.third_party_isolation")
        .unwrap_or_else(|| panic!("no isolation outcome: {:?}", run.subchecks));
    assert!(
        sub.reason_code.is_some() || sub.state.is_some(),
        "outcome without state or reason: {sub:?}"
    );
}

/// Runs the real binary on one page and returns its exit code and the
/// verdict the JSON export names.
fn run_cli_for_exit_code(html: &str) -> (i32, String) {
    let fixture = common::fixture_server::serve_html(html.to_string());
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("report.json");
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_auditmysite"));
    command
        .current_dir(dir.path())
        .arg(&fixture.url)
        .args(["--format", "json", "-o"])
        .arg(&out)
        .args(["--interactive", "off", "-q", "--progress", "never"])
        .args(["--timeout", "15"]);
    if std::env::var("CI").is_ok() {
        command.arg("--no-sandbox");
    }
    let output = command.output().expect("binary runs");
    fixture.stop();
    let code = output.status.code().expect("exit code");
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&out).unwrap_or_else(|e| {
            panic!(
                "report missing ({e}); exit {code}; stderr: {}",
                String::from_utf8_lossy(&output.stderr)
            )
        }))
        .unwrap();
    let verdict = json["pages"][0]["decision"]["verdict"]
        .as_str()
        .unwrap_or_else(|| panic!("no verdict in {}", json["pages"][0]["decision"]))
        .to_string();
    (code, verdict)
}

/// #781: the process exit code is the exported verdict, through `main` —
/// not only `Verdict::exit_code()` in isolation. A page with a critical
/// barrier fails (2); every report's exit code equals its own verdict.
#[test]
#[ignore = "needs Chrome"]
fn exit_code_of_the_process_is_the_exported_verdict() {
    let broken = "<!doctype html><html lang=en><title>Broken</title><main><h1>Broken</h1><button></button></main></html>";
    let clean = "<!doctype html><html lang=en><meta name=viewport content=\"width=device-width, initial-scale=1\"><title>Clean page</title><a href=\"#main\">Skip to content</a><header><nav aria-label=Main><a href=/>Home</a></nav></header><main id=main><h1>Clean page</h1><p>Plain text.</p></main><footer><p>Footer</p></footer></html>";
    let expected = |verdict: &str| match verdict {
        "pass" => 0,
        "warn" => 1,
        "fail" => 2,
        other => panic!("unknown verdict {other}"),
    };
    let (code, verdict) = run_cli_for_exit_code(broken);
    assert_eq!(verdict, "fail");
    assert_eq!(code, 2);
    let (code, verdict) = run_cli_for_exit_code(clean);
    assert_eq!(code, expected(&verdict), "verdict {verdict}");
}

/// A small `--url-file` run in technician mode, through the real
/// binary. The path filter drops one URL before the run; an unreachable URL
/// is a `failed` index entry without a file; every audited page gets a JSON
/// report and its findings in `findings.jsonl`; no screen-reader sidecar;
/// the per-page scope says which modules ran.
#[test]
#[ignore = "needs Chrome"]
fn technician_mode_url_file_run_writes_index_and_findings() {
    let (base, shutdown) = serve_fixture("many_violations.html");
    let dir = tempfile::tempdir().unwrap();
    let url_file = dir.path().join("urls.txt");
    let out = dir.path().join("tech");
    // Port 9 (discard) on loopback refuses the connection.
    let down = "http://127.0.0.1:9/down".to_string();
    std::fs::write(
        &url_file,
        format!("{base}/a\n{base}/skip/me\n{base}/b/\n{down}\n"),
    )
    .unwrap();

    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_auditmysite"));
    command
        .current_dir(dir.path())
        .arg("--url-file")
        .arg(&url_file)
        .args([
            "--per-page-reports",
            "-f",
            "json",
            "--modules",
            "seo,html-conform",
        ])
        .arg("--exclude-path")
        .arg("/skip/**")
        .arg("-o")
        .arg(&out)
        .args([
            "--interactive",
            "off",
            "--concurrency",
            "1",
            "--report-mode",
        ])
        .args(["-q", "--progress", "never", "--timeout", "15"]);
    if std::env::var("CI").is_ok() {
        command.arg("--no-sandbox");
    }
    let output = command.output().expect("binary runs");
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(
        output.status.success(),
        "exit {:?}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    let read_json = |path: &std::path::Path| -> serde_json::Value {
        let text = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("{} must exist: {e}", path.display()));
        serde_json::from_str(&text).unwrap()
    };
    let schema = |name: &str| {
        let value = read_json(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("docs")
                .join(name),
        );
        jsonschema::validator_for(&value).expect("schema compiles")
    };

    let index = read_json(&out.join("index.json"));
    let errors: Vec<String> = schema("technician-index.schema.json")
        .iter_errors(&index)
        .map(|e| e.to_string())
        .collect();
    if !errors.is_empty() {
        panic!("index.json: {errors:?}");
    }
    let pages = index["pages"].as_array().unwrap();
    let urls: Vec<&str> = pages.iter().map(|p| p["url"].as_str().unwrap()).collect();
    assert_eq!(
        urls,
        vec![format!("{base}/a"), format!("{base}/b/"), down.clone()],
        "input order, /skip/me filtered out"
    );
    for page in &pages[..2] {
        assert_eq!(page["status"], "ok", "{page}");
        let report = read_json(&out.join(page["file"].as_str().unwrap()));
        let modules: Vec<&str> = find_key(&report, "requested_modules")
            .and_then(|m| m.as_array())
            .expect("scope recorded")
            .iter()
            .map(|m| m.as_str().unwrap())
            .collect();
        assert!(
            modules.contains(&"seo") && modules.contains(&"html_conform"),
            "{modules:?}"
        );
        assert!(!modules.contains(&"performance"), "{modules:?}");
        assert!(page["occurrence_count"].as_u64().unwrap() > 0, "{page}");
    }
    assert_eq!(pages[2]["status"], "failed");
    assert!(pages[2]["file"].is_null());
    assert!(pages[2]["reason"].as_str().is_some_and(|r| !r.is_empty()));

    let jsonl = std::fs::read_to_string(out.join("findings.jsonl")).unwrap();
    let row_schema = schema("technician-finding.schema.json");
    let mut per_url: std::collections::HashMap<String, u64> = Default::default();
    for line in jsonl.lines() {
        let row: serde_json::Value = serde_json::from_str(line).unwrap();
        let errors: Vec<String> = row_schema
            .iter_errors(&row)
            .map(|e| e.to_string())
            .collect();
        if !errors.is_empty() {
            panic!("{line}: {errors:?}");
        }
        *per_url
            .entry(row["url"].as_str().unwrap().to_string())
            .or_default() += 1;
    }
    assert_eq!(
        jsonl.lines().count() as u64,
        index["totals"]["occurrences"].as_u64().unwrap()
    );
    for page in &pages[..2] {
        assert_eq!(
            per_url.get(page["url"].as_str().unwrap()).copied(),
            page["occurrence_count"].as_u64(),
            "{page}"
        );
    }

    let sidecars: Vec<_> = std::fs::read_dir(&out)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("screen-reader"))
        .collect();
    assert!(
        sidecars.is_empty(),
        "no screen-reader sidecar: {sidecars:?}"
    );
}

fn find_key<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    match value {
        serde_json::Value::Object(map) => map
            .get(key)
            .or_else(|| map.values().find_map(|v| find_key(v, key))),
        serde_json::Value::Array(items) => items.iter().find_map(|v| find_key(v, key)),
        _ => None,
    }
}

async fn audit_with_cli_args(
    manager: &BrowserManager,
    url: &str,
    extra: &[&str],
) -> auditmysite::AuditReport {
    use clap::Parser;
    let mut argv = vec!["auditmysite", url, "--interactive", "off"];
    argv.extend_from_slice(extra);
    let args = auditmysite::cli::Args::parse_from(argv);
    let mut config = PipelineConfig::from_args_and_config(&args, None);
    config.persist_artifacts = false;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, url)
        .await
        .expect("Navigation failed");
    let (report, _snapshot) = audit_page(&page, url, &config, manager)
        .await
        .expect("Audit failed");
    report
}

/// #645 — `--exclude-selector` drops the findings inside the matched subtree,
/// keeps the ones outside, and reports every selector with its match count
/// (also zero, also invalid) and what was dropped.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn exclude_selector_drops_specimen_findings_and_reports_them() {
    let (url, shutdown) = serve_fixture("exclude_selector_specimen.html");
    let manager = ci_browser().await;

    let baseline = audit_with_cli_args(&manager, &url, &[]).await;
    let excluded = audit_with_cli_args(
        &manager,
        &url,
        &[
            "--exclude-selector",
            ".specimen",
            "--exclude-selector",
            ".nothing-here",
            "--exclude-selector",
            "[[bad",
        ],
    )
    .await;
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    let has = |report: &auditmysite::AuditReport, rule: &str, prefix: &str| {
        report
            .accessibility
            .wcag_results
            .violations
            .iter()
            .any(|v| {
                v.rule_id.as_deref() == Some(rule)
                    && v.selector.as_deref().is_some_and(|s| s.starts_with(prefix))
            })
    };

    // Without the flag the specimen's defects are reported ...
    assert!(has(&baseline, "images/alt-missing", "img#specimen-img"));
    assert!(has(
        &baseline,
        "keyboard/click-handler-not-focusable",
        "div#specimen-click"
    ));
    let base_ex = baseline
        .accessibility
        .execution
        .exclusions
        .as_ref()
        .expect("exclusions block is always recorded");
    assert_eq!(base_ex.selectors.len(), 1, "only the built-in attribute");
    assert_eq!(base_ex.selectors[0].matched_elements, 0);
    assert_eq!(base_ex.excluded_occurrences, 0);

    // ... with it they are gone, while the real defect outside stays.
    assert!(!has(&excluded, "images/alt-missing", "img#specimen-img"));
    assert!(!has(
        &excluded,
        "keyboard/click-handler-not-focusable",
        "div#specimen-click"
    ));
    assert!(has(&excluded, "images/alt-missing", "img#real-img"));

    let ex = excluded
        .accessibility
        .execution
        .exclusions
        .as_ref()
        .expect("exclusions block is always recorded");
    let sel = |s: &str| {
        ex.selectors
            .iter()
            .find(|r| r.selector == s)
            .unwrap_or_else(|| panic!("selector {s} missing from {:?}", ex.selectors))
    };
    assert_eq!(sel(".specimen").matched_elements, 1);
    assert_eq!(sel(".nothing-here").matched_elements, 0);
    assert!(!sel(".nothing-here").invalid);
    assert!(sel("[[bad").invalid);
    assert!(sel("[data-audit-exclude]").builtin);
    assert!(ex.excluded_occurrences >= 2, "{ex:?}");
    assert!(ex.rules.iter().any(|r| r.rule_id == "images/alt-missing"));
    assert!(ex
        .rules
        .iter()
        .any(|r| r.rule_id == "keyboard/click-handler-not-focusable"));
    assert!(
        excluded.accessibility.score >= baseline.accessibility.score,
        "excluding defects must not lower the score"
    );
}

/// #645 — excluded elements must not spend a capped JavaScript rule's cap:
/// with more excluded hits than the cap ahead of it in DOM order, the one
/// real hit is still reported, the excluded hits are dropped and counted
/// (bounded by the same cap), and `rule_outcomes[].findings` counts what the
/// report shows.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn excluded_hits_do_not_spend_a_capped_rules_budget() {
    let (url, shutdown) = serve_fixture("detection_corpus/audit_exclude_cap.html");
    let manager = ci_browser().await;
    let report = audit_with_cli_args(&manager, &url, &["--level", "aaa"]).await;
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    // Failures and review items alike: `links/used-as-button` is `REVIEW`
    // since a11y-rules 0.26 (#779), and the cap applies either way.
    let wcag = &report.accessibility.wcag_results;
    let rule_selectors = |rule: &str| -> Vec<String> {
        wcag.violations
            .iter()
            .chain(&wcag.warnings)
            .filter(|v| v.rule_id.as_deref() == Some(rule))
            .filter_map(|v| v.selector.clone())
            .collect()
    };
    for (rule, real) in [
        ("keyboard/click-handler-not-focusable", "div#real-click"),
        ("links/used-as-button", "a#real-link"),
    ] {
        let found = rule_selectors(rule);
        assert!(
            found.iter().any(|s| s == real),
            "{rule}: real hit {real} missing, got {found:?}"
        );
        assert!(
            found.iter().all(|s| !s.contains("specimen")),
            "{rule}: specimen reported: {found:?}"
        );
    }

    let ex = report
        .accessibility
        .execution
        .exclusions
        .as_ref()
        .expect("exclusions block is always recorded");
    let excluded = |rule: &str| {
        ex.rules
            .iter()
            .find(|r| r.rule_id == rule)
            .map(|r| r.occurrences)
            .unwrap_or(0)
    };
    // Capped at 10 and 20 until #695; the shared rules have no cap, so every
    // excluded specimen is dropped and counted.
    assert_eq!(
        excluded("keyboard/click-handler-not-focusable"),
        12,
        "{ex:?}"
    );
    assert_eq!(excluded("links/used-as-button"), 22, "{ex:?}");
    // The e-mail fields ran under `identify-purpose` (cap 5) until #693.
    // `forms/purpose-missing` has no cap and reports a review hint: the real
    // field stays, all six specimens are dropped and counted.
    assert!(
        report
            .accessibility
            .wcag_results
            .warnings
            .iter()
            .any(|v| v.rule_id.as_deref() == Some("forms/purpose-missing")),
        "real e-mail field missing"
    );
    assert_eq!(excluded("forms/purpose-missing"), 6, "{ex:?}");

    for viewport in ["desktop", "mobile"] {
        let outcome = report
            .accessibility
            .wcag_results
            .rule_outcomes
            .iter()
            .find(|o| {
                o.rule_id == "keyboard/click-handler-not-focusable"
                    && o.viewport.as_deref() == Some(viewport)
            })
            .unwrap_or_else(|| panic!("no click-handler outcome for {viewport}"));
        assert_eq!(outcome.findings, 1, "{viewport}: {outcome:?}");
    }
}

/// What the probe page and the live page report about the display choice.
async fn display_probe(page: &chromiumoxide::Page) -> serde_json::Value {
    let raw: String = page
        .evaluate(
            "JSON.stringify({ \
               reducedMotion: matchMedia('(prefers-reduced-motion: reduce)').matches, \
               stored: localStorage.getItem('display'), \
               active: document.documentElement.dataset.display, \
               seenAtLoad: window.__seenAtLoad })",
        )
        .await
        .expect("probe evaluation")
        .into_value()
        .expect("probe value");
    serde_json::from_str(&raw).expect("probe JSON")
}

/// #653: `--display text` stores the choice in `localStorage.display` and
/// emulates `prefers-reduced-motion: reduce` before the page's first script
/// runs, keeps both through the whole audit (the dark colour-scheme
/// contrast pass re-sets emulated media on the same page), and the report names the mode.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn display_text_sets_stored_choice_and_reduced_motion() {
    use clap::Parser;

    let (url, shutdown) = serve_fixture("display_mode_probe.html");
    let manager = ci_browser().await;

    let args = auditmysite::Args::parse_from(["auditmysite", &url, "--display", "text"]);
    let mut config = PipelineConfig::from_args_and_config(&args, None);
    config.interactive = auditmysite::cli::InteractiveMode::Off;
    config.persist_artifacts = false;
    assert_eq!(config.display_mode, Some(auditmysite::DisplayMode::Text));

    let page = manager.new_page().await.expect("New page failed");
    let (report, _) = audit_page(&page, &url, &config, &manager)
        .await
        .expect("audit");
    let probe = display_probe(&page).await;
    assert_eq!(probe["seenAtLoad"]["stored"], "text", "{probe}");
    assert_eq!(probe["seenAtLoad"]["reducedMotion"], true, "{probe}");
    assert_eq!(probe["stored"], "text", "{probe}");
    assert_eq!(probe["reducedMotion"], true, "after the audit: {probe}");
    assert_eq!(probe["active"], "text", "{probe}");

    let execution = &report.accessibility.execution;
    assert_eq!(
        execution.scope.display_mode,
        auditmysite::AuditedDisplayMode::Text
    );
    let info = execution
        .display_modes
        .as_ref()
        .expect("convention detected");
    assert!(info.offers_display_modes);
    assert_eq!(info.active_mode.as_deref(), Some("text"));
    assert_eq!(info.set_before_body, Some(true));
    assert!(info.toggle_present);
    assert!(info.reduced_motion);

    // Control: without --display nothing is stored or emulated. A fresh
    // browser, because localStorage is per origin and outlives the page.
    let mut default_config = config.clone();
    default_config.display_mode = None;
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    let (report, _) = audit_page(&page, &url, &default_config, &manager)
        .await
        .expect("audit");
    let probe = display_probe(&page).await;
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(
        probe["seenAtLoad"]["stored"],
        serde_json::Value::Null,
        "{probe}"
    );
    assert_eq!(probe["reducedMotion"], false, "{probe}");
    assert_eq!(probe["active"], "visual", "{probe}");
    assert_eq!(
        report.accessibility.execution.scope.display_mode,
        auditmysite::AuditedDisplayMode::SiteDefault
    );
}

/// #715: element-level rules run inside same-process iframes, page-level
/// rules do not, and the report says which frames were audited or skipped.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn frame_pass_reports_widget_findings_but_no_page_level_rules() {
    use auditmysite::audit::frames::FrameSkipReason;

    let html = common::detection_corpus::fixture_html("iframe_widget_rules");
    // A cross-site frame (localhost vs. 127.0.0.1). Site isolation would
    // render it out of process; the audit browser runs without it, so the
    // frame is audited like a same-site one (#720).
    let remote = common::fixture_server::serve_html(
        "<!DOCTYPE html><html lang=\"en\"><head><title>Remote</title></head><body><div id=\"remote-dialog\" role=\"dialog\"></div></body></html>"
            .to_string(),
    );
    let remote_url = remote.url.replace("127.0.0.1", "localhost");
    let html = html.replace(
        "</main>",
        &format!(
            "<iframe id=\"remote\" title=\"Remote\" style=\"width:300px;height:100px\" src=\"{remote_url}/\"></iframe></main>"
        ),
    );
    let fixture = common::fixture_server::serve_html(html);

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &fixture.url)
        .await
        .expect("Navigation failed");
    let config = default_config();
    let (report, _) = audit_page(&page, &fixture.url, &config, &manager)
        .await
        .expect("Audit failed");
    fixture.stop();
    remote.stop();

    let wcag = &report.accessibility.wcag_results;
    let in_frame: Vec<_> = wcag
        .violations
        .iter()
        .chain(&wcag.warnings)
        .filter(|v| v.selector.as_deref().is_some_and(|s| s.contains("[frame]")))
        .collect();
    let summary: Vec<_> = in_frame
        .iter()
        .map(|v| {
            format!(
                "{} @ {}",
                v.rule_id.as_deref().unwrap_or(&v.rule),
                v.selector.as_deref().unwrap_or("")
            )
        })
        .collect();
    eprintln!("frame findings: {summary:#?}");

    let has = |rule: &str, selector: &str| {
        in_frame
            .iter()
            .any(|v| v.rule_id.as_deref() == Some(rule) && v.selector.as_deref() == Some(selector))
    };
    // `dialog-name` and `aria-dialog-name` reported the same dialog twice;
    // since #692 it is `dialog/name-missing`, once.
    assert!(
        has(
            "dialog/name-missing",
            "iframe#widget [frame] div#consent-dialog"
        ),
        "{summary:#?}"
    );
    // The widget rules reach the tablist in the frame. Chrome's AX tree
    // flattens the `<li>` between tablist and tab; the shared rules check
    // the DOM (#691) and, like axe, report the `<li>` as a listitem between
    // them.
    for (rule, selector) in [
        ("aria/tabpanel-missing", "iframe#widget [frame] ul#tabs"),
        (
            "aria/required-children-missing",
            "iframe#widget [frame] ul#tabs",
        ),
        (
            "aria/required-parent-missing",
            "iframe#widget [frame] a#tab-one",
        ),
    ] {
        assert!(has(rule, selector), "{rule}: {summary:#?}");
    }

    // The main document's AX tree does not reach into the frame, so nothing
    // is reported twice.
    assert!(
        !wcag.violations.iter().chain(&wcag.warnings).any(|v| v
            .selector
            .as_deref()
            .is_some_and(|s| s.starts_with("div#consent-dialog"))),
        "frame element reported without its frame"
    );

    // Page-level rules stay on the top document.
    let page_level = |id: &str| {
        matches!(
            id,
            "bypass" | "region" | "heading-order" | "focus-visible" | "html-has-lang"
        ) || id.starts_with("landmark")
            || id.starts_with("document/")
            || id.starts_with("headings/h1")
            || id == "headings/none"
            || id.starts_with("zoom/")
            || id == "keyboard/skip-link-missing"
    };
    let leaked: Vec<_> = in_frame
        .iter()
        .filter(|v| v.rule_id.as_deref().is_some_and(page_level))
        .map(|v| v.rule_id.clone())
        .collect();
    assert!(leaked.is_empty(), "page-level rules in frame: {leaked:?}");
    // Nothing from the aria-hidden frame.
    assert!(
        !in_frame.iter().any(|v| v
            .selector
            .as_deref()
            .is_some_and(|s| s.starts_with("iframe#hidden-widget"))),
        "{summary:#?}"
    );

    let frames = report
        .accessibility
        .execution
        .frames
        .as_ref()
        .expect("frame coverage recorded");
    eprintln!("frame coverage: {frames:#?}");
    assert!(frames.audited.iter().any(|f| f.selector == "iframe#widget"));
    let skipped = |selector: &str, reason: FrameSkipReason| {
        frames
            .skipped
            .iter()
            .any(|f| f.selector == selector && f.reason == Some(reason))
    };
    assert!(skipped("iframe#hidden-widget", FrameSkipReason::Hidden));
    assert!(frames.audited.iter().any(|f| f.selector == "iframe#remote"));
    assert!(
        has(
            "dialog/name-missing",
            "iframe#remote [frame] div#remote-dialog"
        ),
        "{summary:#?}"
    );
}

/// A server that accepts connections and never answers: a frame pointing at
/// it stays at its initial `about:blank` document for as long as the test runs.
fn serve_stalled() -> (String, Arc<std::sync::atomic::AtomicBool>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.set_nonblocking(true).expect("non-blocking");
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        while !stop_thread.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => held.push(stream),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
    });
    (url, stop)
}

/// #1109: a lazy-loaded iframe is audited once it has loaded, not as the
/// empty `about:blank` placeholder it is until it comes near the viewport; a
/// frame that never loads is reported `not_loaded`, not audited blank.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn lazy_frames_are_loaded_before_the_frame_pass_and_a_stalled_one_is_not_audited_blank() {
    use auditmysite::audit::frames::FrameSkipReason;

    let widget = common::fixture_server::serve_html(
        "<!DOCTYPE html><html lang=\"en\"><head><title>Widget</title></head><body><div id=\"widget-dialog\" role=\"dialog\"></div></body></html>"
            .to_string(),
    );
    // Another origin (localhost, not 127.0.0.1), as for any embedded widget.
    let widget_url = widget.url.replace("127.0.0.1", "localhost");
    let (stalled_url, stalled_stop) = serve_stalled();
    let html = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lazy_frames.html"),
    )
    .expect("fixture")
    .replace("{{WIDGET}}", &widget_url)
    .replace("{{STALLED}}", &stalled_url);
    let fixture = common::fixture_server::serve_html(html);

    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &fixture.url)
        .await
        .expect("Navigation failed");
    // The premise: before the audit's own load, the lazy frame far below the
    // fold is still blank. Otherwise this test proves nothing.
    let before: String = page
        .evaluate("document.getElementById('lazy-widget').contentWindow.location.href")
        .await
        .expect("evaluate failed")
        .into_value()
        .expect("string");
    assert_eq!(
        before, "about:blank",
        "the lazy frame loaded without being near"
    );

    let (report, _) = audit_page(&page, &fixture.url, &default_config(), &manager)
        .await
        .expect("Audit failed");
    fixture.stop();
    widget.stop();
    stalled_stop.store(true, std::sync::atomic::Ordering::Relaxed);

    let wcag = &report.accessibility.wcag_results;
    let in_frame: Vec<String> = wcag
        .violations
        .iter()
        .chain(&wcag.warnings)
        .filter_map(|v| {
            let selector = v.selector.as_deref().filter(|s| s.contains("[frame]"))?;
            Some(format!(
                "{} @ {selector}",
                v.rule_id.as_deref().unwrap_or("")
            ))
        })
        .collect();
    eprintln!("frame findings: {in_frame:#?}");
    let frames = report
        .accessibility
        .execution
        .frames
        .as_ref()
        .expect("frame coverage recorded");
    eprintln!("frame coverage: {frames:#?}");

    // Loaded frames: audited with their served document, the finding is
    // the one in the loaded content.
    for (id, url) in [
        ("lazy-widget", format!("{widget_url}/")),
        ("data-src-widget", format!("{widget_url}/?by-script")),
    ] {
        let selector = format!("iframe#{id}");
        let entry = frames.audited.iter().find(|f| f.selector == selector);
        assert_eq!(
            entry.and_then(|f| f.url.as_deref()),
            Some(url.as_str()),
            "{selector} not audited loaded: {frames:#?}"
        );
        let finding = format!("dialog/name-missing @ {selector} [frame] div#widget-dialog");
        assert!(in_frame.contains(&finding), "{finding}: {in_frame:#?}");
    }

    // Frames that did not load: skipped with the source they wait for, no
    // finding of any rule (html-has-lang included) for the placeholder.
    for (id, url) in [
        ("stalled", format!("{stalled_url}/")),
        ("unfilled", format!("{widget_url}/?unfilled")),
    ] {
        let selector = format!("iframe#{id}");
        let entry = frames.skipped.iter().find(|f| f.selector == selector);
        assert_eq!(
            entry.and_then(|f| f.reason),
            Some(FrameSkipReason::NotLoaded),
            "{selector}: {frames:#?}"
        );
        assert_eq!(entry.and_then(|f| f.url.as_deref()), Some(url.as_str()));
        assert!(!frames.audited.iter().any(|f| f.selector == selector));
        assert!(
            !wcag.violations.iter().chain(&wcag.warnings).any(|v| v
                .selector
                .as_deref()
                .is_some_and(|s| s.starts_with(&selector))),
            "{selector} judged as a blank document: {in_frame:#?}"
        );
    }

    // Blank by design: audited as before.
    for id in ["scratch", "blank-src"] {
        let selector = format!("iframe#{id}");
        assert!(
            frames.audited.iter().any(|f| f.selector == selector),
            "{selector}: {frames:#?}"
        );
    }

    // A frame that was not inspected qualifies the audit.
    assert_eq!(
        report.accessibility.execution.quality.status,
        auditmysite::audit::AuditQualityStatus::Partial
    );
}

/// A frame document whose script adds unnamed buttons after the load. `script`
/// runs once the frame has its `wall` container and the `add(n)` helper.
fn late_frame_widget(script: &str) -> common::fixture_server::Fixture {
    common::fixture_server::serve_html(format!(
        "<!DOCTYPE html><html lang=\"en\"><head><title>Late widget</title></head><body><main>\
         <h1>Late widget</h1><div id=\"wall\"></div></main><script>\
         var wall = document.getElementById('wall');\
         function add(n) {{ var b = document.createElement('button'); b.id = 'late-' + n; wall.appendChild(b); }}\
         {script}</script></body></html>"
    ))
}

/// Audits a page whose only content is the frame at `widget_url`; returns the
/// report and the selectors of the frame's `buttons/name-missing` findings.
async fn audit_late_frame(widget_url: &str) -> (auditmysite::audit::AuditReport, Vec<String>) {
    // Another origin (localhost, not 127.0.0.1), as for any embedded widget.
    let page_html = format!(
        "<!DOCTYPE html><html lang=\"en\"><head><title>Late frame</title></head><body><main>\
         <h1>Late frame</h1><iframe id=\"late\" title=\"Late widget\" src=\"{}/\" \
         width=\"400\" height=\"200\"></iframe></main></body></html>",
        widget_url.replace("127.0.0.1", "localhost")
    );
    let fixture = common::fixture_server::serve_html(page_html);
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &fixture.url)
        .await
        .expect("Navigation failed");
    let (report, _) = audit_page(&page, &fixture.url, &default_config(), &manager)
        .await
        .expect("Audit failed");
    fixture.stop();
    let wcag = &report.accessibility.wcag_results;
    let findings = wcag
        .violations
        .iter()
        .chain(&wcag.warnings)
        .filter(|v| v.rule_id.as_deref() == Some("buttons/name-missing"))
        .filter_map(|v| v.selector.clone())
        .filter(|s| s.starts_with("iframe#late [frame] "))
        .collect();
    (report, findings)
}

/// #1180: a frame that renders after the DOM capture has the content in its
/// AX tree but not in the captured document. The frame pass captures it anew
/// before the DOM rules run, so they judge the rendered frame.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn a_frame_that_renders_after_the_dom_capture_is_captured_again() {
    // A button every few ms for the first 2.4 s of the frame, then a last one.
    // The frame pass starts well inside that, so the DOM it captures first is
    // older than the frame's AX tree.
    let widget = late_frame_widget(
        "var n = 0; (function tick() { if (performance.now() < 2400) { add(n++); setTimeout(tick, 0); } else { add('final'); } })();",
    );
    let (report, findings) = audit_late_frame(&widget.url).await;
    widget.stop();
    let frames = report
        .accessibility
        .execution
        .frames
        .as_ref()
        .expect("frame coverage recorded");
    eprintln!("frame coverage: {frames:#?}");

    assert!(
        findings
            .iter()
            .any(|s| s == "iframe#late [frame] button#late-final"),
        "the frame's last element is missing, its DOM was judged before it rendered: {} findings",
        findings.len()
    );
    let entry = frames
        .audited
        .iter()
        .find(|f| f.selector == "iframe#late")
        .expect("frame audited");
    assert_eq!(entry.gap, None, "the frame settled: {frames:#?}");
}

/// #1180: a frame that never stops rendering does not settle within the
/// budget. It is audited, its result is marked with a gap and the audit is
/// `partial`, instead of passing for a frame judged in full.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn a_frame_that_never_stops_rendering_is_marked_partial() {
    use auditmysite::audit::frames::FrameGap;

    let widget = late_frame_widget(
        "var n = 0; (function tick() { add(n++); if (n < 1500) setTimeout(tick, 0); })();",
    );
    let (report, _) = audit_late_frame(&widget.url).await;
    widget.stop();
    let frames = report
        .accessibility
        .execution
        .frames
        .as_ref()
        .expect("frame coverage recorded");
    eprintln!("frame coverage: {frames:#?}");

    let entry = frames
        .audited
        .iter()
        .find(|f| f.selector == "iframe#late")
        .expect("frame audited");
    assert_eq!(entry.gap, Some(FrameGap::DomUnsettled));
    let quality = &report.accessibility.execution.quality;
    assert_eq!(
        quality.status,
        auditmysite::audit::AuditQualityStatus::Partial
    );
    assert!(
        quality
            .reasons
            .iter()
            .any(|r| r.starts_with("unsettled_frames:")),
        "{:?}",
        quality.reasons
    );
}

/// #718: a client-rendered app can stay quiet behind an empty splash screen
/// while it fetches its first view. 200 ms of DOM quiet used to count as
/// settled, so the audit read the AX tree before any heading existed.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn page_stability_waits_for_first_content_behind_a_quiet_splash() {
    use auditmysite::interaction::stability::{wait_for_page_stability, StabilityStatus};

    let html = r#"<!DOCTYPE html><html lang="en"><head><title>SPA</title></head>
<body><div id="splash"></div><app-root></app-root>
<script>
  setTimeout(function () {
    document.getElementById('splash').remove();
    document.querySelector('app-root').innerHTML =
      '<main><h1>Welcome</h1><p>Rendered on the client.</p></main>';
  }, 800);
</script></body></html>"#;
    let fixture = common::fixture_server::serve_html(html.to_string());
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &fixture.url)
        .await
        .expect("Navigation failed");

    let stability = wait_for_page_stability(&page, "desktop", 3_000).await;
    let h1: bool = page
        .evaluate("!!document.querySelector('h1')")
        .await
        .expect("evaluate failed")
        .into_value()
        .expect("bool");
    fixture.stop();

    assert_eq!(stability.status, StabilityStatus::Stable, "{stability:?}");
    assert!(
        h1,
        "settled before the first content rendered: {stability:?}"
    );
}

/// #871: a requested privacy check runs through the pipeline: the report
/// carries the analysis, the scope lists `privacy.first_visit` and the
/// `privacy` module run holds its recorded collection.
#[test]
#[ignore]
fn batch_runs_requested_privacy_check() {
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime")
                .block_on(batch_runs_requested_privacy_check_body())
        })
        .expect("test thread")
        .join()
        .expect("test body panicked");
}

async fn batch_runs_requested_privacy_check_body() {
    use auditmysite::{run_concurrent_batch, Args, BatchConfig};
    use clap::Parser;

    let (url, shutdown) = serve_fixture("perfect.html");
    let args = Args::parse_from([
        "auditmysite",
        "--url-file",
        "unused.txt",
        "--modules",
        "seo",
        "--privacy-check",
    ]);
    let mut config = BatchConfig::from(&args);
    config.pool_config.browser_options.no_sandbox = std::env::var("CI").is_ok();
    config.pipeline.persist_artifacts = false;

    let batch = run_concurrent_batch(vec![format!("{url}/a")], &config, None)
        .await
        .expect("batch runs");
    shutdown.store(true, std::sync::atomic::Ordering::Relaxed);

    assert!(batch.errors.is_empty(), "errors: {:?}", batch.errors);
    let report = &batch.reports[0];
    let execution = &report.accessibility.execution;
    assert!(execution
        .scope
        .requested_subchecks
        .contains(&"privacy.first_visit".to_string()));
    let run = execution
        .module_runs
        .iter()
        .find(|run| run.module == "privacy")
        .expect("privacy run");
    assert!(
        run.subchecks
            .iter()
            .any(|s| s.subcheck == "privacy.first_visit"),
        "subchecks: {:?}",
        run.subchecks
    );
    let privacy = report
        .experience
        .privacy
        .as_ref()
        .expect("privacy analysis");
    assert_eq!(privacy.scope.phase, "A");
    assert_eq!(privacy.checks.len(), 6);
    assert!(privacy.findings.iter().all(|f| !f.message.is_empty()));
}

/// The `name` of a `<meta>` tag is case-insensitive in HTML: `<meta
/// name="Description">` is a description. A selector with the exact value
/// missed it and reported "Missing meta description".
#[tokio::test]
#[ignore = "needs Chrome"]
async fn meta_names_are_matched_without_regard_to_case() {
    use auditmysite::audit::collection::CollectionLog;
    let fixture = common::fixture_server::serve_html(
        "<!doctype html><html lang=en><head><title>Meta case</title>\
         <meta name=\"Description\" content=\"A described page\">\
         <meta name=\"VIEWPORT\" content=\"width=device-width, initial-scale=1\">\
         <meta name=\"Robots\" content=\"index, follow\">\
         <meta name=\"Twitter:Card\" content=\"summary\">\
         </head><body><main><h1>Meta case</h1></main></body></html>"
            .into(),
    );
    let manager = ci_browser().await;
    let page = manager.new_page().await.unwrap();
    manager.navigate(&page, &fixture.url).await.unwrap();
    let log = CollectionLog::new();

    let meta = auditmysite::seo::extract_meta_tags(&page, &log)
        .await
        .unwrap();
    assert_eq!(meta.description.as_deref(), Some("A described page"));
    assert_eq!(
        meta.viewport.as_deref(),
        Some("width=device-width, initial-scale=1")
    );
    assert_eq!(meta.robots.as_deref(), Some("index, follow"));

    let social = auditmysite::seo::extract_social_tags(&page, &log)
        .await
        .unwrap();
    let card = social.twitter_card.expect("twitter card");
    assert_eq!(card.card.as_deref(), Some("summary"));

    let technical = auditmysite::seo::analyze_technical_seo(&page, &fixture.url, &log)
        .await
        .unwrap();
    assert_eq!(technical.robots_meta.as_deref(), Some("index, follow"));

    let mobile = auditmysite::analyze_mobile_friendliness(&page, &log)
        .await
        .unwrap();
    assert!(mobile.viewport.has_viewport);
    assert!(mobile.viewport.uses_device_width);

    page.close().await.unwrap();
    fixture.stop();
}

/// A focus indicator is what the focus changes, wherever it is drawn: on a
/// pseudo-element or an ancestor (#1392), or on the label of a transparent
/// input (#1401). What is there without focus as well is none.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn focus_indicators_are_judged_by_what_the_focus_changes() {
    use auditmysite::accessibility::FocusIndicatorStatus::{Ambiguous, Detected, NotDetected};
    let fixture = common::fixture_server::serve_html(
        include_str!("fixtures/focus_indicators.html").to_string(),
    );
    let manager = ci_browser().await;
    let page = manager.new_page().await.unwrap();
    manager.navigate(&page, &fixture.url).await.unwrap();
    let record = auditmysite::a11y_journey::tab_walk::record(&page, 20)
        .await
        .unwrap();

    let expected = [
        ("#default", Detected),
        ("#pseudo", Detected),
        ("#ancestor", Detected),
        ("#none", NotDetected),
        ("#tinted", Ambiguous),
        ("#child", Detected),
        ("#colour", Detected),
        ("#label-ring", Detected),
        ("#label-none", NotDetected),
        ("#label-sibling", Detected),
    ];
    for (selector, status) in expected {
        let snap = record
            .snapshots
            .iter()
            .find(|s| s.selector.as_deref() == Some(selector))
            .unwrap_or_else(|| panic!("{selector} not reached"));
        assert_eq!(snap.focus_indicator, Some(status), "{selector}");
        assert!(!snap.hidden_by_style, "{selector}");
    }
    let findings: Vec<_> =
        auditmysite::a11y_journey::evaluate::tab_walk(&record.trace, &record.snapshots)
            .into_iter()
            .map(|f| (f.category, f.values.selector.unwrap()))
            .collect();
    let finding = |category: &str, selector: &str| (category.to_string(), selector.to_string());
    assert_eq!(
        findings,
        [
            finding("FocusIndicator", "#none"),
            finding("FocusIndicator", "#label-none"),
            finding("HiddenFocusable", "#no-label"),
        ]
    );

    page.close().await.unwrap();
    fixture.stop();
}

/// The policy of `<meta http-equiv>` counts in the security module (#1395), and
/// its hashes, which the conformance check does not evaluate, cost nothing
/// there (#1396).
#[tokio::test]
#[ignore = "needs Chrome"]
async fn hash_based_meta_csp_is_a_policy_and_no_conformance_failure() {
    let fixture = common::fixture_server::serve_html(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Meta CSP</title>\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'self'; \
         object-src 'none'; base-uri 'self'; script-src 'self' \
         'sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU='\">\
         <script>document.documentElement.dataset.ready = '1'</script>\
         </head><body><main><h1>Meta CSP</h1></main></body></html>"
            .into(),
    );
    let config = default_config().with_modules(
        ModuleSet::none()
            .with(Module::Security)
            .with(Module::HtmlConform),
    );
    let manager = ci_browser().await;
    let page = manager.new_page().await.unwrap();
    let (report, _) = audit_page(&page, &fixture.url, &config, &manager)
        .await
        .unwrap();

    let security = report.security.as_ref().expect("security");
    assert!(security.headers.content_security_policy.is_none());
    assert_eq!(security.headers.content_security_policy_meta.len(), 1);
    let csp: Vec<&str> = security
        .issues
        .iter()
        .filter(|i| i.header == "Content-Security-Policy")
        .map(|i| i.issue_type.as_str())
        .collect();
    assert_eq!(csp, ["missing_frame-ancestors"]);

    assert_eq!(
        report.html_conform.as_ref().expect("conformance").score,
        100
    );
    let normalized = auditmysite::audit::normalize(&report).normalized;
    let note = normalized
        .findings
        .iter()
        .find(|f| f.rule_id == "html_conform.csp.meta-enforcement")
        .expect("the note stays visible");
    assert_eq!(
        note.contract.outcome,
        auditmysite::audit::finding_contract::FindingOutcome::Review
    );
    assert!(!note.contract.scoring.charges());

    page.close().await.unwrap();
    fixture.stop();
}

/// Findings of the shared rules carry their selector from the start. Their
/// code fix is made from the element all the same, and a lazy-load placeholder
/// without `alt` is a review, while an image that is loaded, also by the lazy
/// script, stays a violation.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn shared_rule_findings_get_their_code_fix_and_the_lazy_load_grading() {
    let fixture = common::fixture_server::serve_html(
        r##"<!doctype html><html lang="en"><head><title>Code fixes of shared rules</title></head>
<body><main><h1>Code fixes</h1>
<img class="plain" src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='40' height='40'/%3E">
<img class="border" src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='10' height='10'/%3E">
<img class="spacer" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7" width="200" height="20">
<a href="/next"><img class="arrow" src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='10' height='10'/%3E"></a>
<a href="/more">More <img class="more" src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='10' height='10'/%3E"></a>
<img class="lazyload" data-src="/later.png" src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" width="40" height="40">
<img class="lazyloaded" data-src="/now.png" src="/now.png" width="40" height="40">
<svg role="img" width="20" height="20"><use href="#x"></use></svg>
<button type="button" aria-label=""></button>
<p role="buton">Text</p>
</main></body></html>"##
            .into(),
    );
    let manager = ci_browser().await;
    let page = manager.new_page().await.expect("New page failed");
    manager
        .navigate(&page, &fixture.url)
        .await
        .expect("Navigation failed");
    let (report, _) = audit_page(&page, &fixture.url, &default_config(), &manager)
        .await
        .expect("Audit failed");
    let results = &report.accessibility.wcag_results;
    let of = |rule_id: &str, selector: &str| {
        results
            .violations
            .iter()
            .find(|v| {
                v.rule_id.as_deref() == Some(rule_id) && v.selector.as_deref() == Some(selector)
            })
            .map(|v| v.suggested_code.clone())
    };

    // A graphic too small to show anything gets an empty `alt`, unless it is
    // the name of its link (#1435).
    for (selector, start) in [
        ("img.plain", r#"<img alt="Image description" "#),
        ("img.lazyloaded", r#"<img alt="Image description" "#),
        ("img.border", r#"<img alt="" "#),
        ("img.spacer", r#"<img alt="" "#),
        ("img.arrow", r#"<img alt="Image description" "#),
        ("img.more", r#"<img alt="" "#),
    ] {
        let code = of("images/alt-missing", selector)
            .unwrap_or_else(|| panic!("{selector} is no violation"));
        assert!(
            code.as_deref().is_some_and(|c| c.starts_with(start)),
            "{selector}: {code:?}"
        );
    }
    assert_eq!(of("images/alt-missing", "img.lazyload"), None);
    assert!(results.warnings.iter().any(|w| {
        w.rule_id.as_deref() == Some("images/alt-missing")
            && w.selector.as_deref() == Some("img.lazyload")
    }));
    // `role="img"` says that the graphic means something: a sprite icon with it
    // stays a violation.
    assert!(of("svg/name-missing", "svg")
        .expect("the svg is a violation")
        .is_some());
    assert_eq!(
        of("buttons/name-missing", "button"),
        Some(Some(
            r#"<button aria-label="What the button does" type="button"></button>"#.to_string()
        ))
    );
    assert_eq!(of("aria/role-invalid", "p"), Some(None));
    fixture.stop();
}

/// A touch target is as large as what reacts to the tap: a pseudo-element
/// stretched over the card (#1398) or the label of a radio button (#1413)
/// counts, a decorative or small one does not. A control clipped away
/// completely cannot be tapped at all (#1405).
#[tokio::test]
#[ignore = "needs Chrome"]
async fn touch_targets_are_measured_by_their_tappable_area() {
    use auditmysite::audit::collection::CollectionLog;
    let fixture = common::fixture_server::serve_html(
        include_str!("fixtures/mobile_touch_targets.html").to_string(),
    );
    let manager = ci_browser().await;
    let page = manager.new_page().await.unwrap();
    manager.navigate(&page, &fixture.url).await.unwrap();

    let mobile = auditmysite::analyze_mobile_friendliness(&page, &CollectionLog::new())
        .await
        .unwrap();
    // escaped, plain, icon, deco, small-label, no-label
    assert_eq!(
        mobile.touch_targets.small_targets, 6,
        "{:?}",
        mobile.touch_targets
    );

    page.close().await.unwrap();
    fixture.stop();
}

/// Enumerated attribute values, `rel` tokens, roles, URL schemes and file
/// extensions are case-insensitive: a page written in capitals gets the same
/// result as one in lower case, and no finding from the spelling alone.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn probes_read_html_values_without_regard_to_case() {
    use auditmysite::audit::collection::CollectionLog;
    let fixture = common::fixture_server::serve_html(
        "<!doctype html><html lang=en><head><title>Value case</title>\
         <meta name=\"viewport\" content=\"Width = Device-Width, Initial-Scale=1, User-Scalable=NO\">\
         <link rel=\"Preload\" href=\"/font.woff2\" as=\"font\" crossorigin>\
         <script type=\"Module\" src=\"/module.js\"></script>\
         </head><body><main><h1>Value case</h1>\
         <a href=\"JavaScript:void(0)\">Menu</a>\
         <div role=\"Button\">Open</div>\
         <img src=\"/LOGO.SVG\" alt=\"Logo\"><img src=\"/logo.svg?v=2\" alt=\"Logo\">\
         <div style=\"height:3000px\"></div>\
         <img src=\"/below.png\" srcset=\"/below.png 1x\" loading=\"Lazy\" width=\"10\" height=\"10\" alt=\"Below\">\
         </main></body></html>"
            .into(),
    );
    let manager = ci_browser().await;
    let page = manager.new_page().await.unwrap();
    manager.navigate(&page, &fixture.url).await.unwrap();
    let log = CollectionLog::new();

    let mobile = auditmysite::analyze_mobile_friendliness(&page, &log)
        .await
        .unwrap();
    assert!(mobile.viewport.uses_device_width);
    assert!(!mobile.viewport.is_scalable);
    // The link and the element with role "Button".
    assert_eq!(mobile.touch_targets.total_targets, 2);

    let health = auditmysite::seo::analyze_page_health(&page, &fixture.url, &log)
        .await
        .expect("page health");
    assert_eq!(health.offscreen_images_without_lazy, 0);
    assert_eq!(health.images_without_srcset, 0);
    assert_eq!(health.preload_hints, 1);
    assert_eq!(health.non_crawlable_links, 1);

    let blocking = auditmysite::performance::analyze_render_blocking(&page, &fixture.url)
        .await
        .into_value()
        .expect("render blocking");
    assert!(
        blocking.blocking_scripts.is_empty(),
        "{:?}",
        blocking.blocking_scripts
    );

    page.close().await.unwrap();
    fixture.stop();
}

/// Bytes, types and coverage of the page below, as the mobile pass (the one
/// the report publishes) measured them.
async fn performance_of_the_cacheable_page(
    page_script: &'static str,
) -> auditmysite::audit::PerformanceResults {
    use common::routing_server::{serve_routes, Route, Transport};
    // Two stylesheets, an image with no extension, two scripts; everything
    // may be cached for an hour.
    fn asset(path: &str, mime: &str, body: String) -> Route {
        Route::new(path, 200, body)
            .header("Content-Type", mime)
            .header("Cache-Control", "max-age=3600")
            .header("Timing-Allow-Origin", "*")
    }
    let other = serve_routes(
        vec![asset(
            "/theme",
            "text/css",
            format!("p{{color:#111}}/*{}*/", "t".repeat(CSS_BYTES)),
        )],
        Transport::Http,
    );
    let css = format!(
        "@import '{}/theme';main{{background:url(/hero?w=2);min-height:9px}}/*{}*/",
        other.url,
        "s".repeat(CSS_BYTES)
    );
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'><!--{}--></svg>",
        "i".repeat(IMAGE_BYTES)
    );
    let statements = |n: usize| "document.title += '';".repeat(n);
    let half_used = format!(
        "function used(){{{}}}used();function unused(){{{}}}",
        statements(100),
        statements(300)
    );
    let html = format!(
        "<!doctype html><html lang=en><head><title>Weight</title>\
         <meta name=viewport content='width=device-width'>\
         <link rel=stylesheet href='/style.css?ver=1'></head><body><main><h1>Weight</h1>\
         <p>Text.</p></main><script src='/half.js?v=2'></script>\
         <script src='/all.js'></script><script>{page_script}</script></body></html>"
    );
    let server = serve_routes(
        vec![
            asset("/", "text/html", html),
            asset("/style.css", "text/css", css),
            asset("/hero", "image/svg+xml", svg),
            asset("/half.js", "text/javascript", half_used),
            asset("/all.js", "text/javascript", statements(100)),
            asset(
                "/sw.js",
                "text/javascript",
                "addEventListener('install', e => e.waitUntil(caches.open('v')\
                 .then(c => c.addAll(['/', '/style.css?ver=1', '/half.js?v=2', '/all.js']))\
                 .then(() => skipWaiting())));\
                 addEventListener('activate', e => e.waitUntil(clients.claim()));\
                 addEventListener('fetch', e => e.respondWith(\
                 caches.match(e.request).then(r => r || fetch(e.request))));"
                    .to_string(),
            ),
        ],
        Transport::Http,
    );
    let config = default_config().with_modules(ModuleSet::none().with(Module::Performance));
    let manager = ci_browser().await;
    let page = manager.new_page().await.unwrap();
    let (report, _) = audit_page(&page, &server.url, &config, &manager)
        .await
        .unwrap();
    page.close().await.unwrap();
    manager.close().await.unwrap();
    report.performance.expect("performance was measured")
}

const CSS_BYTES: usize = 20_000;
const IMAGE_BYTES: usize = 50_000;

/// The published sizes come from the mobile pass, which loads the page a
/// second time: they are those of a first visit, not of the browser cache.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn content_weight_is_that_of_a_cold_load() {
    let weight = performance_of_the_cacheable_page("")
        .await
        .content_weight
        .expect("content weight");
    assert!(
        weight.transfer_bytes >= weight.total_bytes && weight.total_bytes > 90_000,
        "uncompressed resources travel in full: {weight:?}"
    );
    assert_eq!(weight.compression_ratio().round() as u32, 1);
}

/// The desktop pass installs the page's service worker; the mobile pass must
/// not read its cache as the weight of the page.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn content_weight_ignores_the_cache_of_a_service_worker() {
    let weight = performance_of_the_cacheable_page("navigator.serviceWorker.register('/sw.js')")
        .await
        .content_weight
        .expect("content weight");
    assert!(
        weight.transfer_bytes >= weight.total_bytes && weight.total_bytes > 90_000,
        "{weight:?}"
    );
}

/// The stylesheet with a query and the imported one without an extension are
/// CSS; the background image of the stylesheet is an image.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn content_weight_sorts_resources_by_what_they_are() {
    let types = performance_of_the_cacheable_page("")
        .await
        .content_weight
        .expect("content weight")
        .breakdown;
    assert_eq!(types.css.count, 2, "{types:?}");
    assert!(types.css.bytes >= 2 * CSS_BYTES as u64 && types.css.bytes < IMAGE_BYTES as u64);
    assert_eq!(types.images.count, 1, "{types:?}");
    assert!(types.images.bytes >= IMAGE_BYTES as u64);
    assert_eq!(types.javascript.count, 2, "{types:?}");
    assert_eq!(types.html.count, 1, "{types:?}");
}

/// A function nobody called is unused although the script around it ran; a
/// script that ran in full has nothing unused.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn unused_javascript_counts_functions_that_never_ran() {
    let coverage = performance_of_the_cacheable_page("")
        .await
        .coverage
        .expect("coverage");
    let script = |name: &str| {
        coverage
            .unused_js
            .scripts
            .iter()
            .find(|s| s.url.contains(name))
            .unwrap_or_else(|| panic!("{name}: {:?}", coverage.unused_js))
    };
    let half = script("/half.js");
    assert!(
        (24.0..27.0).contains(&half.used_pct),
        "one of four statement blocks ran: {half:?}"
    );
    let all = script("/all.js");
    assert_eq!((all.used_pct, all.unused_bytes), (100.0, 0), "{all:?}");
}
