//! Minimal same-domain crawler for batch discovery.
//!
//! This is the first step toward a fuller crawl/link-graph system:
//! - start from a seed URL
//! - follow same-domain links
//! - breadth-first with depth and page limits

use std::collections::{HashMap, HashSet, VecDeque};

use html5ever::{parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use reqwest::{redirect::Policy, Client};
use tracing::{debug, info, warn};
use url::Url;

use crate::audit::report::{BrokenLink, BrokenLinkSeverity, CrawlDiagnostics, RedirectChain};
use crate::error::{AuditError, Result};
use crate::util::build_browser_client;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlNode {
    pub url: String,
    pub depth: usize,
    pub links_out: Vec<String>,
    pub external_links_out: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlResult {
    pub seed_url: String,
    pub pages: Vec<CrawlNode>,
}

impl CrawlResult {
    pub fn urls(&self) -> Vec<String> {
        self.pages.iter().map(|p| p.url.clone()).collect()
    }
}

struct LinkCheckResult {
    final_status: Option<u16>,
    hops: u8,
    final_url: String,
    error: Option<String>,
}

async fn check_link(client: &Client, url: &str) -> LinkCheckResult {
    let mut current = url.to_string();
    let mut hops = 0u8;
    const MAX_HOPS: u8 = 6;

    loop {
        let result = client
            .head(&current)
            .header("User-Agent", "auditmysite-link-checker/1.0")
            .send()
            .await;

        match result {
            Ok(resp) => {
                let status = resp.status();
                if status.is_redirection() && hops < MAX_HOPS {
                    if let Some(loc) = resp.headers().get("location").and_then(|v| v.to_str().ok())
                    {
                        let next = if let Ok(base) = Url::parse(&current) {
                            base.join(loc)
                                .map(|u| u.to_string())
                                .unwrap_or_else(|_| loc.to_string())
                        } else {
                            loc.to_string()
                        };
                        // strip fragment
                        let next = Url::parse(&next)
                            .ok()
                            .map(|mut u| {
                                u.set_fragment(None);
                                u.to_string()
                            })
                            .unwrap_or(next);
                        current = next;
                        hops += 1;
                        continue;
                    }
                }
                return LinkCheckResult {
                    final_status: Some(status.as_u16()),
                    hops,
                    final_url: current,
                    error: None,
                };
            }
            Err(e) => {
                // HEAD not supported by some servers — try GET for the initial request only
                if hops == 0 {
                    match client
                        .get(url)
                        .header("User-Agent", "auditmysite-link-checker/1.0")
                        .send()
                        .await
                    {
                        Ok(resp) => {
                            return LinkCheckResult {
                                final_status: Some(resp.status().as_u16()),
                                hops: 0,
                                final_url: url.to_string(),
                                error: None,
                            };
                        }
                        Err(e2) => {
                            return LinkCheckResult {
                                final_status: None,
                                hops: 0,
                                final_url: url.to_string(),
                                error: Some(e2.to_string()),
                            };
                        }
                    }
                }
                return LinkCheckResult {
                    final_status: None,
                    hops,
                    final_url: current,
                    error: Some(e.to_string()),
                };
            }
        }
    }
}

fn broken_link_severity(
    is_external: bool,
    status: Option<u16>,
    error: &Option<String>,
) -> BrokenLinkSeverity {
    match (is_external, status) {
        (false, Some(s)) if (400..500).contains(&s) => BrokenLinkSeverity::High,
        (false, Some(s)) if s >= 500 => BrokenLinkSeverity::Medium,
        (false, None) if error.is_some() => BrokenLinkSeverity::High,
        (true, Some(s)) if (400..500).contains(&s) => BrokenLinkSeverity::Medium,
        (true, Some(s)) if s >= 500 => BrokenLinkSeverity::Low,
        (true, None) if error.is_some() => BrokenLinkSeverity::Low,
        _ => BrokenLinkSeverity::Low,
    }
}

fn unique_internal_targets(crawl: &CrawlResult) -> Vec<String> {
    let mut unique = HashSet::new();
    for page in &crawl.pages {
        for target in &page.links_out {
            unique.insert(target.clone());
        }
    }
    let mut targets: Vec<String> = unique.into_iter().collect();
    targets.sort();
    targets
}

/// Maximum number of unique external links checked per crawl (#1444).
const MAX_EXTERNAL_LINK_CHECKS: usize = 100;
/// Maximum concurrent external link requests across all hosts.
const MAX_EXTERNAL_CONCURRENCY: usize = 16;

fn unique_external_targets(crawl: &CrawlResult) -> (Vec<String>, usize) {
    let mut unique = HashSet::new();
    for page in &crawl.pages {
        for target in &page.external_links_out {
            unique.insert(target.clone());
        }
    }
    let mut targets: Vec<String> = unique.into_iter().collect();
    targets.sort();
    let total = targets.len();
    targets.truncate(MAX_EXTERNAL_LINK_CHECKS);
    let unchecked = total.saturating_sub(targets.len());
    (targets, unchecked)
}

async fn check_links_bounded(
    client: &Client,
    targets: &[String],
) -> HashMap<String, LinkCheckResult> {
    use std::sync::Arc;
    use tokio::sync::Semaphore;

    let global = Arc::new(Semaphore::new(MAX_EXTERNAL_CONCURRENCY));
    let mut per_host: HashMap<String, Arc<Semaphore>> = HashMap::new();
    let mut handles = Vec::with_capacity(targets.len());

    for target in targets {
        let host = Url::parse(target)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
            .unwrap_or_default();
        let host_sem = per_host
            .entry(host)
            .or_insert_with(|| Arc::new(Semaphore::new(2)))
            .clone();
        let global_sem = global.clone();
        let client = client.clone();
        let url = target.clone();
        handles.push(tokio::spawn(async move {
            let _global = global_sem.acquire_owned().await.ok();
            let _host = host_sem.acquire_owned().await.ok();
            let res = check_link(&client, &url).await;
            (url, res)
        }));
    }

    let mut results = HashMap::with_capacity(targets.len());
    for handle in handles {
        if let Ok((url, res)) = handle.await {
            results.insert(url, res);
        }
    }
    results
}

pub async fn analyze_crawl_links(crawl: &CrawlResult) -> CrawlDiagnostics {
    let client = Client::builder()
        .redirect(Policy::none())
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap_or_else(|_| Client::new());

    // ── Internal links ──────────────────────────────────────────────────────
    let unique_internal = unique_internal_targets(crawl);
    let mut internal_results: HashMap<String, LinkCheckResult> = HashMap::new();
    for target in &unique_internal {
        internal_results.insert(target.clone(), check_link(&client, target).await);
    }

    let mut broken_internal_links = Vec::new();
    let mut redirect_chains: Vec<RedirectChain> = Vec::new();

    for page in &crawl.pages {
        for target in &page.links_out {
            let Some(res) = internal_results.get(target) else {
                continue;
            };

            // Redirect chain (> 1 hop)
            if res.hops > 1
                && !redirect_chains
                    .iter()
                    .any(|r: &RedirectChain| &r.target_url == target)
            {
                redirect_chains.push(RedirectChain {
                    source_url: page.url.clone(),
                    target_url: target.clone(),
                    final_url: res.final_url.clone(),
                    hops: res.hops,
                    is_external: false,
                });
            }

            let is_broken = matches!(res.final_status, Some(s) if s >= 400)
                || (res.final_status.is_none() && res.error.is_some());
            if is_broken {
                let severity = broken_link_severity(false, res.final_status, &res.error);
                broken_internal_links.push(BrokenLink {
                    source_url: page.url.clone(),
                    target_url: target.clone(),
                    status_code: res.final_status,
                    error: res.error.clone(),
                    is_external: false,
                    redirect_hops: res.hops,
                    severity,
                });
            }
        }
    }

    // ── External links (bounded parallel per host, #1444) ───────────────────
    let (unique_external, unchecked_external_links) = unique_external_targets(crawl);
    let external_results = check_links_bounded(&client, &unique_external).await;

    let mut broken_external_links = Vec::new();

    for page in &crawl.pages {
        for target in &page.external_links_out {
            let Some(res) = external_results.get(target) else {
                continue;
            };

            // External redirect chain
            if res.hops > 1
                && !redirect_chains
                    .iter()
                    .any(|r: &RedirectChain| &r.target_url == target)
            {
                redirect_chains.push(RedirectChain {
                    source_url: page.url.clone(),
                    target_url: target.clone(),
                    final_url: res.final_url.clone(),
                    hops: res.hops,
                    is_external: true,
                });
            }

            let is_broken = matches!(res.final_status, Some(s) if s >= 400)
                || (res.final_status.is_none() && res.error.is_some());
            if is_broken {
                let severity = broken_link_severity(true, res.final_status, &res.error);
                broken_external_links.push(BrokenLink {
                    source_url: page.url.clone(),
                    target_url: target.clone(),
                    status_code: res.final_status,
                    error: res.error.clone(),
                    is_external: true,
                    redirect_hops: res.hops,
                    severity,
                });
            }
        }
    }

    // Sort by severity (High first)
    broken_internal_links.sort_by_key(|b| match b.severity {
        BrokenLinkSeverity::High => 0,
        BrokenLinkSeverity::Medium => 1,
        BrokenLinkSeverity::Low => 2,
    });
    broken_external_links.sort_by_key(|b| match b.severity {
        BrokenLinkSeverity::High => 0,
        BrokenLinkSeverity::Medium => 1,
        BrokenLinkSeverity::Low => 2,
    });
    // Sort redirect chains by hop count descending
    redirect_chains.sort_by_key(|b| std::cmp::Reverse(b.hops));

    CrawlDiagnostics {
        seed_url: crawl.seed_url.clone(),
        discovered_urls: crawl.pages.len(),
        checked_internal_links: unique_internal.len(),
        broken_internal_links,
        checked_external_links: unique_external.len(),
        unchecked_external_links,
        broken_external_links,
        redirect_chains,
    }
}

/// Time limit of one page fetch of the crawl.
const PAGE_FETCH_TIMEOUT_SECS: u64 = 15;

/// Fetch `robots.txt` for `origin` and return `(disallows, allows)` rules for
/// `User-agent: *` (RFC 9309). Returns empty lists when missing or unreachable.
async fn fetch_robots_rules(client: &Client, origin: &Url) -> (Vec<String>, Vec<String>) {
    let Ok(robots_url) = origin.join("/robots.txt") else {
        return (Vec::new(), Vec::new());
    };
    let Ok(resp) = client.get(robots_url).send().await else {
        return (Vec::new(), Vec::new());
    };
    if !resp.status().is_success() {
        return (Vec::new(), Vec::new());
    }
    let Ok(body) = resp.text().await else {
        return (Vec::new(), Vec::new());
    };
    let parsed = web_checks::robots::parse(&body);
    let mut disallows = Vec::new();
    let mut allows = Vec::new();
    for group in parsed.groups {
        if group.user_agent == "*" {
            disallows.extend(group.disallows);
            allows.extend(group.allows);
        }
    }
    (disallows, allows)
}

fn path_allowed_by_robots(url: &Url, disallows: &[String], allows: &[String]) -> bool {
    if disallows.is_empty() {
        return true;
    }
    let mut path = url.path().to_string();
    if let Some(q) = url.query() {
        path.push('?');
        path.push_str(q);
    }
    !web_checks::robots::path_is_disallowed(disallows, allows, &path)
}

/// Discovers the pages of the site `seed_url` leads to, breadth first: at most
/// `max_urls` of them (0 = no limit), `max_depth` links away from the start.
///
/// The site is the host the start page ends at after its redirects.
pub async fn crawl_site(seed_url: &str, max_urls: usize, max_depth: usize) -> Result<CrawlResult> {
    crawl_site_matching(seed_url, max_urls, max_depth, |_| true).await
}

/// [`crawl_site`], with `max_urls` counting only the pages `selected` keeps.
/// The other pages are followed for their links and are part of the result.
/// Respects `robots.txt` by default (#1444).
pub async fn crawl_site_matching(
    seed_url: &str,
    max_urls: usize,
    max_depth: usize,
    selected: impl Fn(&str) -> bool,
) -> Result<CrawlResult> {
    crawl_site_with_robots(seed_url, max_urls, max_depth, true, selected).await
}

/// [`crawl_site_matching`] with explicit control over whether `robots.txt` is
/// respected (#1444).
pub(super) async fn crawl_site_with_robots(
    seed_url: &str,
    max_urls: usize,
    max_depth: usize,
    respect_robots: bool,
    selected: impl Fn(&str) -> bool,
) -> Result<CrawlResult> {
    let seed = Url::parse(seed_url)?;
    let mut host = seed
        .host_str()
        .ok_or_else(|| AuditError::InvalidUrl {
            url: seed_url.to_string(),
            reason: "Missing host".to_string(),
        })?
        .to_string();

    let effective_max_urls = if max_urls == 0 { usize::MAX } else { max_urls };

    info!(
        "Starting crawl from {} (max_urls={}, max_depth={}, respect_robots={})",
        seed_url, effective_max_urls, max_depth, respect_robots
    );

    let client = build_browser_client(PAGE_FETCH_TIMEOUT_SECS)?;
    let (mut robots_disallows, mut robots_allows) = if respect_robots {
        fetch_robots_rules(&client, &seed).await
    } else {
        (Vec::new(), Vec::new())
    };
    let mut queue = VecDeque::new();
    let mut visited = HashSet::new();
    let mut pages = Vec::new();
    let mut selected_pages = 0usize;

    queue.push_back((normalize_discovered_url(seed.clone())?, 0usize));

    while let Some((mut current, depth)) = queue.pop_front() {
        if selected_pages >= effective_max_urls {
            break;
        }
        if !visited.insert(current.as_str().to_string()) {
            continue;
        }
        if respect_robots {
            if let Ok(parsed) = Url::parse(&current) {
                if depth > 0 && !path_allowed_by_robots(&parsed, &robots_disallows, &robots_allows)
                {
                    debug!("Skipping robots.txt disallowed URL: {}", current);
                    continue;
                }
            }
        }

        let (final_url, html) = match fetch_html(&client, current.as_str()).await {
            Ok(fetched) => fetched,
            Err(err) => {
                warn!("Failed to fetch crawl page {}: {}", current, err);
                continue;
            }
        };

        // The start page may redirect to another host (example.com to
        // www.example.com): the site is where it ends.
        if depth == 0 {
            let new_host = final_url.host_str().unwrap_or(&host).to_string();
            if respect_robots && new_host != host {
                (robots_disallows, robots_allows) = fetch_robots_rules(&client, &final_url).await;
            }
            host = new_host;
            current = normalize_discovered_url(final_url.clone())?;
            visited.insert(current.clone());
        }

        let (same_domain_links, external_links) = extract_links(final_url.as_str(), &host, &html);
        let mut links_out = same_domain_links;
        links_out.sort();
        links_out.dedup();
        let mut external_links_out = external_links;
        external_links_out.sort();
        external_links_out.dedup();

        debug!(
            "Crawled {} at depth {} ({} same-domain links, {} external links)",
            current,
            depth,
            links_out.len(),
            external_links_out.len()
        );

        if depth < max_depth {
            for link in &links_out {
                if !visited.contains(link) {
                    queue.push_back((link.clone(), depth + 1));
                }
            }
        }

        selected_pages += usize::from(selected(&current));
        pages.push(CrawlNode {
            url: current,
            depth,
            links_out,
            external_links_out,
        });
    }

    Ok(CrawlResult {
        seed_url: seed_url.to_string(),
        pages,
    })
}

/// The URL a page request ended at after its redirects, and the HTML there.
async fn fetch_html(client: &Client, url: &str) -> Result<(Url, String)> {
    let response = client.get(url).send().await?;
    let final_url = response.url().clone();
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if !content_type.is_empty() && !content_type.contains("text/html") {
        return Err(AuditError::OutputError {
            reason: format!("URL did not return HTML content: {url}"),
        });
    }

    Ok((final_url, response.text().await?))
}

/// Extract same-domain and external links from a page.
///
/// Parses the HTML into a DOM (html5ever) and walks it for `<a href>` anchors in
/// document order. A `<base href>` element, if present, redefines the base URL
/// used to resolve relative links — matching browser behaviour. Parser-based
/// extraction is robust against attribute-quote variants, casing, whitespace and
/// slightly malformed markup that a raw byte scan would mishandle.
pub(crate) fn extract_links(
    base_url: &str,
    expected_host: &str,
    html: &str,
) -> (Vec<String>, Vec<String>) {
    let dom: RcDom = parse_document(RcDom::default(), Default::default()).one(html);

    let mut base_href: Option<String> = None;
    let mut hrefs: Vec<String> = Vec::new();
    collect_links(&dom.document, &mut base_href, &mut hrefs);

    // The document base URL is the page URL, optionally overridden by <base href>
    // (resolved against the page URL when the base href is itself relative).
    let effective_base = base_href
        .as_deref()
        .and_then(|b| Url::parse(base_url).ok()?.join(b).ok())
        .map(|u| u.to_string())
        .unwrap_or_else(|| base_url.to_string());

    let mut internal_links = Vec::new();
    let mut external_links = Vec::new();
    for href in hrefs {
        if let Some(url) = normalize_link(&effective_base, expected_host, &href) {
            internal_links.push(url);
        } else if let Some(url) = normalize_external_link(&effective_base, expected_host, &href) {
            if external_links.len() < 50 {
                external_links.push(url);
            }
        }
    }

    (internal_links, external_links)
}

/// Depth-first DOM walk collecting the first `<base href>` and every `<a href>`.
fn collect_links(handle: &Handle, base_href: &mut Option<String>, hrefs: &mut Vec<String>) {
    if let NodeData::Element { name, attrs, .. } = &handle.data {
        let tag: &str = &name.local;
        let attrs = attrs.borrow();
        let href = || {
            attrs
                .iter()
                .find(|a| (*a.name.local).eq_ignore_ascii_case("href"))
                .map(|a| a.value.to_string())
        };

        if tag.eq_ignore_ascii_case("base") {
            if base_href.is_none() {
                if let Some(h) = href() {
                    if !h.trim().is_empty() {
                        *base_href = Some(h);
                    }
                }
            }
        } else if tag.eq_ignore_ascii_case("a") {
            if let Some(h) = href() {
                hrefs.push(h);
            }
        }
    }

    for child in handle.children.borrow().iter() {
        collect_links(child, base_href, hrefs);
    }
}

fn normalize_link(base_url: &str, expected_host: &str, href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty()
        || href.starts_with('#')
        || href.starts_with("mailto:")
        || href.starts_with("tel:")
        || href.starts_with("javascript:")
        || href.starts_with("data:")
    {
        return None;
    }

    let base = Url::parse(base_url).ok()?;
    let url = base.join(href).ok()?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return None;
    }
    if url.host_str()? != expected_host {
        return None;
    }
    normalize_discovered_url(url).ok()
}

fn normalize_external_link(base_url: &str, expected_host: &str, href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty()
        || href.starts_with('#')
        || href.starts_with("mailto:")
        || href.starts_with("tel:")
        || href.starts_with("javascript:")
        || href.starts_with("data:")
    {
        return None;
    }
    let base = Url::parse(base_url).ok()?;
    let url = base.join(href).ok()?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return None;
    }
    let host = url.host_str()?;
    if host == expected_host {
        return None; // same domain = internal
    }
    let mut u = url.clone();
    u.set_fragment(None);
    Some(u.to_string())
}

fn normalize_discovered_url(mut url: Url) -> Result<String> {
    url.set_fragment(None);

    let path = url.path().to_string();
    if path != "/" && path.ends_with('/') {
        url.set_path(path.trim_end_matches('/'));
    }

    Ok(url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_links_filters_same_domain_and_noise() {
        let html = r##"
            <a href="/about">About</a>
            <a href="https://www.casoon.de/services/">Services</a>
            <a href="mailto:hello@example.com">Mail</a>
            <a href="#contact">Fragment</a>
            <a href="https://external.example.org/">External</a>
        "##;

        let (internal_links, external_links) =
            extract_links("https://www.casoon.de", "www.casoon.de", html);
        assert_eq!(
            internal_links,
            vec![
                "https://www.casoon.de/about".to_string(),
                "https://www.casoon.de/services".to_string()
            ]
        );
        assert_eq!(
            external_links,
            vec!["https://external.example.org/".to_string()]
        );
    }

    #[test]
    fn test_extract_links_handles_quote_case_and_whitespace_variants() {
        let html = r##"
            <a href='/single'>single</a>
            <a HREF="/upper">upper-attr</a>
            <a   href = "/spaced"  >spaced</a>
            <a href=/unquoted>unquoted</a>
        "##;

        let (internal, _) = extract_links("https://www.casoon.de", "www.casoon.de", html);
        assert_eq!(
            internal,
            vec![
                "https://www.casoon.de/single".to_string(),
                "https://www.casoon.de/upper".to_string(),
                "https://www.casoon.de/spaced".to_string(),
                "https://www.casoon.de/unquoted".to_string(),
            ]
        );
    }

    #[test]
    fn test_extract_links_resolves_relative_paths() {
        let html = r##"<a href="services/web">rel</a><a href="../about">parent</a>"##;
        let (internal, _) =
            extract_links("https://www.casoon.de/leistungen/", "www.casoon.de", html);
        assert_eq!(
            internal,
            vec![
                "https://www.casoon.de/leistungen/services/web".to_string(),
                "https://www.casoon.de/about".to_string(),
            ]
        );
    }

    #[test]
    fn test_extract_links_honors_base_href() {
        let html = r##"
            <head><base href="https://www.casoon.de/de/"></head>
            <body><a href="kontakt">Kontakt</a></body>
        "##;
        // The page itself lives elsewhere; <base href> must drive resolution.
        let (internal, _) = extract_links("https://www.casoon.de/", "www.casoon.de", html);
        assert_eq!(
            internal,
            vec!["https://www.casoon.de/de/kontakt".to_string()]
        );
    }

    #[test]
    fn test_extract_links_ignores_non_anchor_href() {
        // Stylesheets/scripts must not be crawled as page links.
        let html = r##"
            <head>
                <link rel="stylesheet" href="/styles.css">
                <link rel="icon" href="/favicon.ico">
            </head>
            <body><a href="/real">Real</a></body>
        "##;
        let (internal, _) = extract_links("https://www.casoon.de", "www.casoon.de", html);
        assert_eq!(internal, vec!["https://www.casoon.de/real".to_string()]);
    }

    #[test]
    fn test_normalize_link_keeps_query_and_strips_fragment() {
        let url = normalize_link(
            "https://www.casoon.de",
            "www.casoon.de",
            "/seo-marketing/?ref=nav#hero",
        )
        .unwrap();
        assert_eq!(url, "https://www.casoon.de/seo-marketing?ref=nav");
    }

    #[test]
    fn test_normalize_link_rejects_other_hosts() {
        let url = normalize_link(
            "https://www.casoon.de",
            "www.casoon.de",
            "https://example.org/path",
        );
        assert!(url.is_none());
    }

    #[test]
    fn test_normalize_external_link_captures_external() {
        let url = normalize_external_link(
            "https://www.casoon.de",
            "www.casoon.de",
            "https://example.org/path#section",
        )
        .unwrap();
        assert_eq!(url, "https://example.org/path");
    }

    #[test]
    fn test_normalize_external_link_rejects_same_domain() {
        let url = normalize_external_link(
            "https://www.casoon.de",
            "www.casoon.de",
            "https://www.casoon.de/about",
        );
        assert!(url.is_none());
    }

    #[test]
    fn test_unique_internal_targets_deduplicates_across_pages() {
        let crawl = CrawlResult {
            seed_url: "https://www.casoon.de".to_string(),
            pages: vec![
                CrawlNode {
                    url: "https://www.casoon.de".to_string(),
                    depth: 0,
                    links_out: vec![
                        "https://www.casoon.de/about".to_string(),
                        "https://www.casoon.de/contact".to_string(),
                    ],
                    external_links_out: vec![],
                },
                CrawlNode {
                    url: "https://www.casoon.de/about".to_string(),
                    depth: 1,
                    links_out: vec!["https://www.casoon.de/contact".to_string()],
                    external_links_out: vec![],
                },
            ],
        };

        let targets = unique_internal_targets(&crawl);
        assert_eq!(
            targets,
            vec![
                "https://www.casoon.de/about".to_string(),
                "https://www.casoon.de/contact".to_string()
            ]
        );
    }

    #[test]
    fn external_targets_report_unchecked_count_above_cap() {
        let external_links_out: Vec<String> = (0..125)
            .map(|i| format!("https://ext-{i}.example/page"))
            .collect();
        let crawl = CrawlResult {
            seed_url: "https://example.com".to_string(),
            pages: vec![CrawlNode {
                url: "https://example.com".to_string(),
                depth: 0,
                links_out: vec![],
                external_links_out,
            }],
        };
        let (checked, unchecked) = unique_external_targets(&crawl);
        assert_eq!(checked.len(), MAX_EXTERNAL_LINK_CHECKS);
        assert_eq!(unchecked, 25);
    }

    #[test]
    fn robots_path_filter_blocks_disallowed_and_keeps_allowed() {
        let disallows = vec!["/admin/".to_string(), "/private".to_string()];
        let allows = vec!["/admin/public".to_string()];
        assert!(!path_allowed_by_robots(
            &Url::parse("https://example.com/admin/settings").unwrap(),
            &disallows,
            &allows
        ));
        assert!(path_allowed_by_robots(
            &Url::parse("https://example.com/admin/public").unwrap(),
            &disallows,
            &allows
        ));
        assert!(path_allowed_by_robots(
            &Url::parse("https://example.com/about").unwrap(),
            &disallows,
            &allows
        ));
    }
}
