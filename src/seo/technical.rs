//! Technical SEO analysis
//!
//! Checks HTTPS, canonical URLs, language, sitemap, robots.txt.

use super::issue::SeoIssue;
use super::{canonical, hreflang};
use chromiumoxide::cdp::js_protocol::runtime::EvaluateParams;
use chromiumoxide::Page;
use futures::stream::{self, StreamExt};
use reqwest::{redirect::Policy, Client, StatusCode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use tracing::{info, warn};

use crate::error::{AuditError, Result};

/// Technical SEO analysis results
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TechnicalSeo {
    /// URL uses HTTPS
    pub https: bool,
    /// Has canonical URL
    pub has_canonical: bool,
    /// Canonical URL value
    pub canonical_url: Option<String>,
    /// Has lang attribute
    pub has_lang: bool,
    /// Language value
    pub lang: Option<String>,
    /// Has robots meta
    pub has_robots_meta: bool,
    /// Robots meta content
    pub robots_meta: Option<String>,
    /// Has hreflang tags
    pub has_hreflang: bool,
    /// Hreflang values
    pub hreflang: Vec<HreflangTag>,
    /// x-default hreflang entry is present (only meaningful when has_hreflang is true)
    pub hreflang_has_x_default: bool,
    /// Page URL is not listed in its own hreflang set (only meaningful when has_hreflang is true)
    pub hreflang_missing_self_reference: bool,
    /// hreflang entries whose value is no valid language code (#939)
    #[serde(default)]
    pub hreflang_invalid_count: u32,
    /// Page appears to be part of a paginated archive/listing.
    pub pagination_detected: bool,
    /// `<link rel="prev">` target, if present.
    pub pagination_prev: Option<String>,
    /// `<link rel="next">` target, if present.
    pub pagination_next: Option<String>,
    /// Internal links that contain query parameters (crawl budget dilution risk)
    pub internal_links_with_query_params: u32,
    /// Word count on page
    pub word_count: u32,
    /// Internal links count
    pub internal_links: u32,
    /// External links count
    pub external_links: u32,
    /// Dofollow links (no nofollow/ugc/sponsored rel)
    pub dofollow_links: u32,
    /// Nofollow links (rel=nofollow/ugc/sponsored)
    pub nofollow_links: u32,
    /// Resolved paths of internal links (for inbound link computation in batch mode, capped at 500)
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub internal_link_targets: Vec<String>,
    /// Broken links found
    pub broken_links: Vec<String>,
    /// HTTP subresources referenced from an HTTPS page.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub mixed_content: Vec<MixedContentResource>,
    /// Progressive Web App manifest and service-worker signals.
    #[serde(default)]
    pub pwa: PwaAnalysis,
    /// Basic AMP conformance signals when AMP markup is present.
    #[serde(default)]
    pub amp: AmpAnalysis,
    /// Sensitive form transport, method, and credential-autocomplete checks.
    #[serde(default)]
    pub form_security: FormSecurityAnalysis,
    /// Visible text excerpt for topic analysis and redundancy checks
    pub text_excerpt: String,
    /// Where `text_excerpt` comes from: `main` (a single main landmark with
    /// at least 200 characters) or `body` (fallback, includes header and
    /// navigation). Empty in older reports.
    #[serde(default)]
    pub text_excerpt_source: String,
    /// Uses externally hosted Google Fonts assets
    pub uses_remote_google_fonts: bool,
    /// Matching Google Fonts assets or stylesheets
    pub google_fonts_sources: Vec<String>,
    /// Tracking cookies detected on the page
    pub tracking_cookies: Vec<TrackingCookie>,
    /// Cookie metadata from the browser cookie jar. Values are never
    /// collected. `None` when the cookie jar could not be read.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub cookie_inventory: Option<Vec<CookieInventoryItem>>,
    /// localStorage/sessionStorage keys detected on the page (values are never collected).
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub storage_items: Vec<StorageItem>,
    /// Tracking providers or signals detected from scripts/resources
    pub tracking_signals: Vec<String>,
    /// Cloudflare Zaraz detected
    pub zaraz: ZarazDetection,
    /// Favicon detected (<link rel="icon"> or apple-touch-icon)
    pub has_favicon: bool,
    /// www / non-www redirect check result
    #[serde(skip_serializing_if = "Option::is_none")]
    pub www_redirect: Option<WwwRedirectCheck>,
    /// The other host variant did not answer the probe (#899); `None` when it
    /// answered or the probe did not run.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub www_alternate_unanswered: Option<WwwAlternateUnanswered>,
    /// og:image is present without an og:image:alt description.
    pub og_image_missing_alt: bool,
    /// twitter:image is present without a twitter:image:alt description.
    pub twitter_image_missing_alt: bool,
    /// Issues found
    pub issues: Vec<SeoIssue>,
}

/// Result of the www ↔ non-www redirect check
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WwwRedirectCheck {
    /// The URL variant that was audited (primary)
    pub primary: String,
    /// The alternative variant (www ↔ non-www)
    pub alternative: String,
    /// HTTP status of the alternative's last answer: the redirect to the
    /// primary host, or the answer that does not lead there (redirects that
    /// stay on the alternative host are followed)
    pub alternative_status: u16,
    /// Does the alternative redirect (301/302/307/308) to the primary host?
    pub redirects_to_primary: bool,
    /// Does the page canonical point to the primary domain? None if no canonical.
    pub canonical_matches_primary: Option<bool>,
}

/// The other host variant (www ↔ non-www) was probed and gave no answer
/// (#899): no HTTP response, connection or TLS error, or no response within
/// the probe timeout. Recorded only for that measured outcome, never when the
/// probe itself could not run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WwwAlternateUnanswered {
    /// The URL variant that was audited (primary)
    pub primary: String,
    /// The alternative variant that did not answer
    pub alternative: String,
}

/// Tracking cookie detected on the page.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackingCookie {
    pub name: String,
    pub scope: String,
    pub provider: String,
}

/// Browser cookie metadata. Values are intentionally omitted.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CookieInventoryItem {
    pub name: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: Option<String>,
    pub session: bool,
    pub third_party: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

/// Browser storage key detected on the page. Values are intentionally omitted.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageItem {
    pub area: String,
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

/// Zaraz detection summary.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ZarazDetection {
    pub detected: bool,
    pub signals: Vec<String>,
}

/// Hreflang tag information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HreflangTag {
    pub lang: String,
    pub url: String,
}

/// HTTP subresource referenced by an HTTPS page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MixedContentResource {
    pub url: String,
    pub resource_type: String,
    pub blockable: bool,
}

/// Basic AMP markup signal analysis.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AmpAnalysis {
    pub detected: bool,
    pub canonical_present: bool,
    pub runtime_script_present: bool,
    pub boilerplate_present: bool,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub issues: Vec<String>,
}

/// Basic Progressive Web App signal analysis.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PwaAnalysis {
    pub manifest_url: Option<String>,
    /// Whether the linked manifest carries the required PWA fields; `None`
    /// when no manifest is linked or it could not be fetched.
    #[serde(default)]
    pub manifest_valid: Option<bool>,
    pub name: Option<String>,
    pub short_name: Option<String>,
    pub start_url: Option<String>,
    pub display: Option<String>,
    pub theme_color: Option<String>,
    pub icons_count: u32,
    pub has_maskable_icon: bool,
    pub service_worker_supported: bool,
    pub service_worker_controlled: bool,
    /// `None` when the registrations could not be read.
    #[serde(default)]
    pub service_worker_registrations: Option<u32>,
}

/// Sensitive form security analysis.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FormSecurityAnalysis {
    pub sensitive_forms: u32,
    pub insecure_transport_forms: u32,
    pub get_sensitive_forms: u32,
    pub password_autocomplete_issues: u32,
}

const fn technical_collector(
    id: &'static str,
    method: crate::contracts::collection::CollectionMethod,
) -> crate::contracts::collection::CollectorSpec {
    crate::contracts::collection::CollectorSpec {
        id,
        module: "seo",
        method,
        method_version: 1,
        scoring: false,
    }
}

/// Browser cookie jar (`Network.getCookies`); names and flags, never values.
pub(crate) static COOKIE_INVENTORY: crate::contracts::collection::CollectorSpec =
    technical_collector(
        "seo.cookie_inventory",
        crate::contracts::collection::CollectionMethod::Cdp,
    );
/// Same-origin link targets, checked with HEAD (GET fallback).
pub(crate) static BROKEN_LINKS: crate::contracts::collection::CollectorSpec =
    crate::contracts::collection::CollectorSpec {
        method_version: 2,
        ..technical_collector(
            "seo.broken_links",
            crate::contracts::collection::CollectionMethod::Http,
        )
    };
/// `navigator.serviceWorker.getRegistrations()`.
pub(crate) static SERVICE_WORKERS: crate::contracts::collection::CollectorSpec =
    technical_collector(
        "seo.service_worker_registrations",
        crate::contracts::collection::CollectionMethod::Cdp,
    );
/// The linked web app manifest.
pub(crate) static WEB_MANIFEST: crate::contracts::collection::CollectorSpec = technical_collector(
    "seo.web_manifest",
    crate::contracts::collection::CollectionMethod::Http,
);
/// HEAD of the www / non-www alternative host.
pub(crate) static WWW_REDIRECT: crate::contracts::collection::CollectorSpec = technical_collector(
    "seo.www_redirect",
    crate::contracts::collection::CollectionMethod::Http,
);

/// Technical SEO script (transport, canonical, lang, robots, …); the SEO
/// score reads it.
pub(crate) static TECHNICAL: crate::contracts::collection::CollectorSpec =
    crate::contracts::collection::CollectorSpec {
        id: "seo.technical",
        module: "seo",
        method: crate::contracts::collection::CollectionMethod::JavaScript,
        method_version: 1,
        scoring: true,
    };

/// Analyze technical SEO aspects
pub async fn analyze_technical_seo(
    page: &Page,
    url: &str,
    log: &crate::contracts::collection::CollectionLog,
) -> Result<TechnicalSeo> {
    info!("Analyzing technical SEO...");

    let js_code = include_str!("js/technical_signals.js");

    let parsed = serde_json::Value::Object(
        log.record(
            &TECHNICAL,
            crate::contracts::collection::evaluate_js::<crate::contracts::collection::JsObject>(
                page, js_code,
            )
            .await,
        )
        .into_result(&TECHNICAL)?,
    );
    let https = parsed["https"].as_bool().ok_or_else(|| {
        AuditError::CdpError("SEO collector omitted the final transport scheme".into())
    })?;

    let canonical_url = parsed["canonical"].as_str().map(String::from);
    let lang = parsed["lang"].as_str().map(String::from);
    let robots_meta = parsed["robots"].as_str().map(String::from);

    let hreflang: Vec<HreflangTag> = parsed["hreflang"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    Some(HreflangTag {
                        lang: v["lang"].as_str()?.to_string(),
                        url: v["url"].as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let hreflang_judgement = hreflang::judge(
        &parsed["hreflangAbsolute"],
        parsed["pageUrl"].as_str().unwrap_or(url),
    );
    let pagination_prev = parsed["paginationPrev"].as_str().map(String::from);
    let pagination_next = parsed["paginationNext"].as_str().map(String::from);
    let pagination_link_count = parsed["paginationLinkCount"].as_u64().unwrap_or(0) as u32;
    let pagination_anchor_count = parsed["paginationAnchorCount"].as_u64().unwrap_or(0) as u32;
    let pagination_detected =
        detect_pagination(url, pagination_link_count, pagination_anchor_count);
    let internal_links_with_query_params =
        parsed["internalLinksWithQueryParams"].as_u64().unwrap_or(0) as u32;

    let word_count = parsed["wordCount"].as_u64().unwrap_or(0) as u32;
    let internal_links = parsed["internalLinks"].as_u64().unwrap_or(0) as u32;
    let external_links = parsed["externalLinks"].as_u64().unwrap_or(0) as u32;
    let dofollow_links = parsed["dofollowLinks"].as_u64().unwrap_or(0) as u32;
    let nofollow_links = parsed["nofollowLinks"].as_u64().unwrap_or(0) as u32;
    let internal_link_targets = parse_string_array(&parsed["internalLinkTargets"]);
    let internal_link_check_targets = parse_string_array(&parsed["internalLinkCheckTargets"]);
    let text_excerpt = parsed["textExcerpt"].as_str().unwrap_or("").to_string();
    let text_excerpt_source = parsed["textExcerptSource"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let stylesheet_urls = parse_string_array(&parsed["stylesheetUrls"]);
    let script_urls = parse_string_array(&parsed["scriptUrls"]);
    let resource_urls = parse_string_array(&parsed["resourceUrls"]);
    let mixed_content = parse_mixed_content_resources(&parsed["mixedContentResources"]);
    let cookie_names = parse_string_array(&parsed["cookieNames"]);
    let storage_items = parse_storage_items(&parsed["storageItems"]);
    let has_zaraz_global = parsed["hasZarazGlobal"].as_bool().unwrap_or(false);
    let has_favicon = parsed["hasFavicon"].as_bool().unwrap_or(false);
    let has_og_image = parsed["hasOgImage"].as_bool().unwrap_or(false);
    let has_og_image_alt = parsed["hasOgImageAlt"].as_bool().unwrap_or(false);
    let has_twitter_image = parsed["hasTwitterImage"].as_bool().unwrap_or(false);
    let has_twitter_image_alt = parsed["hasTwitterImageAlt"].as_bool().unwrap_or(false);
    let web_manifest_url = parsed["webManifestUrl"].as_str().map(String::from);
    let theme_color = parsed["themeColor"].as_str().map(String::from);
    let service_worker_supported = parsed["serviceWorkerSupported"].as_bool().unwrap_or(false);
    let service_worker_controlled = parsed["serviceWorkerControlled"].as_bool().unwrap_or(false);
    let form_security = parse_form_security_analysis(&parsed["formSecurity"]);
    let amp = parse_amp_analysis(&parsed["amp"]);

    let google_fonts_sources =
        collect_google_fonts_sources(&stylesheet_urls, &resource_urls, &script_urls);
    let tracking_cookies: Vec<TrackingCookie> = cookie_names
        .iter()
        .filter_map(|name| classify_tracking_cookie(name))
        .collect();
    let cookie_inventory = log
        .record(&COOKIE_INVENTORY, collect_cookie_inventory(page, url).await)
        .into_value();
    let tracking_signals = collect_tracking_signals(
        &script_urls,
        &resource_urls,
        &tracking_cookies,
        cookie_inventory.as_deref().unwrap_or_default(),
        &storage_items,
    );
    let zaraz = detect_zaraz(
        &script_urls,
        &resource_urls,
        &tracking_cookies,
        has_zaraz_global,
    );
    // Links whose request failed are not reported as broken; the record
    // says the check is partial (#777).
    let broken_links = log
        .record(
            &BROKEN_LINKS,
            check_broken_internal_links(url, &internal_link_check_targets).await,
        )
        .into_value()
        .unwrap_or_default();
    let service_worker_registrations = log
        .record(
            &SERVICE_WORKERS,
            read_service_worker_registration_count(page).await,
        )
        .into_value();
    let manifest = log.record(
        &WEB_MANIFEST,
        match web_manifest_url.as_deref() {
            Some(manifest_url) => fetch_web_manifest(manifest_url).await,
            None => crate::contracts::collection::Collected::NotApplicable("no_manifest_linked"),
        },
    );
    let pwa = analyze_pwa(
        web_manifest_url,
        manifest,
        theme_color,
        service_worker_supported,
        service_worker_controlled,
        service_worker_registrations,
    );

    info!(
        "Technical SEO: HTTPS={}, canonical={}, lang={}, words={}, favicon={}, google_fonts={}, tracking_cookies={}, zaraz={}, pagination={}",
        https,
        canonical_url.is_some(),
        lang.is_some(),
        word_count,
        has_favicon,
        !google_fonts_sources.is_empty(),
        tracking_cookies.len(),
        zaraz.detected,
        pagination_detected
    );

    // www / non-www redirect check
    let (www_probe, www_alternate_unanswered) =
        check_www_redirect(url, canonical_url.as_deref()).await;
    let www_redirect = log.record(&WWW_REDIRECT, www_probe).into_value();

    let technical = TechnicalSeo {
        https,
        has_canonical: canonical_url.is_some(),
        canonical_url,
        has_lang: lang.is_some(),
        lang,
        has_robots_meta: robots_meta.is_some(),
        robots_meta,
        has_hreflang: !hreflang.is_empty(),
        hreflang,
        hreflang_has_x_default: hreflang_judgement.has_x_default,
        hreflang_missing_self_reference: hreflang_judgement.missing_self_reference,
        hreflang_invalid_count: hreflang_judgement.invalid_count,
        pagination_detected,
        pagination_prev,
        pagination_next,
        internal_links_with_query_params,
        word_count,
        internal_links,
        external_links,
        dofollow_links,
        nofollow_links,
        internal_link_targets,
        broken_links,
        mixed_content,
        pwa,
        amp,
        form_security,
        text_excerpt,
        text_excerpt_source,
        uses_remote_google_fonts: !google_fonts_sources.is_empty(),
        google_fonts_sources,
        tracking_cookies,
        cookie_inventory,
        storage_items,
        tracking_signals,
        zaraz,
        has_favicon,
        www_redirect,
        www_alternate_unanswered,
        og_image_missing_alt: has_og_image && !has_og_image_alt,
        twitter_image_missing_alt: has_twitter_image && !has_twitter_image_alt,
        issues: Vec::new(),
    };

    Ok(technical)
}

const NOT_APEX_OR_WWW: &str = "host_is_not_apex_or_www";

/// The audited URL and its www ↔ non-www counterpart. `None` for hosts that
/// have no such variant: IPs, localhost and subdomains other than `www.`.
fn alternate_host(url: &str) -> Option<(String, String)> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    let alt_host = match host.strip_prefix("www.") {
        Some(stripped) => stripped.to_string(),
        None => format!("www.{host}"),
    };
    // Only makes sense for plain domains; skip IPs, localhost, and subdomains
    if host.parse::<std::net::IpAddr>().is_ok() || host == "localhost" {
        return None;
    }
    let bare_host = host.strip_prefix("www.").unwrap_or(host);
    if bare_host.split('.').count() > 2 {
        return None;
    }
    let mut alt_url = parsed.clone();
    alt_url.set_host(Some(&alt_host)).ok()?;
    Some((url.to_string(), alt_url.as_str().to_string()))
}

/// Check whether the www ↔ non-www counterpart of `url` redirects to `url`
/// or serves its own content (duplicate). The second value is set only when
/// the probe ran and the variant gave no answer (#899): a probe that could
/// not run stays a gap of the collection, never a finding.
async fn check_www_redirect(
    url: &str,
    canonical: Option<&str>,
) -> (
    crate::contracts::collection::Collected<WwwRedirectCheck>,
    Option<WwwAlternateUnanswered>,
) {
    use crate::contracts::collection::{reason, Collected};
    let Some((primary, alternative)) = alternate_host(url) else {
        return (Collected::NotApplicable(NOT_APEX_OR_WWW), None);
    };
    let primary_host = url::Url::parse(&primary)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_string))
        .unwrap_or_default();

    let Ok(client) = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Mozilla/5.0 (compatible; AuditMySite/1.0)")
        .build()
    else {
        return (Collected::Failed(reason::HTTP_REQUEST_FAILED), None);
    };

    let (status, redirects_to_primary) =
        match follow_alternative_retrying(&client, &alternative, &primary_host).await {
            Ok(outcome) => outcome,
            Err(e) => {
                // The alternative host not answering is no measured status.
                tracing::debug!("www-redirect check failed for {}: {}", alternative, e);
                return (
                    Collected::Failed(reason::ALTERNATE_HOST_UNREACHABLE),
                    Some(WwwAlternateUnanswered {
                        primary,
                        alternative,
                    }),
                );
            }
        };

    (
        Collected::Measured(WwwRedirectCheck {
            primary,
            alternative,
            alternative_status: status,
            redirects_to_primary,
            canonical_matches_primary: canonical::matches_host(&primary_host, canonical),
        }),
        None,
    )
}

/// Redirects followed on the alternative host before its answer is judged.
const MAX_ALTERNATE_HOPS: usize = 5;

/// Where one answer of the alternative host leads.
#[derive(Debug, PartialEq, Eq)]
enum AlternateHop {
    /// A redirect onto the primary host.
    Primary,
    /// A redirect that stays on the alternative host (another path or scheme).
    Follow(url::Url),
    /// Any other answer: content, an error, or a redirect elsewhere.
    Final,
}

fn alternate_hop(
    current: &url::Url,
    status: u16,
    location: Option<&str>,
    primary_host: &str,
) -> AlternateHop {
    if !matches!(status, 301 | 302 | 307 | 308) {
        return AlternateHop::Final;
    }
    let Some(target) = location.and_then(|loc| current.join(loc).ok()) else {
        return AlternateHop::Final;
    };
    match target.host_str() {
        Some(host) if host == primary_host => AlternateHop::Primary,
        Some(host) if Some(host) == current.host_str() => AlternateHop::Follow(target),
        _ => AlternateHop::Final,
    }
}

/// Pause before the one retry of an alternative host that did not answer.
const ALTERNATE_RETRY_PAUSE: std::time::Duration = std::time::Duration::from_secs(1);

/// `follow_alternative`, asked a second time after an error: one dropped
/// connection or timeout must not stand as "the variant does not answer".
async fn follow_alternative_retrying(
    client: &reqwest::Client,
    alternative: &str,
    primary_host: &str,
) -> std::result::Result<(u16, bool), reqwest::Error> {
    match follow_alternative(client, alternative, primary_host).await {
        Ok(outcome) => Ok(outcome),
        Err(first) => {
            tracing::debug!("alternate host {alternative} failed once, retrying: {first}");
            tokio::time::sleep(ALTERNATE_RETRY_PAUSE).await;
            follow_alternative(client, alternative, primary_host).await
        }
    }
}

/// The alternative's last status and whether it leads to the primary host.
/// A server that refuses `HEAD` (405, 501) is asked again with `GET`.
async fn follow_alternative(
    client: &reqwest::Client,
    alternative: &str,
    primary_host: &str,
) -> std::result::Result<(u16, bool), reqwest::Error> {
    let mut current = url::Url::parse(alternative).expect("alternate_host builds a valid URL");
    let mut status = 0;
    for _ in 0..=MAX_ALTERNATE_HOPS {
        let mut response = client.head(current.clone()).send().await?;
        if matches!(response.status().as_u16(), 405 | 501) {
            response = client.get(current.clone()).send().await?;
        }
        status = response.status().as_u16();
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok());
        match alternate_hop(&current, status, location, primary_host) {
            AlternateHop::Primary => return Ok((status, true)),
            AlternateHop::Follow(next) => current = next,
            AlternateHop::Final => return Ok((status, false)),
        }
    }
    Ok((status, false))
}

fn parse_string_array(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_storage_items(value: &serde_json::Value) -> Vec<StorageItem> {
    let mut seen = BTreeSet::new();
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let area = item["area"].as_str()?.trim();
                    let key = item["key"].as_str()?.trim();
                    if area.is_empty() || key.is_empty() {
                        return None;
                    }
                    let dedupe_key = format!("{area}:{key}");
                    if !seen.insert(dedupe_key) {
                        return None;
                    }
                    let classified = classify_tracking_cookie(key);
                    let provider = classified.as_ref().map(|cookie| cookie.provider.clone());
                    Some(StorageItem {
                        area: area.to_string(),
                        key: key.to_string(),
                        category: provider
                            .as_deref()
                            .and_then(classify_tracking_provider_category),
                        provider,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_amp_analysis(value: &serde_json::Value) -> AmpAnalysis {
    let issues = value
        .get("issues")
        .and_then(|items| items.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str())
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();

    AmpAnalysis {
        detected: value
            .get("detected")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        canonical_present: value
            .get("canonicalPresent")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        runtime_script_present: value
            .get("runtimeScriptPresent")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        boilerplate_present: value
            .get("boilerplatePresent")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        issues,
    }
}

async fn collect_cookie_inventory(
    page: &Page,
    page_url: &str,
) -> crate::contracts::collection::Collected<Vec<CookieInventoryItem>> {
    let page_host = url::Url::parse(page_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_ascii_lowercase))
        .unwrap_or_default();

    let cookies = match page.get_cookies().await {
        Ok(cookies) => cookies,
        Err(e) => {
            warn!("cookie inventory collection failed: {}", e);
            return crate::contracts::collection::Collected::Failed(
                crate::contracts::collection::reason::CDP_COMMAND_FAILED,
            );
        }
    };

    let inventory = cookies
        .into_iter()
        .map(|cookie| {
            let domain = cookie.domain.trim_start_matches('.').to_ascii_lowercase();
            let third_party = !page_host.is_empty()
                && domain != page_host
                && !page_host.ends_with(&format!(".{domain}"));
            let classified = classify_tracking_cookie(&cookie.name);
            let provider = classified.as_ref().map(|cookie| cookie.provider.clone());
            CookieInventoryItem {
                category: provider
                    .as_deref()
                    .and_then(classify_tracking_provider_category),
                provider,
                name: cookie.name,
                domain: cookie.domain,
                path: cookie.path,
                secure: cookie.secure,
                http_only: cookie.http_only,
                same_site: cookie
                    .same_site
                    .as_ref()
                    .map(|same_site| same_site.as_ref().to_string()),
                session: cookie.session,
                third_party,
            }
        })
        .collect();
    crate::contracts::collection::Collected::Measured(inventory).empty_if(Vec::is_empty)
}

fn parse_mixed_content_resources(value: &serde_json::Value) -> Vec<MixedContentResource> {
    let mut seen = BTreeSet::new();
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let url = item["url"].as_str()?.trim();
                    if url.is_empty() || !seen.insert(url.to_string()) {
                        return None;
                    }
                    Some(MixedContentResource {
                        url: url.to_string(),
                        resource_type: item["type"]
                            .as_str()
                            .unwrap_or("resource")
                            .trim()
                            .to_string(),
                        blockable: item["blockable"].as_bool().unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_form_security_analysis(value: &serde_json::Value) -> FormSecurityAnalysis {
    FormSecurityAnalysis {
        sensitive_forms: value["sensitiveForms"].as_u64().unwrap_or(0) as u32,
        insecure_transport_forms: value["insecureTransportForms"].as_u64().unwrap_or(0) as u32,
        get_sensitive_forms: value["getSensitiveForms"].as_u64().unwrap_or(0) as u32,
        password_autocomplete_issues: value["passwordAutocompleteIssues"].as_u64().unwrap_or(0)
            as u32,
    }
}

/// `manifest` is the fetched manifest: a document that is not a JSON
/// object (or was answered with an error status) is a measured, invalid
/// manifest (`Value::Null`); a request that failed is no measurement and
/// leaves `manifest_valid` unset (#777).
fn analyze_pwa(
    manifest_url: Option<String>,
    manifest: crate::contracts::collection::Collected<serde_json::Value>,
    theme_color: Option<String>,
    service_worker_supported: bool,
    service_worker_controlled: bool,
    service_worker_registrations: Option<u32>,
) -> PwaAnalysis {
    let (Some(manifest_url), Some(manifest)) = (manifest_url.as_ref(), manifest.into_value())
    else {
        return PwaAnalysis {
            manifest_url,
            theme_color,
            service_worker_supported,
            service_worker_controlled,
            service_worker_registrations,
            ..PwaAnalysis::default()
        };
    };

    let icons = manifest["icons"].as_array().cloned().unwrap_or_default();
    let has_maskable_icon = icons.iter().any(|icon| {
        icon["purpose"]
            .as_str()
            .map(|purpose| purpose.split_whitespace().any(|part| part == "maskable"))
            .unwrap_or(false)
    });
    let manifest_theme_color = manifest["theme_color"].as_str().map(String::from);
    let display = manifest["display"].as_str().map(String::from);
    let start_url = manifest["start_url"].as_str().map(String::from);
    let name = manifest["name"].as_str().map(String::from);
    let short_name = manifest["short_name"].as_str().map(String::from);
    let manifest_valid = (name.is_some() || short_name.is_some())
        && start_url.is_some()
        && display.is_some()
        && !icons.is_empty()
        && (manifest_theme_color.is_some() || theme_color.is_some());

    PwaAnalysis {
        manifest_url: Some(manifest_url.clone()),
        manifest_valid: Some(manifest_valid),
        name,
        short_name,
        start_url,
        display,
        theme_color: manifest_theme_color.or(theme_color),
        icons_count: icons.len() as u32,
        has_maskable_icon,
        service_worker_supported,
        service_worker_controlled,
        service_worker_registrations,
    }
}

/// The manifest document. An error status or a body that is not JSON is a
/// measured result (the linked manifest is unusable: `Value::Null`); only a
/// request that did not complete is a failure.
async fn fetch_web_manifest(
    manifest_url: &str,
) -> crate::contracts::collection::Collected<serde_json::Value> {
    use crate::contracts::collection::{reason, Collected};
    let Ok(client) = Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .redirect(Policy::limited(4))
        .build()
    else {
        return Collected::Failed(reason::HTTP_REQUEST_FAILED);
    };
    let Ok(response) = client
        .get(manifest_url)
        .header("User-Agent", "auditmysite-pwa-checker/1.0")
        .send()
        .await
    else {
        return Collected::Failed(reason::HTTP_REQUEST_FAILED);
    };
    if !response.status().is_success() {
        return Collected::Measured(serde_json::Value::Null);
    }
    match response.text().await {
        Ok(body) => Collected::Measured(
            serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .filter(serde_json::Value::is_object)
                .unwrap_or(serde_json::Value::Null),
        ),
        Err(_) => Collected::Failed(reason::HTTP_REQUEST_FAILED),
    }
}

async fn read_service_worker_registration_count(
    page: &Page,
) -> crate::contracts::collection::Collected<u32> {
    use crate::contracts::collection::{reason, Collected};
    let expression = include_str!("js/service_worker_registrations.js");
    let Ok(params) = EvaluateParams::builder()
        .expression(expression.to_string())
        .await_promise(true)
        .build()
    else {
        return Collected::Failed(reason::CDP_COMMAND_FAILED);
    };
    match page
        .execute(params)
        .await
        .ok()
        .and_then(|result| result.result.result.value)
        .and_then(|value| value.as_u64())
    {
        Some(count) => Collected::Measured(count as u32),
        None => Collected::Failed(reason::EVALUATION_FAILED),
    }
}

/// Issue types that are an optional recommendation, not an SEO defect: they
/// stay in the JSON and the finding list (`outcome: review`, no score effect)
/// but the report does not list them among the technical SEO issues (#1258).
pub fn is_optional_hint(issue_type: &str) -> bool {
    issue_type == "pwa_missing_manifest"
}

/// Same-origin link targets that answer 404, 410 or with a server error. A
/// target that refuses the checker (login, bot protection, rate limit) is not
/// judged. A target whose request did not complete is no broken link; it
/// makes the check partial (#777).
async fn check_broken_internal_links(
    source_url: &str,
    targets: &[String],
) -> crate::contracts::collection::Collected<Vec<String>> {
    check_broken_internal_links_within(source_url, targets, LINK_CHECK_BUDGET).await
}

/// Wall-clock budget of the whole broken-link check. Per request the
/// timeout is 5 s for `HEAD` and again for `GET`; with up to 50 targets, 8 at
/// a time, a host that accepts nothing held the audit for over a minute
/// (7 waves x 10 s). Targets still open at the deadline count as unanswered.
const LINK_CHECK_BUDGET: std::time::Duration = std::time::Duration::from_secs(20);

async fn check_broken_internal_links_within(
    source_url: &str,
    targets: &[String],
    budget: std::time::Duration,
) -> crate::contracts::collection::Collected<Vec<String>> {
    use crate::contracts::collection::{reason, Collected};
    let Some(source_origin) = url_origin(source_url) else {
        return Collected::NotApplicable("no_http_origin");
    };
    let Ok(client) = Client::builder()
        .redirect(Policy::limited(6))
        .timeout(std::time::Duration::from_secs(5))
        .build()
    else {
        return Collected::Failed(reason::HTTP_REQUEST_FAILED);
    };

    let mut unique = BTreeSet::new();
    for target in targets {
        if url_origin(target).as_deref() == Some(source_origin.as_str()) {
            unique.insert(target.clone());
        }
    }
    if unique.is_empty() {
        return Collected::Empty(Vec::new());
    }

    let selected: Vec<String> = unique.into_iter().take(50).collect();
    let selected_count = selected.len();
    let mut pending = stream::iter(selected)
        .map(|target| {
            let client = client.clone();
            async move {
                let status = check_link_status(&client, &target).await;
                (target, status)
            }
        })
        .buffer_unordered(8);
    let deadline = tokio::time::Instant::now() + budget;
    let mut statuses: Vec<(String, LinkStatus)> = Vec::new();
    while let Ok(Some(result)) = tokio::time::timeout_at(deadline, pending.next()).await {
        statuses.push(result);
    }
    // Requests cut off by the deadline never answered.
    let cut_off = selected_count - statuses.len();
    let checked = selected_count;
    let unanswered = cut_off
        + statuses
            .iter()
            .filter(|(_, status)| matches!(status, LinkStatus::Unanswered))
            .count();
    let broken: Vec<String> = statuses
        .into_iter()
        .filter_map(|(target, status)| match status {
            LinkStatus::Broken(reason) => Some(format!("{target} ({reason})")),
            LinkStatus::Ok | LinkStatus::Refused | LinkStatus::Unanswered => None,
        })
        .collect();
    if unanswered == 0 {
        Collected::Measured(broken)
    } else if unanswered == checked {
        Collected::Failed(reason::HTTP_REQUEST_FAILED)
    } else {
        Collected::Partial {
            value: broken,
            gaps: vec!["link_request"],
        }
    }
}

enum LinkStatus {
    Ok,
    Broken(String),
    /// The server answered, but not whether the target exists: 401, 403, 405,
    /// 429 and every other client error except 404 and 410.
    Refused,
    /// Neither HEAD nor GET completed: nothing is known about the target.
    Unanswered,
}

async fn check_link_status(client: &Client, target: &str) -> LinkStatus {
    match client
        .head(target)
        .header("User-Agent", "auditmysite-link-checker/1.0")
        .send()
        .await
    {
        Ok(response) if response.status() != StatusCode::NOT_IMPLEMENTED => {
            match judge_link_status(response.status()) {
                LinkStatus::Refused => check_link_status_with_get(client, target).await,
                judged => judged,
            }
        }
        _ => check_link_status_with_get(client, target).await,
    }
}

fn judge_link_status(status: StatusCode) -> LinkStatus {
    match status.as_u16() {
        404 | 410 | 500.. => LinkStatus::Broken(format!("HTTP {}", status.as_u16())),
        400..=499 => LinkStatus::Refused,
        _ => LinkStatus::Ok,
    }
}

async fn check_link_status_with_get(client: &Client, target: &str) -> LinkStatus {
    match client
        .get(target)
        .header("User-Agent", "auditmysite-link-checker/1.0")
        .send()
        .await
    {
        Ok(response) => judge_link_status(response.status()),
        Err(_) => LinkStatus::Unanswered,
    }
}

fn url_origin(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    let port = parsed
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    Some(format!("{}://{}{}", parsed.scheme(), host, port))
}

fn detect_pagination(
    url: &str,
    pagination_container_count: u32,
    pagination_anchor_count: u32,
) -> bool {
    if pagination_container_count > 0 || pagination_anchor_count >= 2 {
        return true;
    }

    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };

    let has_page_query = parsed.query_pairs().any(|(key, value)| {
        matches!(key.as_ref(), "page" | "paged" | "p")
            && value.parse::<u32>().is_ok_and(|page| page > 1)
    });
    let has_page_path = parsed
        .path_segments()
        .map(|segments| {
            let items: Vec<_> = segments.collect();
            items
                .windows(2)
                .any(|pair| pair[0].eq_ignore_ascii_case("page") && pair[1].parse::<u32>().is_ok())
        })
        .unwrap_or(false);

    has_page_query || has_page_path
}

fn collect_google_fonts_sources(
    stylesheet_urls: &[String],
    resource_urls: &[String],
    script_urls: &[String],
) -> Vec<String> {
    let mut urls = BTreeSet::new();
    for url in stylesheet_urls
        .iter()
        .chain(resource_urls.iter())
        .chain(script_urls.iter())
    {
        if is_google_fonts_url(url) {
            urls.insert(url.to_string());
        }
    }
    urls.into_iter().collect()
}

fn is_google_fonts_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("fonts.googleapis.com") || lower.contains("fonts.gstatic.com")
}

pub(crate) fn classify_tracking_cookie(name: &str) -> Option<TrackingCookie> {
    let lower = name.trim().to_ascii_lowercase();
    let (scope, provider) = if lower.starts_with("_ga")
        || lower == "_gid"
        || lower == "_gat"
        || lower.starts_with("_gcl")
    {
        ("extern", "Google")
    } else if lower == "_fbp" || lower == "_fbc" || lower == "fr" {
        ("extern", "Meta")
    } else if lower.starts_with("_hj") {
        ("extern", "Hotjar")
    } else if lower == "hubspotutk" {
        ("extern", "HubSpot")
    } else if lower.starts_with("_pk_") || lower == "mtm_cookie_consent" {
        ("lokal", "Matomo")
    } else if lower.contains("zaraz") {
        ("lokal", "Cloudflare Zaraz")
    } else {
        return None;
    };

    Some(TrackingCookie {
        name: name.to_string(),
        scope: scope.to_string(),
        provider: provider.to_string(),
    })
}

pub(crate) fn classify_tracking_provider_category(provider: &str) -> Option<String> {
    let category = match provider {
        "Google" | "Matomo" | "Cloudflare Zaraz" => "analytics",
        "Meta" => "social",
        "Hotjar" | "HubSpot" => "marketing",
        _ => return None,
    };
    Some(category.to_string())
}

fn collect_tracking_signals(
    script_urls: &[String],
    resource_urls: &[String],
    tracking_cookies: &[TrackingCookie],
    cookie_inventory: &[CookieInventoryItem],
    storage_items: &[StorageItem],
) -> Vec<String> {
    let mut signals = BTreeSet::new();
    for url in script_urls.iter().chain(resource_urls.iter()) {
        if let Some(signal) = classify_tracking_url(url) {
            signals.insert(signal.to_string());
        }
    }
    for cookie in tracking_cookies {
        signals.insert(format!("{}-Cookie: {}", cookie.provider, cookie.name));
    }
    for cookie in cookie_inventory {
        if let Some(provider) = &cookie.provider {
            signals.insert(format_tracking_signal(
                provider,
                cookie.category.as_deref(),
                "Cookie",
                &cookie.name,
            ));
        }
    }
    for item in storage_items {
        if let Some(provider) = &item.provider {
            signals.insert(format!(
                "{} ({})",
                format_tracking_signal(provider, item.category.as_deref(), "Storage", &item.key),
                item.area
            ));
        }
    }
    signals.into_iter().collect()
}

fn format_tracking_signal(
    provider: &str,
    category: Option<&str>,
    signal_type: &str,
    name: &str,
) -> String {
    match category {
        Some(category) => format!("{provider} [{category}]-{signal_type}: {name}"),
        None => format!("{provider}-{signal_type}: {name}"),
    }
}

fn classify_tracking_url(url: &str) -> Option<&'static str> {
    let lower = url.to_ascii_lowercase();
    if lower.contains("/cdn-cgi/zaraz/") {
        Some("Cloudflare Zaraz")
    } else if lower.contains("googletagmanager.com")
        || lower.contains("google-analytics.com")
        || lower.contains("analytics.google.com")
    {
        Some("Google Analytics / Tag Manager")
    } else if lower.contains("connect.facebook.net") || lower.contains("facebook.com/tr") {
        Some("Meta Pixel")
    } else if lower.contains("static.cloudflareinsights.com") {
        Some("Cloudflare Web Analytics")
    } else if lower.contains("plausible.io") {
        Some("Plausible")
    } else if lower.contains("matomo") || lower.contains("/matomo.") || lower.contains("piwik") {
        Some("Matomo")
    } else {
        None
    }
}

fn detect_zaraz(
    script_urls: &[String],
    resource_urls: &[String],
    tracking_cookies: &[TrackingCookie],
    has_zaraz_global: bool,
) -> ZarazDetection {
    let mut signals = BTreeSet::new();
    if has_zaraz_global {
        signals.insert("window.zaraz".to_string());
    }
    for url in script_urls.iter().chain(resource_urls.iter()) {
        if url.to_ascii_lowercase().contains("/cdn-cgi/zaraz/") {
            signals.insert(url.clone());
        }
    }
    for cookie in tracking_cookies {
        if cookie.provider == "Cloudflare Zaraz" {
            signals.insert(format!("Cookie: {}", cookie.name));
        }
    }
    ZarazDetection {
        detected: !signals.is_empty(),
        signals: signals.into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seo::issues::technical::{
        collect as collect_technical_issues, collect_amp_issues, collect_form_security_issues,
        collect_pagination_issues, collect_pwa_issues,
    };
    use crate::taxonomy::Severity;

    #[test]
    fn test_technical_seo_default() {
        let tech = TechnicalSeo::default();
        assert!(!tech.https);
        assert!(!tech.has_canonical);
    }

    #[test]
    fn test_google_fonts_detection() {
        assert!(is_google_fonts_url(
            "https://fonts.googleapis.com/css2?family=Inter:wght@400;700&display=swap"
        ));
        assert!(is_google_fonts_url(
            "https://fonts.gstatic.com/s/inter/v20/font.woff2"
        ));
        assert!(!is_google_fonts_url("https://example.com/app.css"));
    }

    #[test]
    fn test_tracking_cookie_classification() {
        let google = classify_tracking_cookie("_ga").unwrap();
        assert_eq!(google.scope, "extern");
        assert_eq!(google.provider, "Google");

        let zaraz = classify_tracking_cookie("zarazExample").unwrap();
        assert_eq!(zaraz.scope, "lokal");
        assert_eq!(zaraz.provider, "Cloudflare Zaraz");

        assert!(classify_tracking_cookie("sessionid").is_none());
    }

    #[test]
    fn test_storage_items_are_inventory_only_and_feed_tracking_signals() {
        let value = serde_json::json!([
            {"area": "localStorage", "key": "_ga"},
            {"area": "localStorage", "key": "_ga"},
            {"area": "sessionStorage", "key": "app_state"}
        ]);

        let storage_items = parse_storage_items(&value);
        assert_eq!(storage_items.len(), 2);
        assert_eq!(storage_items[0].provider.as_deref(), Some("Google"));
        assert_eq!(storage_items[0].category.as_deref(), Some("analytics"));
        assert_eq!(storage_items[1].provider, None);

        let signals = collect_tracking_signals(&[], &[], &[], &[], &storage_items);
        assert!(signals
            .iter()
            .any(|signal| signal == "Google [analytics]-Storage: _ga (localStorage)"));
    }

    #[test]
    fn test_cookie_inventory_feeds_tracking_signals() {
        let cookie_inventory = vec![CookieInventoryItem {
            name: "_fbp".to_string(),
            domain: ".example.com".to_string(),
            path: "/".to_string(),
            secure: true,
            http_only: true,
            same_site: Some("Lax".to_string()),
            session: false,
            third_party: false,
            provider: Some("Meta".to_string()),
            category: Some("social".to_string()),
        }];

        let signals = collect_tracking_signals(&[], &[], &[], &cookie_inventory, &[]);
        assert!(signals
            .iter()
            .any(|signal| signal == "Meta [social]-Cookie: _fbp"));
    }

    #[test]
    fn test_zaraz_detection() {
        let zaraz = detect_zaraz(
            &["https://www.example.com/cdn-cgi/zaraz/s.js".to_string()],
            &[],
            &[],
            false,
        );
        assert!(zaraz.detected);
        assert_eq!(zaraz.signals.len(), 1);
    }

    #[test]
    fn test_zaraz_detection_does_not_false_positive_on_polish_word() {
        // Regression: "zaraz" ("right away" in Polish) must not be treated as
        // a Cloudflare Zaraz signal unless it appears on the actual
        // /cdn-cgi/zaraz/ path.
        let zaraz = detect_zaraz(
            &["https://example.pl/blog/zaraz-wracam-do-pracy".to_string()],
            &[],
            &[],
            false,
        );
        assert!(!zaraz.detected);
        assert!(zaraz.signals.is_empty());
    }

    #[test]
    fn test_classify_tracking_url_does_not_false_positive_on_polish_word() {
        assert_eq!(
            classify_tracking_url("https://example.pl/blog/zaraz-wracam-do-pracy"),
            None
        );
        assert_eq!(
            classify_tracking_url("https://example.com/cdn-cgi/zaraz/s.js"),
            Some("Cloudflare Zaraz")
        );
    }

    #[test]
    fn test_url_origin_preserves_scheme_host_and_port() {
        assert_eq!(
            url_origin("https://example.com:8443/path?x=1"),
            Some("https://example.com:8443".to_string())
        );
        assert_eq!(
            url_origin("http://localhost:3000/about"),
            Some("http://localhost:3000".to_string())
        );
        assert_eq!(url_origin("/relative"), None);
    }

    #[test]
    fn test_parse_mixed_content_resources_deduplicates() {
        let value = serde_json::json!([
            {"url": "http://cdn.example.com/app.js", "type": "script", "blockable": true},
            {"url": "http://cdn.example.com/app.js", "type": "script", "blockable": true},
            {"url": "http://cdn.example.com/photo.jpg", "type": "media", "blockable": false}
        ]);

        let resources = parse_mixed_content_resources(&value);

        assert_eq!(resources.len(), 2);
        assert_eq!(resources[0].resource_type, "script");
        assert!(resources[0].blockable);
        assert!(!resources[1].blockable);
    }

    #[test]
    fn test_collect_pwa_issues_missing_manifest() {
        let mut issues = Vec::new();
        collect_pwa_issues(&PwaAnalysis::default(), true, &mut issues);

        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].issue_type, "pwa_missing_manifest");
        assert_eq!(issues[0].severity, Severity::Low);
    }

    #[test]
    fn test_collect_pwa_issues_invalid_manifest() {
        let pwa = PwaAnalysis {
            manifest_url: Some("https://example.com/manifest.webmanifest".to_string()),
            manifest_valid: Some(false),
            service_worker_supported: true,
            service_worker_registrations: Some(0),
            ..PwaAnalysis::default()
        };
        let mut issues = Vec::new();
        collect_pwa_issues(&pwa, true, &mut issues);

        assert!(issues
            .iter()
            .any(|issue| issue.issue_type == "pwa_invalid_manifest"));
    }

    /// A manifest without a service worker is not reported: shipping a
    /// manifest for icons/theme color is ordinary, and does not make a site a
    /// PWA that owes anyone offline support.
    #[test]
    fn test_manifest_without_service_worker_is_not_an_issue() {
        let pwa = PwaAnalysis {
            manifest_url: Some("https://example.com/manifest.webmanifest".to_string()),
            manifest_valid: Some(true),
            service_worker_supported: true,
            service_worker_registrations: Some(0),
            ..PwaAnalysis::default()
        };
        let mut issues = Vec::new();
        collect_pwa_issues(&pwa, true, &mut issues);

        assert!(issues.is_empty(), "{issues:#?}");
    }

    #[test]
    fn test_parse_amp_analysis_and_collect_issues() {
        let value = serde_json::json!({
            "detected": true,
            "canonicalPresent": false,
            "runtimeScriptPresent": false,
            "boilerplatePresent": true,
            "issues": ["missing_canonical", "missing_amp_runtime"]
        });

        let amp = parse_amp_analysis(&value);
        assert!(amp.detected);
        assert!(!amp.canonical_present);
        assert_eq!(amp.issues.len(), 2);

        let mut issues = Vec::new();
        collect_amp_issues(&amp, true, &mut issues);
        assert!(issues
            .iter()
            .any(|issue| issue.issue_type == "amp_missing_canonical"));
        assert!(issues
            .iter()
            .any(|issue| issue.issue_type == "amp_missing_amp_runtime"));
    }

    #[test]
    fn test_collect_form_security_issues_flags_sensitive_get_and_http() {
        let form_security = FormSecurityAnalysis {
            sensitive_forms: 2,
            insecure_transport_forms: 1,
            get_sensitive_forms: 1,
            password_autocomplete_issues: 0,
        };
        let mut issues = Vec::new();

        collect_form_security_issues(&form_security, true, &mut issues);

        assert!(issues
            .iter()
            .any(|issue| issue.issue_type == "form_insecure_transport"
                && issue.severity == Severity::High));
        assert!(issues
            .iter()
            .any(|issue| issue.issue_type == "form_sensitive_get"
                && issue.severity == Severity::High));
    }

    #[test]
    fn test_collect_form_security_issues_flags_password_autocomplete() {
        let form_security = FormSecurityAnalysis {
            password_autocomplete_issues: 2,
            ..FormSecurityAnalysis::default()
        };
        let mut issues = Vec::new();

        collect_form_security_issues(&form_security, true, &mut issues);

        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].issue_type, "form_password_autocomplete");
        assert_eq!(issues[0].severity, Severity::Medium);
    }

    #[test]
    fn test_detect_pagination_from_url_patterns() {
        assert!(detect_pagination("https://example.com/blog/page/2/", 0, 0));
        assert!(detect_pagination("https://example.com/blog?page=3", 0, 0));
        assert!(detect_pagination("https://example.com/blog", 1, 0));
        assert!(detect_pagination("https://example.com/blog", 0, 2));
        assert!(!detect_pagination("https://example.com/blog", 0, 1));
        assert!(!detect_pagination("https://example.com/blog?page=1", 0, 0));
    }

    /// Absent rel=prev/next is not reported: Google stopped using the pair for
    /// indexing in 2019, so its absence is no longer an SEO defect.
    #[test]
    fn test_missing_pagination_rel_links_is_not_an_issue() {
        let mut issues = Vec::new();
        collect_pagination_issues(
            true,
            None,
            None,
            Some("https://example.com/blog/page/2/"),
            true,
            &mut issues,
        );

        assert!(issues.is_empty(), "{issues:#?}");
    }

    #[test]
    fn test_collect_pagination_issues_self_reference_and_duplicate() {
        let mut issues = Vec::new();
        collect_pagination_issues(
            true,
            Some("https://example.com/blog/page/2/#top"),
            Some("https://example.com/blog/page/2/"),
            Some("https://example.com/blog/page/2/"),
            true,
            &mut issues,
        );

        assert!(issues
            .iter()
            .any(|issue| issue.issue_type == "pagination_self_referential_rel_link"));
        assert!(issues
            .iter()
            .any(|issue| issue.issue_type == "pagination_duplicate_prev_next"));
    }

    #[test]
    fn test_collect_technical_issues_flags_missing_social_image_alt() {
        let technical = TechnicalSeo {
            og_image_missing_alt: true,
            twitter_image_missing_alt: true,
            https: true,
            has_lang: true,
            canonical_url: Some("https://example.com/".to_string()),
            word_count: 500,
            internal_links: 1,
            ..TechnicalSeo::default()
        };

        let issues = collect_technical_issues(&technical, true);

        assert!(issues
            .iter()
            .any(|issue| issue.issue_type == "og_image_missing_alt"
                && issue.severity == Severity::Low));
        assert!(issues
            .iter()
            .any(|issue| issue.issue_type == "twitter_image_missing_alt"
                && issue.severity == Severity::Low));
    }

    #[test]
    fn test_collect_technical_issues_no_finding_when_social_image_absent_or_alt_present() {
        let technical = TechnicalSeo {
            og_image_missing_alt: false,
            twitter_image_missing_alt: false,
            https: true,
            has_lang: true,
            canonical_url: Some("https://example.com/".to_string()),
            word_count: 500,
            internal_links: 1,
            ..TechnicalSeo::default()
        };

        let issues = collect_technical_issues(&technical, true);

        assert!(!issues
            .iter()
            .any(|issue| issue.issue_type == "og_image_missing_alt"));
        assert!(!issues
            .iter()
            .any(|issue| issue.issue_type == "twitter_image_missing_alt"));
    }
}

/// Counter-cases of [`TECHNICAL`] (#777).
#[cfg(test)]
pub(crate) fn counter_cases() {
    crate::contracts::collection::assert_js_contract::<crate::contracts::collection::JsObject>(
        serde_json::json!({"https": true}),
    );
    // A failed collection stops the module instead of yielding a default.
    assert!(
        crate::contracts::collection::Collected::<crate::contracts::collection::JsObject>::Failed(
            "x"
        )
        .into_result(&TECHNICAL)
        .is_err()
    );
}

/// Counter-cases of the technical SEO collectors (#777).
#[cfg(test)]
pub(crate) mod counter_cases {
    use super::*;
    use crate::contracts::collection::{reason, Collected, CollectionState};
    use crate::seo::issues::technical::{collect as collect_technical_issues, collect_pwa_issues};
    use crate::taxonomy::Severity;

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
            .block_on(f)
    }

    fn pwa_issue_types(manifest: Collected<serde_json::Value>, linked: bool) -> Vec<String> {
        let pwa = analyze_pwa(
            linked.then(|| "https://example.com/site.webmanifest".to_string()),
            manifest,
            None,
            true,
            false,
            Some(0),
        );
        let mut issues = Vec::new();
        collect_pwa_issues(&pwa, true, &mut issues);
        issues.into_iter().map(|i| i.issue_type).collect()
    }

    /// A manifest request that failed proves nothing about the manifest; an
    /// error status or invalid document is a measured invalid manifest.
    pub(crate) fn web_manifest() {
        assert!(pwa_issue_types(Collected::Failed(reason::HTTP_REQUEST_FAILED), true).is_empty());
        assert_eq!(
            pwa_issue_types(Collected::Measured(serde_json::Value::Null), true),
            vec!["pwa_invalid_manifest"]
        );
        assert_eq!(
            pwa_issue_types(Collected::NotApplicable("no_manifest_linked"), false),
            vec!["pwa_missing_manifest"]
        );
    }

    /// Unanswered link requests are no broken links; no same-origin target
    /// is a valid empty check.
    pub(crate) fn broken_links() {
        let refused = block_on(check_broken_internal_links(
            "http://127.0.0.1:9/",
            &[
                "http://127.0.0.1:9/a".to_string(),
                "http://127.0.0.1:9/b".to_string(),
            ],
        ));
        assert_eq!(refused.state(), CollectionState::Failed);
        assert!(refused.value().is_none());
        let empty = block_on(check_broken_internal_links(
            "https://example.com/",
            &["https://other.example/x".to_string()],
        ));
        assert_eq!(empty.state(), CollectionState::Empty);
        broken_links_budget();
        refused_links();
    }

    /// Only an answer that says so breaks a link: 404, 410 or a server error.
    /// A refused `HEAD` is asked again with `GET`; a target that refuses that
    /// as well (login, bot protection, rate limit) is not broken.
    fn refused_links() {
        use std::io::{BufRead, BufReader, Write};
        // Path: `/<HEAD status>/<GET status>`.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let source = format!("http://{}/", listener.local_addr().expect("addr"));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.expect("connection");
                let mut head = BufReader::new(stream.try_clone().expect("clone"))
                    .lines()
                    .map_while(std::result::Result::ok)
                    .take_while(|line| !line.is_empty());
                let request = head.next().unwrap_or_default();
                head.for_each(drop);
                let mut parts = request.split(['/', ' ']).filter(|p| !p.is_empty());
                let get = parts.next() == Some("GET");
                let status = parts.nth(usize::from(get)).unwrap_or("500").to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
            }
        });
        let check = |paths: &[&str]| {
            let targets: Vec<String> = paths.iter().map(|p| format!("{source}{p}")).collect();
            let checked = block_on(check_broken_internal_links(&source, &targets));
            assert_eq!(checked.state(), CollectionState::Measured);
            let mut broken = checked.into_value().expect("measured");
            broken.sort();
            broken
        };
        assert_eq!(
            check(&[
                "200/200", "401/401", "403/200", "403/403", "405/200", "405/405", "429/200",
                "429/429", "501/200",
            ]),
            Vec::<String>::new()
        );
        assert_eq!(
            check(&["403/404", "404/200", "405/500", "410/410", "501/501", "503/503"]),
            [
                "403/404 (HTTP 404)",
                "404/200 (HTTP 404)",
                "405/500 (HTTP 500)",
                "410/410 (HTTP 410)",
                "501/501 (HTTP 501)",
                "503/503 (HTTP 503)",
            ]
            .map(|entry| format!("{source}{entry}"))
        );
    }

    /// A host that accepts connections and never answers ends the check at
    /// its budget, not after every wave of per-request timeouts (7 waves x
    /// 10 s for 50 targets). Nothing answered: failed, not "no broken links".
    fn broken_links_budget() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let held = std::thread::spawn(move || {
            let mut streams = Vec::new();
            while let Ok((stream, _)) = listener.accept() {
                streams.push(stream);
                if streams.len() >= 64 {
                    break;
                }
            }
        });
        let source = format!("http://127.0.0.1:{port}/");
        let targets: Vec<String> = (0..24).map(|i| format!("{source}page-{i}")).collect();
        let started = std::time::Instant::now();
        let checked = block_on(check_broken_internal_links_within(
            &source,
            &targets,
            std::time::Duration::from_millis(800),
        ));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(4),
            "the check outlived its budget: {:?}",
            started.elapsed()
        );
        assert_eq!(checked.state(), CollectionState::Failed);
        assert!(checked.value().is_none());
        drop(held);
    }

    /// Local hosts have no www variant to compare.
    pub(crate) fn www_redirect() {
        for url in [
            "http://localhost/",
            "https://127.0.0.1/",
            "https://api.example.com/",
        ] {
            assert_eq!(
                block_on(check_www_redirect(url, None)).0.state(),
                CollectionState::NotApplicable,
                "{url}"
            );
        }
    }

    /// #899: the other host variant is derived for an apex or a `www.` host
    /// and for nothing else.
    pub(crate) fn alternate_host_variants() {
        let variant = |url: &str| alternate_host(url).map(|(_, alternative)| alternative);
        assert_eq!(
            variant("https://example.com/page"),
            Some("https://www.example.com/page".to_string())
        );
        assert_eq!(
            variant("https://www.example.com/page"),
            Some("https://example.com/page".to_string())
        );
        for url in [
            "http://localhost/",
            "https://127.0.0.1/",
            "https://shop.example.com/",
            "not a url",
        ] {
            assert_eq!(variant(url), None, "{url}");
        }
    }

    /// #899: a host variant that does not resolve is a probe that ran and got
    /// no answer (`.invalid` never resolves, RFC 6761), the one failure reason
    /// the finding is built from.
    pub(crate) fn unanswered_alternate_host() {
        let (probe, unanswered) = block_on(check_www_redirect("https://example.invalid/", None));
        assert!(
            matches!(probe, Collected::Failed(reason::ALTERNATE_HOST_UNREACHABLE)),
            "{:?}",
            probe.state()
        );
        assert_eq!(
            unanswered,
            Some(WwwAlternateUnanswered {
                primary: "https://example.invalid/".to_string(),
                alternative: "https://www.example.invalid/".to_string(),
            })
        );
        // Nothing to probe, nothing unanswered.
        assert_eq!(
            block_on(check_www_redirect("https://127.0.0.1/", None)).1,
            None
        );
    }

    /// One dropped connection is retried; the second answer counts.
    pub(crate) fn alternate_host_is_asked_twice() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            // First connection: dropped without an answer.
            drop(listener.accept().unwrap());
            // Second connection: a redirect onto the primary host.
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            stream
                .write_all(
                    b"HTTP/1.1 301 Moved Permanently\r\nLocation: http://primary.example/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
        });
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let outcome = block_on(follow_alternative_retrying(
            &client,
            &format!("http://127.0.0.1:{port}/"),
            "primary.example",
        ))
        .expect("the second attempt answers");
        assert_eq!(outcome, (301, true));
        server.join().unwrap();
    }

    /// The finding exists exactly for a recorded unanswered variant.
    pub(crate) fn unanswered_issue_follows_the_record() {
        let mut technical = TechnicalSeo::default();
        let types = |t: &TechnicalSeo| {
            collect_technical_issues(t, true)
                .into_iter()
                .filter(|i| i.issue_type == "www_alternate_unanswered")
                .map(|i| (i.severity, i.message))
                .collect::<Vec<_>>()
        };
        assert!(types(&technical).is_empty());
        technical.www_alternate_unanswered = Some(WwwAlternateUnanswered {
            primary: "https://example.com/".to_string(),
            alternative: "https://www.example.com/".to_string(),
        });
        let issues = types(&technical);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].0, Severity::Medium);
        assert!(
            issues[0].1.contains("https://www.example.com/"),
            "{}",
            issues[0].1
        );
        assert!(!issues[0].1.contains("HTTP 200"));
        // An answering variant (measured, redirecting) never raises it.
        technical.www_alternate_unanswered = None;
        technical.www_redirect = Some(WwwRedirectCheck {
            primary: "https://example.com/".to_string(),
            alternative: "https://www.example.com/".to_string(),
            alternative_status: 301,
            redirects_to_primary: true,
            canonical_matches_primary: None,
        });
        assert!(types(&technical).is_empty());
    }

    /// #939: a redirect counts when it lands on the primary host; redirects on
    /// the alternative host are followed, relative ones included, and a
    /// redirect to a third host is a final answer.
    pub(crate) fn alternate_hops() {
        let alt = url::Url::parse("https://www.example.com/page").unwrap();
        let hop = |status, location| alternate_hop(&alt, status, location, "example.com");
        assert_eq!(
            hop(301, Some("https://example.com/page")),
            AlternateHop::Primary
        );
        assert_eq!(
            hop(308, Some("/page/")),
            AlternateHop::Follow(url::Url::parse("https://www.example.com/page/").unwrap())
        );
        assert_eq!(
            hop(302, Some("https://other.example/")),
            AlternateHop::Final
        );
        assert_eq!(hop(301, None), AlternateHop::Final);
        assert_eq!(hop(200, None), AlternateHop::Final);
        assert_eq!(hop(404, Some("https://example.com/")), AlternateHop::Final);
    }

    /// #939: a variant that answers without leading to the primary host is
    /// one `www_no_redirect` finding; 200 reads as duplicate content, any
    /// other status names it.
    pub(crate) fn no_redirect_issue_by_status() {
        let issue = |status, redirects_to_primary| {
            let technical = TechnicalSeo {
                www_redirect: Some(WwwRedirectCheck {
                    primary: "https://example.com/".to_string(),
                    alternative: "https://www.example.com/".to_string(),
                    alternative_status: status,
                    redirects_to_primary,
                    canonical_matches_primary: Some(true),
                }),
                ..TechnicalSeo::default()
            };
            collect_technical_issues(&technical, true)
                .into_iter()
                .filter(|i| i.issue_type.starts_with("www_"))
                .map(|i| (i.issue_type, i.message))
                .collect::<Vec<_>>()
        };
        assert!(issue(301, true).is_empty());
        let duplicate = issue(200, false);
        assert_eq!(duplicate.len(), 1);
        assert!(duplicate[0].1.contains("HTTP 200"), "{}", duplicate[0].1);
        for status in [404, 503, 302] {
            let other = issue(status, false);
            assert_eq!(other.len(), 1);
            assert_eq!(other[0].0, "www_no_redirect");
            assert!(
                other[0].1.contains(&format!("HTTP {status}")),
                "{}",
                other[0].1
            );
            assert!(!other[0].1.contains("duplicate"), "{}", other[0].1);
        }
    }

    /// Unread browser state stays unset instead of reading "none".
    pub(crate) fn browser_state() {
        let cookies: Collected<Vec<CookieInventoryItem>> =
            Collected::Failed(reason::CDP_COMMAND_FAILED);
        assert!(cookies.into_value().is_none());
        let none: Collected<Vec<CookieInventoryItem>> =
            Collected::Measured(Vec::new()).empty_if(Vec::is_empty);
        assert_eq!(none.state(), CollectionState::Empty);
        let registrations: Collected<u32> = Collected::Failed(reason::EVALUATION_FAILED);
        let pwa = analyze_pwa(
            None,
            Collected::NotApplicable("no_manifest_linked"),
            None,
            true,
            false,
            registrations.into_value(),
        );
        assert_eq!(pwa.service_worker_registrations, None);
    }

    #[test]
    fn technical_collector_counter_cases() {
        web_manifest();
        broken_links();
        www_redirect();
        alternate_host_variants();
        unanswered_alternate_host();
        alternate_host_is_asked_twice();
        unanswered_issue_follows_the_record();
        alternate_hops();
        no_redirect_issue_by_status();
        browser_state();
    }
}
