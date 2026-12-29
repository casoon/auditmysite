//! `--crawl` page discovery against local servers: the start page may redirect
//! to another host, a page may never answer, and the page limit counts the
//! pages the path filters keep.

mod common;

use std::process::Command;
use std::time::Duration;

use auditmysite::audit::{crawl_site, crawl_site_matching, CrawlResult};
use common::routing_server::{serve_routes, Route, RoutingFixture, Transport};

fn html(path: &str, links: &[&str]) -> Route {
    let links: String = links
        .iter()
        .map(|href| format!("<a href=\"{href}\">x</a>"))
        .collect();
    Route::new(path, 200, format!("<!doctype html><title>t</title>{links}"))
        .header("Content-Type", "text/html; charset=utf-8")
}

fn redirect(path: &str, to: String) -> Route {
    Route::new(path, 301, "").header("Location", &to)
}

fn serve(routes: Vec<Route>) -> RoutingFixture {
    serve_routes(routes, Transport::Http)
}

/// The same server under another host name.
fn as_localhost(fixture: &RoutingFixture) -> String {
    fixture.url.replace("127.0.0.1", "localhost")
}

/// example.com -> www.example.com: the site is the host the start page ends at.
#[tokio::test]
async fn the_crawl_follows_a_start_page_that_redirects_to_another_host() {
    let site = serve(vec![
        html("/", &["/a", "/b"]),
        html("/a", &[]),
        html("/b", &[]),
    ]);
    let start = serve(vec![redirect("/", format!("{}/", site.url))]);

    let crawl = crawl_site(&as_localhost(&start), 0, 2).await.unwrap();

    let expected: Vec<String> = ["/", "/a", "/b"]
        .iter()
        .map(|path| format!("{}{path}", site.url))
        .collect();
    assert_eq!(crawl.urls(), expected);
}

/// Only the start page moves the crawl: a linked page that redirects away
/// does not pull the other host's links in.
#[tokio::test]
async fn a_linked_page_that_redirects_away_does_not_move_the_crawl() {
    let other = serve(vec![html("/", &["/foreign"])]);
    let site = serve(vec![
        html("/", &["/away", "/a"]),
        html("/a", &["/deep"]),
        html("/deep", &[]),
        redirect("/away", format!("{}/", as_localhost(&other))),
    ]);

    let crawl = crawl_site(&site.url, 0, 2).await.unwrap();

    let urls = crawl.urls();
    assert!(urls.contains(&format!("{}/deep", site.url)), "{urls:?}");
    assert!(!urls.iter().any(|u| u.contains("foreign")), "{urls:?}");
    assert!(
        !other.requests().iter().any(|r| r.contains("foreign")),
        "{:?}",
        other.requests()
    );
}

/// A page that never answers costs its time limit, not the run.
#[tokio::test]
async fn a_page_that_never_answers_does_not_hang_the_crawl() {
    let site = serve(vec![
        html("/", &["/slow", "/z"]),
        html("/slow", &[]).delay(Duration::from_secs(120)),
        html("/z", &[]),
    ]);

    let crawl = tokio::time::timeout(Duration::from_secs(40), crawl_site(&site.url, 0, 1))
        .await
        .expect("the crawl ends")
        .unwrap();

    assert_eq!(
        crawl.urls(),
        [format!("{}/", site.url), format!("{}/z", site.url)]
    );
}

/// Pages the caller leaves out are followed for their links and do not use up
/// the limit; without a selection every page counts.
#[tokio::test]
async fn the_page_limit_counts_selected_pages() {
    let site = serve(vec![
        html("/", &["/blog/1", "/blog/2", "/blog/3"]),
        html("/blog/1", &[]),
        html("/blog/2", &[]),
        html("/blog/3", &[]),
    ]);
    let count = |crawl: CrawlResult| crawl.pages.len();
    let blog = crawl_site_matching(&site.url, 2, 2, |url| url.contains("/blog/")).await;
    assert_eq!(count(blog.unwrap()), 3, "the start page and two blog pages");
    assert_eq!(count(crawl_site(&site.url, 2, 2).await.unwrap()), 2);
}

/// `-m 2 --include-path '/blog/**'` asks for two blog pages, not for the blog
/// pages among the first two crawled ones. The run ends at the missing
/// browser, after the selection.
#[test]
fn the_page_limit_counts_the_pages_the_path_filter_keeps() {
    let site = serve(vec![
        html("/", &["/a", "/b", "/blog/1", "/blog/2", "/blog/3"]),
        html("/a", &[]),
        html("/b", &[]),
        html("/blog/1", &[]),
        html("/blog/2", &[]),
        html("/blog/3", &[]),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let run = |filter: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_auditmysite"))
            .current_dir(dir.path())
            .args([&site.url, "--crawl", "-m", "2", "--include-path", filter])
            .args(["--browser-path", "/nonexistent/chrome"])
            .output()
            .expect("binary runs");
        String::from_utf8_lossy(&out.stderr).to_string()
    };

    let blog = run("/blog/**");
    assert!(
        blog.contains("2 of 5 URLs match the path filters"),
        "{blog}"
    );
    assert!(
        !site.requests().contains(&"GET /blog/3".to_string()),
        "the crawl stops at the second match: {:?}",
        site.requests()
    );

    let none = run("/shop/**");
    assert!(
        none.contains("none of the 6 URLs matches --include-path/--exclude-path"),
        "{none}"
    );
}
