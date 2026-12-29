//! #775: transport statements follow the served document, not the URL that
//! was asked for -- real Chrome against the routing fixture.
//!
//! An `http://` entry that redirects to `https://` must end as an HTTPS
//! document: the final URL says so, the captured `redirect_chain` holds the
//! hop, and the AI-citation and source-quality modules read the transport
//! from it. The fixture's certificate is issued by a corpus-only CA that
//! Chrome does not know; the test starts Chrome through a wrapper script that
//! adds `--ignore-certificate-errors`, so no product code is relaxed.

#![cfg(unix)]

mod common;

use auditmysite::cli::Args;
use auditmysite::{audit_page, BrowserManager, BrowserOptions, PipelineConfig};
use clap::Parser;
use common::routing_server::{serve_routes, Route, Transport};
#[cfg(feature = "experimental")]
use serde_json::Value;

const PAGE: &str = "<!doctype html><html lang=\"en\"><head><title>Secure page</title>\
    </head><body><main><h1>Hello</h1><p>Some text for the page.</p></main></body></html>";

/// A script that starts the detected Chrome with certificate errors ignored.
fn trusting_chrome(dir: &std::path::Path) -> String {
    use std::os::unix::fs::PermissionsExt;
    let real = auditmysite::browser::find_chrome(None)
        .expect("chrome")
        .path;
    let script = dir.join("chrome-ignore-certs.sh");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nexec \"{}\" --ignore-certificate-errors \"$@\"\n",
            real.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script.to_string_lossy().into_owned()
}

/// Every object in `value` whose `kind` is `kind`.
#[cfg(feature = "experimental")]
fn signals<'a>(value: &'a Value, kind: &str, out: &mut Vec<&'a Value>) {
    match value {
        Value::Object(map) => {
            if map
                .get("kind")
                .and_then(Value::as_str)
                .is_some_and(|k| k.eq_ignore_ascii_case(kind))
            {
                out.push(value);
            }
            map.values().for_each(|v| signals(v, kind, out));
        }
        Value::Array(items) => items.iter().for_each(|v| signals(v, kind, out)),
        _ => {}
    }
}

/// Full audit of `entry` in a Chrome that accepts the corpus CA.
async fn audit_entry(entry: &str) -> auditmysite::AuditReport {
    let dir =
        std::env::temp_dir().join(format!("amsite-775-{}-{}", std::process::id(), entry.len()));
    std::fs::create_dir_all(&dir).unwrap();
    let manager = BrowserManager::with_options(BrowserOptions {
        chrome_path: Some(trusting_chrome(&dir)),
        no_sandbox: std::env::var("CI").is_ok(),
        ..Default::default()
    })
    .await
    .expect("browser launch");
    let page = manager.new_page().await.expect("new page");
    manager.navigate(&page, entry).await.expect("navigation");
    let args = Args::parse_from(["auditmysite", entry, "--full"]);
    let config = PipelineConfig::from_args_and_config(&args, None);
    let report = tokio::time::timeout(
        std::time::Duration::from_secs(120),
        audit_page(&page, entry, &config, &manager),
    )
    .await
    .expect("audit finishes in bounded time")
    .expect("audit succeeds")
    .0;
    let _ = std::fs::remove_dir_all(&dir);
    report
}

#[tokio::test]
#[ignore = "needs real Chrome; run with `cargo test --test transport_redirect_browser -- --ignored`"]
async fn http_entry_redirecting_to_https_is_judged_as_https() {
    let secure = serve_routes(vec![Route::new("/page", 200, PAGE)], Transport::Https);
    let target = format!("{}/page", secure.url);
    let plain = serve_routes(
        vec![Route::new("/", 301, "").header("Location", &target)],
        Transport::Http,
    );
    let entry = format!("{}/", plain.url);
    assert!(entry.starts_with("http://"));

    let report = audit_entry(&entry).await;
    plain.stop();
    secure.stop();

    let nav = &report.accessibility.execution.navigation;
    assert_eq!(nav.final_url.as_deref(), Some(target.as_str()), "{nav:?}");
    assert_eq!(nav.redirect_chain.len(), 1, "{nav:?}");
    assert_eq!(nav.redirect_chain[0].url, entry);
    assert_eq!(nav.redirect_chain[0].status, 301);
    assert!(report.document_is_https());
    let seo = report.discoverability.seo.as_ref().expect("seo");
    assert!(
        seo.technical.https,
        "SEO reads the served document, not the entry URL"
    );

    #[cfg(feature = "experimental")]
    {
        let ai = serde_json::to_value(auditmysite::ai_visibility::analyze_ai_visibility(&report))
            .unwrap();
        let mut found = Vec::new();
        signals(&ai, "encryption", &mut found);
        assert!(!found.is_empty(), "no encryption signal");
        assert!(found.iter().all(|s| s["present"] == true), "{found:?}");
        let sq = serde_json::to_value(auditmysite::source_quality::analyze_source_quality(&report))
            .unwrap();
        let mut found = Vec::new();
        signals(&sq, "https", &mut found);
        assert!(!found.is_empty(), "no https signal");
        assert!(found.iter().all(|s| s["present"] == true), "{found:?}");
    }
}

/// An entry on another host than the served page (apex to www): what belongs
/// to the page is judged against the host it was served from. Its own files
/// and cookies are first-party and its links are checked; a file of a third
/// host stays third-party and a dead link stays broken.
#[tokio::test]
#[ignore = "needs real Chrome; run with `cargo test --test transport_redirect_browser -- --ignored`"]
async fn a_redirect_to_another_host_makes_that_host_the_first_party() {
    let page = "<!doctype html><html lang=\"en\"><head><title>Shop</title>\
        <script src=\"/own.js\"></script><script src=\"{{OTHER}}/lib.js\"></script></head>\
        <body><main><h1>Hello</h1><a href=\"/there\">There</a> <a href=\"/gone\">Gone</a>\
        </main></body></html>";
    let script = |path: &str| {
        Route::new(path, 200, format!("var x = '{}';", "x".repeat(2000)))
            .header("Content-Type", "application/javascript")
    };
    let other = serve_routes(vec![script("/lib.js")], Transport::Http);
    let served = serve_routes(
        vec![
            Route::new("/page", 200, page.replace("{{OTHER}}", &other.url))
                .header("Set-Cookie", "session=1; Path=/"),
            script("/own.js"),
            Route::new("/there", 200, PAGE),
            Route::new("/gone", 404, ""),
        ],
        Transport::Http,
    );
    let target = format!("{}/page", served.url.replace("127.0.0.1", "localhost"));
    let entry_server = serve_routes(
        vec![Route::new("/", 301, "").header("Location", &target)],
        Transport::Http,
    );

    let report = audit_entry(&format!("{}/", entry_server.url)).await;
    entry_server.stop();
    served.stop();
    other.stop();

    let performance = report.performance.as_ref().expect("performance");
    let third_party = performance.third_party.as_ref().expect("third party");
    let origins: Vec<&str> = third_party
        .origins
        .iter()
        .map(|o| o.origin.as_str())
        .collect();
    assert_eq!(origins, ["127.0.0.1"], "only the other host is third-party");
    let split = performance.render_blocking.as_ref().expect("blocking");
    assert_eq!(split.third_party_origin_count, 1, "{split:?}");

    let seo = report.discoverability.seo.as_ref().expect("seo");
    assert_eq!(
        seo.technical.broken_links,
        [format!("{} (HTTP 404)", target.replace("/page", "/gone"))]
    );
    let cookies = seo.technical.cookie_inventory.as_ref().expect("cookies");
    let session = cookies
        .iter()
        .find(|c| c.name == "session")
        .expect("cookie");
    assert!(!session.third_party, "{session:?}");
}

/// The other direction: an `https://` entry that the server sends to
/// `http://` is not a secure document, whatever the requested URL says.
#[tokio::test]
#[ignore = "needs real Chrome; run with `cargo test --test transport_redirect_browser -- --ignored`"]
async fn https_entry_redirecting_to_http_is_judged_as_cleartext() {
    let plain = serve_routes(vec![Route::new("/page", 200, PAGE)], Transport::Http);
    let target = format!("{}/page", plain.url);
    let secure = serve_routes(
        vec![Route::new("/", 302, "").header("Location", &target)],
        Transport::Https,
    );
    let entry = format!("{}/", secure.url);
    assert!(entry.starts_with("https://") && target.starts_with("http://"));

    let report = audit_entry(&entry).await;
    plain.stop();
    secure.stop();

    let nav = &report.accessibility.execution.navigation;
    assert_eq!(nav.final_url.as_deref(), Some(target.as_str()), "{nav:?}");
    assert_eq!(nav.redirect_chain.len(), 1, "{nav:?}");
    assert!(nav.passed_through_cleartext());
    assert!(!report.document_is_https());

    let seo = report.discoverability.seo.as_ref().expect("seo");
    assert!(!seo.technical.https, "SEO still trusts the entry URL");
    assert!(
        seo.technical
            .issues
            .iter()
            .any(|i| i.issue_type == "no_https"),
        "{:?}",
        seo.technical.issues
    );
    // The security probe cannot trust the corpus CA, so there is no security
    // analysis here; the transport override is unit-tested in `security`.

    #[cfg(feature = "experimental")]
    {
        let ai = serde_json::to_value(auditmysite::ai_visibility::analyze_ai_visibility(&report))
            .unwrap();
        let mut found = Vec::new();
        signals(&ai, "encryption", &mut found);
        assert!(!found.is_empty(), "no encryption signal");
        assert!(found.iter().all(|s| s["present"] == false), "{found:?}");
        let sq = serde_json::to_value(auditmysite::source_quality::analyze_source_quality(&report))
            .unwrap();
        let mut found = Vec::new();
        signals(&sq, "https", &mut found);
        assert!(!found.is_empty(), "no https signal");
        assert!(found.iter().all(|s| s["present"] == false), "{found:?}");
    }
}
