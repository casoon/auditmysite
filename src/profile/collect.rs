//! Network and browser side of the site profile (#1291): reads the sitemap,
//! loads the sample pages one after another in one browser and hands the
//! observations to [`assemble`](super::assemble).

use serde::Deserialize;
use tracing::{info, warn};
use web_checks::site_structure::Date;

use super::{assemble, base_path_of, sample_urls, Observed, PageObservation, Run, SiteProfile};
use crate::audit::parse_sitemap_entries;
use crate::browser::{BrowserManager, BrowserOptions};
use crate::contracts::collection::{evaluate_js_value, Collected};
use crate::error::Result;

const PAGE_SIGNALS_JS: &str = include_str!("js/page_signals.js");

/// How long the scroll pass waits for the lazy images of one page in total.
const LAZY_IMAGE_BUDGET_MS: u64 = 4_000;

fn lazy_images_script() -> String {
    include_str!("js/load_lazy_images.js")
        .replace("__BUDGET_MS__", &LAZY_IMAGE_BUDGET_MS.to_string())
}

/// What the page script returns (`js/page_signals.js`).
#[derive(Debug, Deserialize)]
struct PageScript {
    generators: Vec<String>,
    assets: Vec<String>,
    feeds: u32,
    jsonld: Vec<String>,
    images: u32,
    /// `loading="lazy"` images not complete when the page was read.
    lazy_pending: u32,
    text_chars: u64,
}

/// What a profile run is given.
pub(crate) struct ProfileRequest<'a> {
    pub url: &'a str,
    pub sitemap: &'a str,
    pub sample: usize,
    pub browser: BrowserOptions,
}

/// Profiles the site: the whole sitemap, then the sample in the browser.
/// `progress` is called before each sample page with its position, the
/// sample size and the URL.
pub(crate) async fn profile_site(
    request: ProfileRequest<'_>,
    progress: &(dyn Fn(usize, usize, &str) + Sync),
) -> Result<SiteProfile> {
    let entries = parse_sitemap_entries(request.sitemap).await?;
    let base_path = base_path_of(request.url);
    let (method, urls) = sample_urls(&entries, &base_path, request.sample);
    info!(
        "Profile: {} sitemap entries, sample of {} ({})",
        entries.len(),
        urls.len(),
        method.as_str()
    );

    let mut pages = Vec::with_capacity(urls.len());
    if !urls.is_empty() {
        let manager = BrowserManager::with_options(request.browser).await?;
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(crate::error::AuditError::HttpError)?;
        for (i, url) in urls.iter().enumerate() {
            progress(i + 1, urls.len(), url);
            let outcome = observe(&manager, &client, url).await;
            if let Err(error) = &outcome {
                warn!("Profile: {} not read: {}", url, error);
            }
            pages.push(PageObservation {
                url: url.clone(),
                outcome,
            });
        }
        manager.close().await?;
    }

    let today = chrono::Utc::now().date_naive();
    let today = {
        use chrono::Datelike;
        Date::new(today.year(), today.month(), today.day())
            .expect("chrono yields a valid calendar date")
    };
    Ok(assemble(
        &Run {
            url: request.url,
            sitemap: request.sitemap,
            base_path: &base_path,
            today,
            requested: request.sample,
        },
        &entries,
        method,
        &pages,
    ))
}

/// Loads one page in its own tab and reads its signals. A page that does not
/// load or whose script does not answer is a failure with its reason; the
/// response headers and the byte measurement are optional parts.
async fn observe(
    manager: &BrowserManager,
    client: &reqwest::Client,
    url: &str,
) -> std::result::Result<Observed, String> {
    let page = manager.new_page().await.map_err(|e| e.to_string())?;
    let result = async {
        manager
            .navigate(&page, url)
            .await
            .map_err(|e| e.to_string())?;
        let script = match evaluate_js_value::<PageScript>(&page, PAGE_SIGNALS_JS).await {
            Collected::Measured(v) | Collected::Empty(v) | Collected::Partial { value: v, .. } => v,
            Collected::Failed(r) | Collected::Unsupported(r) | Collected::NotApplicable(r) => {
                return Err(format!("page script: {r}"));
            }
        };
        let in_page = crate::tech_stack::detect_technologies(&page)
            .await
            .into_value()
            .unwrap_or_default()
            .into_iter()
            .map(|t| t.name)
            .collect();
        // After the page script, so `images` counts the page as served; before
        // the byte measurement, so lazy images are in it.
        // A pass that fails loads none: the pending images count as not loaded.
        let loaded = load_lazy_images(&page).await.unwrap_or(0);
        let lazy_images = (script.lazy_pending, loaded.min(script.lazy_pending));
        let bytes = crate::performance::content_weight::analyze_content_weight(&page)
            .await
            .into_value()
            .map(|w| (w.total_bytes, w.breakdown.images.bytes));
        Ok(Observed {
            generators: script.generators,
            asset_urls: script.assets,
            headers: Vec::new(),
            in_page,
            feeds: script.feeds,
            jsonld: script.jsonld,
            images: script.images,
            lazy_images,
            text_chars: script.text_chars,
            bytes,
        })
    }
    .await;
    let _ = page.close().await;
    let mut observed = result?;
    // The headers of the document as a plain HTTP client gets them, the way
    // the security module reads them (`HEAD`, else `GET`).
    if let Some((headers, _)) = crate::security::fetch_headers(client, url)
        .await
        .into_value()
    {
        observed.headers = headers
            .iter()
            .filter_map(|(n, v)| Some((n.as_str().to_string(), v.to_str().ok()?.to_string())))
            .collect();
    }
    Ok(observed)
}

/// Scrolls the lazy images of the page into view and waits for them, at most
/// [`LAZY_IMAGE_BUDGET_MS`]: how many of them loaded, `None` when the script
/// did not answer.
async fn load_lazy_images(page: &chromiumoxide::Page) -> Option<u32> {
    use chromiumoxide::cdp::js_protocol::runtime::EvaluateParams;
    let Ok(params) = EvaluateParams::builder()
        .expression(lazy_images_script())
        .await_promise(true)
        .return_by_value(true)
        .build()
    else {
        return None;
    };
    let bound = std::time::Duration::from_millis(LAZY_IMAGE_BUDGET_MS + 1_000);
    let value = match tokio::time::timeout(bound, page.execute(params)).await {
        Ok(Ok(result)) => result.result.result.value.clone().unwrap_or_default(),
        _ => {
            warn!("Profile: loading the lazy images did not answer");
            return None;
        }
    };
    value
        .get("loaded")
        .and_then(serde_json::Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

#[cfg(test)]
mod tests {
    #[test]
    fn lazy_images_script_carries_the_budget() {
        let script = super::lazy_images_script();
        assert!(!script.contains("__BUDGET_MS__"));
        assert!(script.contains("var BUDGET_MS = 4000;"));
    }
}
