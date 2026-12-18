//! The element behind the LCP: a banner that arrives late is the LCP of a
//! page whose hero is smaller, and the report names it.
//!
//!   cargo test --test lcp_element_browser -- --ignored

mod common;

use auditmysite::audit::{run_single_audit, Module, ModuleSet};
use auditmysite::{BrowserManager, BrowserOptions, PipelineConfig, WcagLevel};
use common::routing_server::{serve_routes, Route, Transport};

/// A small heading is painted at once; a large banner is added after 700 ms
/// and becomes the largest contentful paint.
const LATE_BANNER: &str = "<!doctype html><html lang=en><head><title>Late banner</title></head>\
<body><main><h1>Late banner</h1><p>Short text.</p></main>\
<script>setTimeout(function(){var d=document.createElement('div');\
d.className='late-banner';d.style.cssText='font-size:28px;padding:40px;width:90%';\
d.textContent='We use cookies to give you the best experience on this page. '.repeat(12);\
document.body.appendChild(d);},700);</script></body></html>";

fn audit(html: &'static str) -> auditmysite::AuditReport {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .stack_size(128 << 20)
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async move {
                    let server = serve_routes(
                        vec![Route::new("/", 200, html.as_bytes().to_vec())],
                        Transport::Http,
                    );
                    let config = PipelineConfig::default()
                        .with_wcag_level(WcagLevel::AA)
                        .with_modules(ModuleSet::none().with(Module::Performance))
                        .with_interactive(auditmysite::cli::InteractiveMode::Off);
                    let browser = BrowserManager::with_options(BrowserOptions {
                        no_sandbox: std::env::var("CI").is_ok(),
                        ..Default::default()
                    })
                    .await
                    .expect("browser");
                    let report = run_single_audit(&server.url, &browser, &config)
                        .await
                        .expect("audit");
                    browser.close().await.ok();
                    server.stop();
                    tx.send(report).unwrap();
                })
        })
        .unwrap()
        .join()
        .unwrap();
    rx.recv().unwrap()
}

#[test]
#[ignore = "needs Chrome"]
fn the_lcp_names_the_late_banner() {
    let report = audit(LATE_BANNER);
    let vitals = &report.performance.as_ref().expect("performance").vitals;
    let element = vitals
        .lcp_element
        .as_ref()
        .expect("the LCP element is reported");
    assert!(
        element.node.contains("late-banner"),
        "the banner is the LCP element: {}",
        element.node
    );
    assert!(
        element.url.is_empty(),
        "text has no image URL: {}",
        element.url
    );
    assert!(element.size > 0.0, "the painted area is reported");
    assert!(
        element.time_ms >= 600.0,
        "it was painted after the delay: {}",
        element.time_ms
    );
    let lcp = vitals.lcp.as_ref().expect("lcp").value;
    assert!(
        (lcp - element.time_ms).abs() < 1.0,
        "the element is the one the LCP time belongs to: {lcp} vs {}",
        element.time_ms
    );
}

/// The page-load timeout ends the navigation early; the observation still
/// waits for the load event, so a banner painted on `load` is the LCP.
#[tokio::test]
#[ignore = "needs Chrome"]
async fn a_short_navigation_timeout_does_not_cut_the_measurement_before_load() {
    use auditmysite::audit::collection::CollectionLog;
    use auditmysite::performance::{extract_web_vitals, prepare_vitals_collection};

    let page_html = "<!doctype html><html lang=en><head><title>Slow load</title></head>\
<body><main><h1>Slow load</h1><p>Short text.</p></main>\
<img src=\"/slow.gif\" width=1 height=1 alt=\"\">\
<script>window.addEventListener('load',function(){var d=document.createElement('div');\
d.className='late-banner';d.style.cssText='font-size:28px;padding:40px;width:90%';\
d.textContent='We use cookies to give you the best experience on this page. '.repeat(12);\
document.body.appendChild(d);});</script></body></html>";
    let gif: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
    let server = serve_routes(
        vec![
            Route::new("/", 200, page_html.as_bytes().to_vec()),
            Route::new("/slow.gif", 200, gif.to_vec())
                .header("Content-Type", "image/gif")
                .delay(std::time::Duration::from_secs(4)),
        ],
        Transport::Http,
    );
    let browser = BrowserManager::with_options(BrowserOptions {
        no_sandbox: std::env::var("CI").is_ok(),
        ..Default::default()
    })
    .await
    .expect("browser");
    let page = browser.new_page().await.unwrap();
    prepare_vitals_collection(&page).await.unwrap();
    // The navigation gives up long before the load event, as it does with a
    // short `-t` under throttling, and the document is already interactive.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(1), page.goto(&server.url)).await;
    for _ in 0..40 {
        let state = page
            .evaluate("document.readyState")
            .await
            .ok()
            .and_then(|r| r.value().and_then(|v| v.as_str().map(str::to_owned)));
        if matches!(state.as_deref(), Some("interactive" | "complete")) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let state = page
        .evaluate("document.readyState")
        .await
        .unwrap()
        .into_value::<String>()
        .unwrap_or_default();
    assert_eq!(
        state, "interactive",
        "the fixture is read before its load event"
    );
    let vitals = extract_web_vitals(&page, &CollectionLog::new())
        .await
        .unwrap();
    let element = vitals
        .lcp_element
        .as_ref()
        .expect("the LCP element is reported");
    assert!(
        element.node.contains("late-banner"),
        "the banner painted on load is the LCP element: {}",
        element.node
    );
    assert!(
        vitals.load_time.is_some(),
        "the load event was reached before the vitals were read"
    );
    page.close().await.ok();
    browser.close().await.ok();
    server.stop();
}
