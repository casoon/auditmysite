//! The scroll pass of the performance module: a layout shift that
//! only happens after the page is scrolled must reach the CLS the score uses.
//!
//!   cargo test --test scroll_pass_browser -- --ignored

mod common;

use auditmysite::audit::{run_single_audit, Module, ModuleSet};
use auditmysite::{BrowserManager, BrowserOptions, PipelineConfig, WcagLevel};
use common::routing_server::{serve_routes, Route, Transport};

const SHIFT_ON_SCROLL: &str = include_str!("fixtures/layout_shift_on_scroll.html");
const SHORT_PAGE: &str = "<!doctype html><html lang=en><head><title>Short</title></head>\
<body><main><h1>Short</h1><p>Fits the viewport.</p></main></body></html>";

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
fn a_shift_after_scrolling_reaches_the_scored_cls() {
    let report = audit(SHIFT_ON_SCROLL);
    let vitals = &report.performance.as_ref().expect("performance").vitals;
    let pass = vitals.scroll_pass.as_ref().expect("scroll pass ran");
    assert!(
        pass.cls_load < 0.01,
        "the page is quiet during load: {}",
        pass.cls_load
    );
    assert!(
        pass.cls_scroll > 0.05,
        "the scroll pass sees the shift: {}",
        pass.cls_scroll
    );
    let cls = vitals.cls.as_ref().expect("cls").value;
    assert!(
        (cls - pass.cls_scroll).abs() < 1e-9,
        "scored CLS is the larger value"
    );
}

#[test]
#[ignore = "needs Chrome"]
fn a_page_that_fits_the_viewport_has_no_scroll_pass() {
    let report = audit(SHORT_PAGE);
    let vitals = &report.performance.as_ref().expect("performance").vitals;
    assert!(vitals.scroll_pass.is_none());
    assert!(vitals.cls.is_some());
}
