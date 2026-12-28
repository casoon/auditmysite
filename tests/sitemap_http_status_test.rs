//! The sitemap HTTP check records an outcome for every URL it
//! fetched, not only the ones that raised an issue — so "checked minus
//! issues" is never presented as a count of successful responses.

mod common;

use common::fixture_server;

#[tokio::test]
async fn status_counts_cover_every_checked_url() {
    let fixture = fixture_server::serve_html("<html><body>ok</body></html>".to_string());
    // A port nothing listens on: bind, read the port, release it.
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!(
            "http://127.0.0.1:{}/gone",
            listener.local_addr().unwrap().port()
        )
    };
    let sitemap = vec![format!("{}/page", fixture.url), closed];

    let diagnostics = auditmysite::audit::analyze_sitemap_diagnostics(&sitemap, &[]).await;
    fixture.stop();
    assert!(fixture.served() >= 1, "{:?}", fixture.transport_errors());

    assert_eq!(diagnostics.checked_urls, 2);
    assert_eq!(diagnostics.status_counts.get("2xx"), Some(&1));
    assert_eq!(diagnostics.status_counts.get("fetch_error"), Some(&1));
    assert_eq!(diagnostics.status_counts.values().sum::<usize>(), 2);
    assert_eq!(diagnostics.http_issues.len(), 1);
}

/// `noindex` is a directive of the robots meta tag or the X-Robots-Tag header.
/// A page that writes about it, or has it in another tag, is indexable.
#[tokio::test]
async fn noindex_counts_only_as_a_robots_directive() {
    use common::routing_server::{serve_routes, Route, Transport};
    let page = |path: &str, html: &str| Route::new(path, 200, html);
    let fixture = serve_routes(
        vec![
            page(
                "/article",
                "<meta name=\"robots\" content=\"index, follow\"><p>How to use noindex</p>",
            ),
            page(
                "/other-tag",
                "<meta name=\"robots\" content=\"all\"><meta name=\"description\" content=\"noindex\">",
            ),
            page(
                "/commented",
                "<!-- <meta name=\"robots\" content=\"noindex\"> --><p>x</p>",
            ),
            page("/meta", "<meta name=\"robots\" content=\"noindex, follow\">"),
            page("/unquoted", "<META content='follow,NOINDEX' name=ROBOTS>"),
            page("/googlebot", "<meta name=\"googlebot\" content=\"noindex\">"),
            page("/header", "<p>x</p>").header("X-Robots-Tag", "noindex"),
        ],
        Transport::Http,
    );
    let sitemap: Vec<String> = [
        "/article",
        "/other-tag",
        "/commented",
        "/meta",
        "/unquoted",
        "/googlebot",
        "/header",
    ]
    .iter()
    .map(|path| format!("{}{path}", fixture.url))
    .collect();

    let diagnostics = auditmysite::audit::analyze_sitemap_diagnostics(&sitemap, &[]).await;

    let flagged: Vec<(&str, &str)> = diagnostics
        .http_issues
        .iter()
        .map(|i| (i.url.trim_start_matches(&fixture.url), i.detail.as_str()))
        .collect();
    assert_eq!(
        flagged,
        [
            ("/googlebot", "meta robots"),
            ("/header", "x-robots-tag"),
            ("/meta", "meta robots"),
            ("/unquoted", "meta robots"),
        ]
    );
}

/// The link graph needs the links of the audited pages, which the SEO module
/// reads: without it no page is an orphan or unreachable.
#[tokio::test]
async fn pages_without_link_data_are_no_orphans() {
    use auditmysite::{AuditReport, WcagLevel};
    let fixture = fixture_server::serve_html("<html><body>ok</body></html>".to_string());
    let sitemap = vec![format!("{}/page", fixture.url)];
    let page = || {
        AuditReport::new(
            sitemap[0].clone(),
            WcagLevel::AA,
            auditmysite::wcag::WcagResults::new(),
            10,
        )
    };

    let unmeasured = auditmysite::audit::analyze_sitemap_diagnostics(&sitemap, &[page()]).await;
    assert!(unmeasured.orphan_sitemap_urls.is_empty());
    assert!(unmeasured.crawl_depths.is_none());
    assert_eq!(
        unmeasured.crawl_depths_unavailable.as_deref(),
        Some("links_not_measured")
    );

    let measured = page().with_seo(auditmysite::seo::SeoAnalysis::default());
    let diagnostics = auditmysite::audit::analyze_sitemap_diagnostics(&sitemap, &[measured]).await;
    assert_eq!(diagnostics.orphan_sitemap_urls, sitemap);
    let depths = diagnostics.crawl_depths.expect("homepage fetched");
    assert_eq!(depths.unreachable_pages, sitemap);
}
