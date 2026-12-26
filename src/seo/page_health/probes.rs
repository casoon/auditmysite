//! HTTP probes: redirects, custom 404, resource caching, content types
//! and URL canonicalization (the www variant is `technical::check_www_redirect`).

use tracing::debug;

use crate::contracts::collection::{
    reason, Collected, CollectionLog, CollectionMethod, CollectorSpec,
};

use super::{
    ContentTypeFinding, Custom404Check, PageHealthAnalysis, RedirectHop, ResourceCacheAudit,
    ResourceCacheFinding, UrlCanonicalizationCheck,
};

const fn http_probe(id: &'static str) -> CollectorSpec {
    CollectorSpec {
        id,
        module: "seo",
        method: CollectionMethod::Http,
        method_version: 1,
        scoring: false,
    }
}

pub(crate) static HEADERS: CollectorSpec = http_probe("seo.page_health.headers");
pub(crate) static REDIRECT_CHAIN: CollectorSpec = http_probe("seo.page_health.redirect_chain");
pub(crate) static CUSTOM_404: CollectorSpec = http_probe("seo.page_health.custom_404");
pub(crate) static RESOURCE_CACHE: CollectorSpec = http_probe("seo.page_health.resource_cache");
pub(crate) static URL_CANONICALIZATION: CollectorSpec =
    http_probe("seo.page_health.url_canonicalization");

/// Main-document response headers, as far as page health reads them.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct HeaderProbe {
    pub uses_http2: bool,
    pub compression: bool,
    pub cache_control: Option<String>,
    /// `ETag` or `Last-Modified`: a stored copy can be revalidated.
    pub has_validator: bool,
    pub server_timing_count: u32,
    pub charset_header: Option<String>,
}

pub(super) async fn run_http_probes(url: &str, a: &mut PageHealthAnalysis, log: &CollectionLog) {
    let Ok(parsed) = url::Url::parse(url) else {
        return;
    };
    let origin = format!("{}://{}", parsed.scheme(), parsed.host_str().unwrap_or(""));

    // Run all probes concurrently
    let probe_url = format!("{}/auditmysite-404-probe-xyz123", origin);
    let cache_probe_urls = a.resource_cache_probe_urls.clone();
    let (
        custom_404_result,
        url_canonicalization_result,
        header_result,
        redirect_chain,
        resource_cache,
    ) = tokio::join!(
        probe_custom_404(&probe_url),
        check_url_canonicalization(url),
        probe_headers(url),
        follow_redirect_chain(url),
        audit_resource_cache(&cache_probe_urls)
    );

    apply_http_probes(
        a,
        log.record(&CUSTOM_404, custom_404_result),
        log.record(&URL_CANONICALIZATION, url_canonicalization_result),
        log.record(&HEADERS, header_result),
        log.record(&REDIRECT_CHAIN, redirect_chain),
        log.record(&RESOURCE_CACHE, resource_cache),
    );
    debug!("Page-health probes for {} done", probe_url);
}

/// Fold the probe results into `a`. A probe that did not measure leaves its
/// fields unset (`None`): a failed request is no evidence of a missing
/// header or redirect (#777).
pub(super) fn apply_http_probes(
    a: &mut PageHealthAnalysis,
    custom_404_result: Collected<Custom404Check>,
    url_canonicalization_result: Collected<UrlCanonicalizationCheck>,
    header_result: Collected<HeaderProbe>,
    redirect_chain: Collected<Vec<(u16, String)>>,
    resource_cache: Collected<ResourceCacheAudit>,
) {
    // Soft 404: only record the probe status when the server actually returns
    // 200 for a non-existent URL (= soft 404 confirmed). A proper 404/301/etc.
    // response means everything is fine — leave soft_404_status as None so the
    // JSON field stays absent rather than showing a confusing non-200 code.
    if let Some(check) = custom_404_result.into_value() {
        a.is_soft_404 = check.status == 200;
        if a.is_soft_404 {
            a.soft_404_status = Some(check.status);
        }
        a.custom_404 = Some(check);
    }

    // Trailing-slash and http→https consistency (#542)
    a.url_canonicalization = url_canonicalization_result.into_value();

    // Redirect chain. A chain cut short by a failed hop is a lower bound.
    let hops: Vec<RedirectHop> = redirect_chain
        .into_value()
        .unwrap_or_default()
        .into_iter()
        .filter(|(status, _)| *status >= 300 && *status < 400)
        .map(|(status, url)| RedirectHop { status, url })
        .collect();
    a.redirect_count = hops.len() as u32;
    a.redirect_chain = hops;

    // HTTP headers
    if let Some(headers) = header_result.into_value() {
        a.uses_http2 = Some(headers.uses_http2);
        a.has_compression = Some(headers.compression);
        a.has_efficient_cache = headers
            .cache_control
            .as_deref()
            .is_some_and(|cc| is_document_cache_policy_efficient(cc, headers.has_validator));
        a.cache_control = headers.cache_control;
        a.server_timing_count = headers.server_timing_count;
        a.charset_header = headers.charset_header;
    }
    if document_timing_indicates_compression(a) {
        a.has_compression = Some(true);
    }
    // A failed cache probe checked nothing; `checked_resources` says so.
    a.resource_cache = resource_cache.into_value().unwrap_or_default();
}

/// Probe main page headers: HTTP version, compression, Cache-Control, Server-Timing, charset.
async fn probe_headers(url: &str) -> Collected<HeaderProbe> {
    let Ok(client) = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(5))
        .timeout(std::time::Duration::from_secs(10))
        .user_agent("auditmysite-probe/1.0")
        // reqwest's own gzip handling removes `Content-Encoding` from the
        // response, which is the header this probe reads: decode nothing and
        // name the encodings ourselves.
        .no_gzip()
        .build()
    else {
        return Collected::Failed(reason::HTTP_REQUEST_FAILED);
    };

    let Ok(resp) = client
        .get(url)
        .header(reqwest::header::ACCEPT_ENCODING, "gzip, br, zstd")
        .send()
        .await
    else {
        return Collected::Failed(reason::HTTP_REQUEST_FAILED);
    };
    let uses_http2 = matches!(
        resp.version(),
        reqwest::Version::HTTP_2 | reqwest::Version::HTTP_3
    );
    let headers = resp.headers();

    let compression = headers
        .get("content-encoding")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.contains("gzip") || v.contains("br") || v.contains("zstd"))
        .unwrap_or(false);

    let cache_control = headers
        .get("cache-control")
        .and_then(|v| v.to_str().ok())
        .map(String::from);

    let has_validator = headers.contains_key("etag") || headers.contains_key("last-modified");

    let server_timing_count = headers
        .get("server-timing")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(',').count() as u32)
        .unwrap_or(0);

    let charset_header = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.split(';')
                .skip(1)
                .find_map(|part| part.trim().strip_prefix("charset="))
                .map(|c| c.trim_matches('"').to_ascii_lowercase())
        });

    Collected::Measured(HeaderProbe {
        uses_http2,
        compression,
        cache_control,
        has_validator,
        server_timing_count,
        charset_header,
    })
}

/// Follow redirect chain manually, returning (status, url) pairs for each hop.
async fn follow_redirect_chain(url: &str) -> Collected<Vec<(u16, String)>> {
    let Ok(client) = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(5))
        .user_agent("auditmysite-probe/1.0")
        .build()
    else {
        return Collected::Failed(reason::HTTP_REQUEST_FAILED);
    };

    let mut chain = Vec::new();
    let mut current = url.to_string();

    for _ in 0..10 {
        let Ok(resp) = client.head(&current).send().await else {
            // The first request failing measured nothing; a later hop
            // failing leaves the chain as a lower bound.
            return if chain.is_empty() {
                Collected::Failed(reason::HTTP_REQUEST_FAILED)
            } else {
                Collected::Partial {
                    value: chain,
                    gaps: vec!["redirect_hop"],
                }
            };
        };
        let status = resp.status().as_u16();
        chain.push((status, current.clone()));
        if !(300..400).contains(&status) {
            break;
        }
        let Some(location) = resp.headers().get("location").and_then(|v| v.to_str().ok()) else {
            break;
        };
        current = if location.starts_with("http") {
            location.to_string()
        } else if let Ok(base) = url::Url::parse(&current) {
            match base.join(location) {
                Ok(u) => u.to_string(),
                Err(_) => break,
            }
        } else {
            break;
        };
    }
    Collected::Measured(chain)
}

/// Probe a known non-existent URL and classify status plus page customization.
///
/// Redirects are followed (up to 5 hops): a domain variant that 301s to the
/// canonical host is judged by the answer of its final target (#1223).
async fn probe_custom_404(url: &str) -> Collected<Custom404Check> {
    let Ok(client) = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(5))
        .timeout(std::time::Duration::from_secs(8))
        .user_agent("auditmysite-probe/1.0")
        .build()
    else {
        return Collected::Failed(reason::HTTP_REQUEST_FAILED);
    };

    let Ok(response) = client.get(url).send().await else {
        return Collected::Failed(reason::HTTP_REQUEST_FAILED);
    };
    let status = response.status().as_u16();
    let body = response.text().await.unwrap_or_default();

    Collected::Measured(Custom404Check {
        probe_url: url.to_string(),
        status,
        proper_status: matches!(status, 404 | 410),
        custom_page: looks_like_custom_404_page(&body),
    })
}

async fn audit_resource_cache(urls: &[String]) -> Collected<ResourceCacheAudit> {
    if urls.is_empty() {
        return Collected::Empty(ResourceCacheAudit::default());
    }

    let Ok(client) = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(3))
        .timeout(std::time::Duration::from_secs(5))
        .user_agent("auditmysite-cache-probe/1.0")
        .build()
    else {
        return Collected::Failed(reason::HTTP_REQUEST_FAILED);
    };

    let mut audit = ResourceCacheAudit::default();
    let mut seen = std::collections::BTreeSet::new();
    let (mut attempted, mut failed) = (0usize, 0usize);

    for url in urls
        .iter()
        .filter(|url| seen.insert((*url).clone()))
        .take(30)
    {
        attempted += 1;
        let Ok(response) = client.head(url).send().await else {
            failed += 1;
            continue;
        };
        if !response.status().is_success() {
            continue;
        }

        audit.checked_resources += 1;
        let headers = response.headers();
        let cache_control = headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let has_etag = headers.get("etag").is_some();
        let has_expires = headers.get("expires").is_some();
        let immutable = cache_control
            .as_deref()
            .map(|cc| cc.to_ascii_lowercase().contains("immutable"))
            .unwrap_or(false);

        if has_etag {
            audit.etag_resources += 1;
        }
        if has_expires {
            audit.expires_resources += 1;
        }
        if immutable {
            audit.immutable_resources += 1;
        }

        if let Some(expected) = expected_content_type_substring(url) {
            let actual = headers
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .map(String::from);
            let matches_expected = actual
                .as_deref()
                .map(|ct| ct.to_ascii_lowercase().contains(expected))
                .unwrap_or(false);
            if !matches_expected {
                if actual.is_none() {
                    audit.missing_content_type += 1;
                } else {
                    audit.incorrect_content_type += 1;
                }
                if audit.content_type_samples.len() < 5 {
                    audit.content_type_samples.push(ContentTypeFinding {
                        url: url.clone(),
                        expected: expected.to_string(),
                        actual,
                    });
                }
            }
        }

        if !is_static_cache_candidate(url) {
            continue;
        }

        audit.cacheable_resources += 1;
        let efficient = cache_control
            .as_deref()
            .map(is_cache_policy_efficient)
            .unwrap_or(false)
            || (has_expires && cache_control.is_none());

        if !efficient {
            audit.inefficient_resources += 1;
            if audit.samples.len() < 5 {
                audit.samples.push(ResourceCacheFinding {
                    url: url.clone(),
                    cache_control,
                    has_etag,
                    has_expires,
                    reason: cache_policy_reason(headers),
                });
            }
        }
    }

    // Requests that failed checked nothing: all of them failing is no
    // measurement, some of them failing a partial one.
    if failed == attempted {
        Collected::Failed(reason::HTTP_REQUEST_FAILED)
    } else if failed > 0 {
        Collected::Partial {
            value: audit,
            gaps: vec!["resource_request"],
        }
    } else {
        Collected::Measured(audit)
    }
}

pub(super) fn looks_like_custom_404_page(body: &str) -> bool {
    let normalized = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.len() < 400 {
        return false;
    }

    let lower = normalized.to_ascii_lowercase();
    let generic_markers = [
        "nginx",
        "apache",
        "iis",
        "not found",
        "the requested url was not found",
        "404 not found",
    ];
    let looks_generic =
        normalized.len() < 800 && generic_markers.iter().any(|marker| lower.contains(marker));

    !looks_generic
}

pub(super) fn is_static_cache_candidate(url: &str) -> bool {
    url::Url::parse(url)
        .ok()
        .and_then(|parsed| {
            parsed
                .path_segments()
                .and_then(|mut segments| segments.next_back().map(str::to_ascii_lowercase))
        })
        .map(|filename| {
            filename.ends_with(".js")
                || filename.ends_with(".mjs")
                || filename.ends_with(".css")
                || filename.ends_with(".woff")
                || filename.ends_with(".woff2")
                || filename.ends_with(".ttf")
                || filename.ends_with(".otf")
                || filename.ends_with(".png")
                || filename.ends_with(".jpg")
                || filename.ends_with(".jpeg")
                || filename.ends_with(".gif")
                || filename.ends_with(".webp")
                || filename.ends_with(".avif")
                || filename.ends_with(".svg")
        })
        .unwrap_or(false)
}

/// Substring expected in a correct Content-Type header for this URL's file
/// extension, or `None` when the extension isn't one we have an opinion on.
pub(super) fn expected_content_type_substring(url: &str) -> Option<&'static str> {
    let filename = url::Url::parse(url)
        .ok()?
        .path_segments()
        .and_then(|mut segments| segments.next_back().map(str::to_ascii_lowercase))?;

    if filename.ends_with(".js") || filename.ends_with(".mjs") {
        Some("javascript")
    } else if filename.ends_with(".css") {
        Some("css")
    } else if filename.ends_with(".json") {
        Some("json")
    } else if filename.ends_with(".svg") {
        Some("svg")
    } else if filename.ends_with(".png") {
        Some("png")
    } else if filename.ends_with(".jpg") || filename.ends_with(".jpeg") {
        Some("jpeg")
    } else if filename.ends_with(".gif") {
        Some("gif")
    } else if filename.ends_with(".webp") {
        Some("webp")
    } else if filename.ends_with(".avif") {
        Some("avif")
    } else if filename.ends_with(".woff") || filename.ends_with(".woff2") {
        Some("font")
    } else {
        None
    }
}

/// The same question for the HTML document (#1400). A document should not be
/// served stale: it names the hashed assets of its own deploy. `no-cache` or a
/// short lifetime is therefore fine as long as the stored copy can be
/// revalidated (`ETag` or `Last-Modified`), which costs a 304 instead of the
/// whole page. `no-store` stays a finding: nothing may be kept, so every visit
/// transfers the full document, and browsers may skip the back/forward cache.
pub(super) fn is_document_cache_policy_efficient(cache_control: &str, has_validator: bool) -> bool {
    if cache_control.to_ascii_lowercase().contains("no-store") {
        return false;
    }
    has_validator || is_cache_policy_efficient(cache_control)
}

/// Whether a static asset may be kept: `immutable` or at least one day.
pub(super) fn is_cache_policy_efficient(cache_control: &str) -> bool {
    let lower = cache_control.to_ascii_lowercase();
    if lower.contains("no-store") || lower.contains("no-cache") || lower.contains("max-age=0") {
        return false;
    }
    lower.contains("immutable")
        || max_cache_age_seconds(&lower).is_some_and(|seconds| seconds >= 86_400)
}

fn max_cache_age_seconds(cache_control: &str) -> Option<u64> {
    cache_control
        .split(',')
        .filter_map(|part| {
            let part = part.trim();
            let value = part
                .strip_prefix("max-age=")
                .or_else(|| part.strip_prefix("s-maxage="))?;
            value.parse::<u64>().ok()
        })
        .max()
}

fn cache_policy_reason(headers: &reqwest::header::HeaderMap) -> String {
    let cache_control = headers
        .get("cache-control")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if cache_control.is_empty() {
        return "missing Cache-Control".to_string();
    }
    if cache_control.to_ascii_lowercase().contains("no-store")
        || cache_control.to_ascii_lowercase().contains("no-cache")
    {
        return "explicitly disables caching".to_string();
    }
    "short or missing max-age/s-maxage".to_string()
}

/// Check trailing-slash and http→https redirect consistency (#542).
async fn check_url_canonicalization(url: &str) -> Collected<UrlCanonicalizationCheck> {
    const LOCAL_HOST: &str = "host_is_local_or_ip";
    let Some(parsed) = url::Url::parse(url).ok().filter(|p| p.host_str().is_some()) else {
        return Collected::NotApplicable(LOCAL_HOST);
    };
    let host = parsed.host_str().unwrap_or_default();

    // Skip IPs and localhost — canonicalization redirects aren't meaningful there.
    if host == "localhost" || host.parse::<std::net::IpAddr>().is_ok() {
        return Collected::NotApplicable(LOCAL_HOST);
    }

    let Ok(client) = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(8))
        .user_agent("auditmysite-probe/1.0")
        .build()
    else {
        return Collected::Failed(reason::HTTP_REQUEST_FAILED);
    };
    let mut gaps = Vec::new();

    let path = parsed.path();
    let trailing_slash_variant_url = if path.is_empty() || path == "/" {
        // Root path: a trailing slash is unambiguous, nothing to compare.
        None
    } else {
        let mut variant = parsed.clone();
        if let Some(stripped) = path.strip_suffix('/') {
            variant.set_path(stripped);
        } else {
            variant.set_path(&format!("{path}/"));
        }
        Some(variant)
    };

    let (trailing_slash_variant_status, trailing_slash_inconsistent) =
        if let Some(variant_url) = &trailing_slash_variant_url {
            let (orig_resp, variant_resp) = tokio::join!(
                client.head(url).send(),
                client.head(variant_url.as_str()).send()
            );
            match (orig_resp, variant_resp) {
                (Ok(orig), Ok(variant)) => {
                    let variant_status = variant.status().as_u16();
                    // Both variants answering 200 independently means neither
                    // redirects to a single canonical form — a duplicate-content
                    // risk. A 30x on either side (redirecting to the other) is
                    // the expected, consistent case.
                    let inconsistent = orig.status().as_u16() == 200 && variant_status == 200;
                    (Some(variant_status), Some(inconsistent))
                }
                _ => {
                    gaps.push("trailing_slash");
                    (None, None)
                }
            }
        } else {
            (None, None)
        };

    let (http_status, http_to_https_missing) = if parsed.scheme() == "https" {
        let mut http_variant = parsed.clone();
        if http_variant.set_scheme("http").is_ok() {
            // An http:// variant that does not answer is no evidence of a
            // missing redirect: nothing was measured (#777).
            match client.head(http_variant.as_str()).send().await {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let location = resp
                        .headers()
                        .get("location")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default();
                    let redirects_to_https =
                        matches!(status, 301 | 302 | 307 | 308) && location.starts_with("https://");
                    (Some(status), Some(!redirects_to_https))
                }
                Err(_) => {
                    gaps.push("http_variant");
                    (None, None)
                }
            }
        } else {
            // Scheme swap failed (should not happen for https → http, both
            // are special schemes with defined ports) — skip rather than
            // probe the unchanged https URL and misreport it as a missing
            // HTTP→HTTPS redirect.
            (None, None)
        }
    } else {
        (None, None)
    };

    let check = UrlCanonicalizationCheck {
        trailing_slash_variant_status,
        trailing_slash_inconsistent,
        http_status,
        http_to_https_missing,
    };
    let attempted =
        usize::from(trailing_slash_variant_url.is_some()) + usize::from(parsed.scheme() == "https");
    if gaps.is_empty() {
        Collected::Measured(check)
    } else if gaps.len() == attempted {
        Collected::Failed(reason::HTTP_REQUEST_FAILED)
    } else {
        Collected::Partial { value: check, gaps }
    }
}

pub(super) fn document_timing_indicates_compression(a: &PageHealthAnalysis) -> bool {
    let (Some(transfer), Some(decoded)) = (a.document_transfer_bytes, a.document_decoded_bytes)
    else {
        return false;
    };
    decoded > 0 && transfer > 0 && (transfer as f64) < (decoded as f64 * 0.8)
}

/// Counter-cases of the page-health HTTP probes (#777): a probe that did not
/// measure produces no issue; the same probe measuring the defect does.
#[cfg(test)]
pub(crate) mod counter_cases {
    use super::*;
    use crate::seo::issues::page_health::collect as collect_issues;

    fn issue_types(a: &PageHealthAnalysis) -> Vec<String> {
        collect_issues(a, true)
            .into_iter()
            .map(|i| i.issue_type)
            .collect()
    }

    fn applied(
        headers: Collected<HeaderProbe>,
        canonical: Collected<UrlCanonicalizationCheck>,
    ) -> PageHealthAnalysis {
        let mut a = PageHealthAnalysis {
            dom_node_count: 10,
            has_doctype: true,
            ..Default::default()
        };
        apply_http_probes(
            &mut a,
            Collected::Failed(reason::HTTP_REQUEST_FAILED),
            canonical,
            headers,
            Collected::Failed(reason::HTTP_REQUEST_FAILED),
            Collected::Failed(reason::HTTP_REQUEST_FAILED),
        );
        a
    }

    const PROBE_ISSUES: [&str; 3] = [
        "http1_only",
        "missing_compression",
        "http_not_redirected_to_https",
    ];

    fn failed<T>() -> Collected<T> {
        Collected::Failed(reason::HTTP_REQUEST_FAILED)
    }

    /// Every probe failing: none of the transport issues appears, and the
    /// fields stay unset instead of reading "no".
    pub(crate) fn transport_failure() {
        let a = applied(failed(), failed());
        let issues = issue_types(&a);
        for issue in PROBE_ISSUES {
            assert!(
                !issues.iter().any(|i| i == issue),
                "{issue} from a failed probe"
            );
        }
        assert_eq!(a.uses_http2, None);
        assert_eq!(a.has_compression, None);
        assert!(a.url_canonicalization.is_none());
        assert_eq!(a.redirect_count, 0);
        assert_eq!(a.resource_cache.checked_resources, 0);
    }

    /// Measured defects are reported.
    pub(crate) fn measured_defects() {
        let a = applied(
            Collected::Measured(HeaderProbe {
                uses_http2: false,
                compression: false,
                cache_control: None,
                has_validator: false,
                server_timing_count: 0,
                charset_header: None,
            }),
            Collected::Measured(UrlCanonicalizationCheck {
                trailing_slash_variant_status: None,
                trailing_slash_inconsistent: None,
                http_status: Some(200),
                http_to_https_missing: Some(true),
            }),
        );
        let issues = issue_types(&a);
        for issue in PROBE_ISSUES {
            assert!(
                issues.iter().any(|i| i == issue),
                "{issue} missing: {issues:?}"
            );
        }
    }

    /// A partial canonicalization check reports only what it measured.
    pub(crate) fn partial_result() {
        let a = applied(
            failed(),
            Collected::Partial {
                value: UrlCanonicalizationCheck {
                    trailing_slash_variant_status: Some(200),
                    trailing_slash_inconsistent: Some(true),
                    http_status: None,
                    http_to_https_missing: None,
                },
                gaps: vec!["http_variant"],
            },
        );
        let issues = issue_types(&a);
        assert!(issues.iter().any(|i| i == "trailing_slash_inconsistent"));
        assert!(!issues.iter().any(|i| i == "http_not_redirected_to_https"));
    }

    /// No resources to probe is a valid empty measurement.
    pub(crate) fn valid_empty() {
        let audit = tokio_test_block_on(audit_resource_cache(&[]));
        assert_eq!(
            audit.state(),
            crate::contracts::collection::CollectionState::Empty
        );
    }

    fn tokio_test_block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime")
            .block_on(f)
    }

    /// Non-applicable hosts are no failure.
    pub(crate) fn not_applicable() {
        let canonical = tokio_test_block_on(check_url_canonicalization("http://localhost/"));
        assert_eq!(
            canonical.state(),
            crate::contracts::collection::CollectionState::NotApplicable
        );
    }

    /// The header probe offers HTTP/2 in its TLS handshake. Without it the
    /// server can only answer HTTP/1.1 and `http1_only` fires on every
    /// HTTP/2 site (#1191): the ALPN list of the ClientHello must name `h2`.
    #[tokio::test]
    async fn header_probe_offers_http2() {
        use tokio::io::AsyncReadExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();
        // Bounded: a client that never connects must fail the test within
        // seconds, not leave `accept()` waiting for hours (seen in a pre-push
        // run under load).
        let wait = std::time::Duration::from_secs(10);
        let server = tokio::spawn(async move {
            let Ok(Ok((mut socket, _))) = tokio::time::timeout(wait, listener.accept()).await
            else {
                return Vec::new();
            };
            let mut hello = vec![0u8; 4096];
            let n = tokio::time::timeout(wait, socket.read(&mut hello))
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or(0);
            hello.truncate(n);
            hello
        });
        let _ = probe_headers(&format!("https://127.0.0.1:{port}/")).await;
        let hello = server.await.expect("server");
        // ALPN protocol entries are length-prefixed: 0x02 "h2".
        assert!(
            hello.windows(3).any(|w| w == b"\x02h2"),
            "ClientHello offers no h2 in ALPN (empty: the client did not connect within {wait:?})"
        );
    }

    /// The header probe reports `Content-Encoding` of a compressed answer.
    /// reqwest's automatic gzip handling strips that header, so the probe saw
    /// no compression on every gzip site and `has_compression` rested on the
    /// browser's transfer/decoded size ratio alone, which is empty whenever the
    /// document comes from the browser cache (e.g. with `Cache-Control: max-age`).
    #[tokio::test]
    async fn header_probe_sees_content_encoding() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();
        tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let mut buf = vec![0u8; 4096];
            let n = socket.read(&mut buf).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
            // Compressed only for a client that asks for it, as real servers do.
            let encoding = if request.contains("accept-encoding: gzip") {
                "Content-Encoding: gzip\r\n"
            } else {
                ""
            };
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n{encoding}Content-Length: 4\r\nConnection: close\r\n\r\nbody"
            );
            let _ = socket.write_all(response.as_bytes()).await;
        });
        let Collected::Measured(probe) = probe_headers(&format!("http://127.0.0.1:{port}/")).await
        else {
            panic!("probe should be measured");
        };
        assert!(probe.compression, "Content-Encoding: gzip must be seen");
    }

    /// Tiny HTTP server: `/probe` redirects (301) to `/final`, which answers
    /// with `final_status` and a body. Returns the base URL.
    async fn redirecting_server(final_status: &'static str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buf[..n]).to_string();
                    let response = if request.starts_with("GET /probe") {
                        format!(
                            "HTTP/1.1 301 Moved Permanently\r\nLocation: http://127.0.0.1:{port}/final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        )
                    } else {
                        let body = "<html><body>page</body></html>";
                        format!(
                            "HTTP/1.1 {final_status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                    };
                    let _ = socket.write_all(response.as_bytes()).await;
                });
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    /// A redirect that ends in 404/410 is a proper not-found answer (#1223).
    #[tokio::test]
    async fn custom_404_probe_follows_redirect_to_404() {
        for status in ["404 Not Found", "410 Gone"] {
            let base = redirecting_server(status).await;
            let url = format!("{base}/probe");
            let Collected::Measured(check) = probe_custom_404(&url).await else {
                panic!("probe should be measured");
            };
            assert!(check.proper_status, "{status}");
            assert_eq!(check.status.to_string(), status[..3]);
            assert_eq!(check.probe_url, url, "probe url stays the requested one");
        }
    }

    /// A redirect that ends in 200 stays a soft 404 finding (#1223).
    #[tokio::test]
    async fn custom_404_probe_redirect_to_200_is_soft_404() {
        let base = redirecting_server("200 OK").await;
        let url = format!("{base}/probe");
        let Collected::Measured(check) = probe_custom_404(&url).await else {
            panic!("probe should be measured");
        };
        assert_eq!(check.status, 200);
        assert!(!check.proper_status);
        assert_eq!(check.probe_url, url);
        let a = PageHealthAnalysis {
            custom_404: Some(check),
            ..Default::default()
        };
        assert!(issue_types(&a).contains(&"custom_404_invalid_status".to_string()));
    }

    /// A request failure is no measurement.
    #[tokio::test]
    async fn custom_404_probe_request_failure_is_failed() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        drop(listener);
        let result = probe_custom_404(&format!("http://127.0.0.1:{port}/probe")).await;
        assert!(matches!(result, Collected::Failed(_)));
    }

    #[test]
    fn page_health_probe_counter_cases() {
        transport_failure();
        measured_defects();
        partial_result();
        valid_empty();
        not_applicable();
    }
}
