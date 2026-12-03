//! Site profile (#1291): `auditmysite profile <URL>` describes a website
//! instead of auditing it. No score, no verdict, no findings: how big is the
//! site, what is it built with, what kind of content does it carry?
//!
//! Two sources, kept apart in the result:
//! - **The sitemap** (every URL, no page fetched): total size, sections from
//!   the URL paths, languages, child sitemaps by kind, image/video/news
//!   entries, `lastmod` distribution (`web_checks::site_structure`).
//! - **A browser sample** of N pages, spread over the sections
//!   (`web_checks::site_structure::select_sample`, first N without sections):
//!   tooling from generator values, asset URLs and response headers
//!   (`web_checks::tech`) plus in-page JS globals (`tech_stack`), content
//!   types from JSON-LD and feed links, and the media share by bytes. Every
//!   statement from the sample holds for the sample only.
//!
//! [`assemble`] is pure: it turns sitemap entries and page observations into
//! the [`SiteProfile`], whose serialized form is the JSON of `--format json`
//! (`docs/json-profile.schema.json`). The collection (network, browser) lives
//! in [`collect`]. This module imports neither `cli` nor `output`; the table
//! and the PDF are rendered by `output::profile`.

pub(crate) mod collect;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use web_checks::site_structure::{self, ClusterKey, Date, Entry, Options, SampleMethod};
use web_checks::tech::{self, Confidence, Detection, PageSignals};

use crate::audit::SitemapEntry;

/// Contract of the profile JSON (`docs/json-profile.schema.json`).
pub(crate) const PROFILE_CONTRACT: &str = "auditmysite.profile/1";

/// Sample size when `--sample` is not given.
pub(crate) const DEFAULT_SAMPLE: usize = 20;

/// Distinct evidence inputs kept per technology.
const EVIDENCE_SHOWN: usize = 3;

/// The profile of a site.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct SiteProfile {
    pub contract: &'static str,
    pub tool_version: &'static str,
    /// Date of the run (`YYYY-MM-DD`), the reference for "last 30/365 days".
    pub date: String,
    pub url: String,
    pub sitemap: String,
    pub scope: Scope,
    pub sample: Sample,
    pub stack: Stack,
    pub content: Content,
    pub media: Media,
    /// Extrapolation from the sample, never a measured value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimate: Option<Estimate>,
}

/// The whole site as the sitemap lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Scope {
    /// `<url>` entries read, duplicates and invalid ones included.
    pub entries: usize,
    /// Distinct valid URLs under the base path: the size of the site.
    pub urls: usize,
    pub duplicates: usize,
    pub invalid: usize,
    pub outside_base: usize,
    pub base_path: String,
    pub host: Option<String>,
    pub has_root: bool,
    /// Sections from the URL paths, largest first.
    pub sections: Vec<Section>,
    /// URLs in no section (single pages, sections below the minimum size).
    pub unclustered: usize,
    /// URLs per language prefix (`de`, `en-us`).
    pub languages: BTreeMap<String, usize>,
    /// URLs with a date in the path (`/2024/05/…`).
    pub dated_paths: usize,
    /// The URL sets read, with the kind their file name tells.
    pub sitemaps: Vec<SitemapFile>,
    pub images: u64,
    pub videos: u64,
    pub news: usize,
    pub urls_with_images: usize,
    pub lastmod: Lastmod,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Section {
    /// The first path segment, or `dated` for date permalinks.
    pub key: String,
    /// `path` or `dated`.
    pub kind: &'static str,
    pub urls: usize,
    pub dated: usize,
    pub newest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct SitemapFile {
    pub url: String,
    /// `posts`, `pages`, `products`, `archives`, `authors`, `images`,
    /// `videos`, `news` or `other`.
    pub kind: &'static str,
    pub urls: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Lastmod {
    pub dated: usize,
    pub invalid: usize,
    pub newest: Option<String>,
    pub oldest: Option<String>,
    /// URLs per year of their `lastmod`.
    pub per_year: BTreeMap<String, usize>,
    pub last_30_days: Option<usize>,
    pub last_365_days: Option<usize>,
}

/// The browser sample.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Sample {
    /// `cluster_spread` or `first_n`.
    pub method: &'static str,
    /// `--sample N`.
    pub requested: usize,
    /// Pages that were loaded and read.
    pub profiled: usize,
    pub pages: Vec<SamplePage>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct SamplePage {
    pub url: String,
    /// `profiled` or `failed`.
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Ids of the fingerprinted technologies seen on the page.
    pub technologies: Vec<String>,
    /// Names of the in-page JS libraries without a fingerprint.
    pub libraries: Vec<String>,
    /// JSON-LD types of the top-level nodes.
    pub schema_types: Vec<String>,
    pub feeds: u32,
    pub images: u32,
    /// `loading="lazy"` images that had not loaded when the page was read,
    /// and of those, the ones the scroll pass made load.
    pub lazy_images: u32,
    pub lazy_images_loaded: u32,
    pub text_chars: u64,
    pub total_bytes: Option<u64>,
    pub image_bytes: Option<u64>,
}

/// Tooling over the sample.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Stack {
    /// `web_checks::tech::RULESET_VERSION` of the fingerprints.
    pub ruleset_version: &'static str,
    pub pages: usize,
    pub technologies: Vec<Technology>,
    /// What the site is built as, from the technology seen on most pages.
    pub classification: Option<Classification>,
    /// JS libraries and frameworks known only from in-page globals.
    pub libraries: Vec<Library>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Technology {
    pub id: &'static str,
    pub name: &'static str,
    /// `cms`, `site_builder`, `static_site_generator`, `framework`,
    /// `ecommerce`, `hosting`, `cdn` or `server`.
    pub category: &'static str,
    pub pages: usize,
    pub confidence: &'static str,
    pub versions: Vec<String>,
    /// Up to three inputs that matched, one per fingerprint (generator value,
    /// asset URL, `header: value`).
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Classification {
    /// `content_management`, `site_builder`, `hosted_shop`,
    /// `statically_generated` or `application_framework`.
    pub kind: &'static str,
    pub technology: &'static str,
    pub confidence: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Library {
    pub name: String,
    pub pages: usize,
}

/// Content types.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Content {
    pub blog: Blog,
    /// JSON-LD types over the sample, most pages first.
    pub schema_types: Vec<SchemaType>,
}

/// Whether the site carries a blog or news section, by structure.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Blog {
    /// `high` (two or more signals), `medium` (one); absent: no signal, which
    /// is not proof of no blog.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<&'static str>,
    /// The signals present: `posts_sitemap`, `dated_paths`, `feed`,
    /// `article_schema`.
    pub signals: Vec<&'static str>,
    /// URLs in child sitemaps named for posts.
    pub posts_sitemap_urls: usize,
    pub dated_paths: usize,
    /// Sample pages linking a feed.
    pub feed_pages: usize,
    /// Sample pages with an `Article` (or subtype) node.
    pub article_pages: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct SchemaType {
    #[serde(rename = "type")]
    pub schema_type: String,
    pub pages: usize,
}

/// Media share over the sample pages that were read.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Media {
    pub pages: usize,
    /// `<img>` elements per page (mean, one decimal).
    pub images_per_page: Option<f64>,
    /// Lazy images the scroll pass did not get to load: their bytes are
    /// missing from `image_bytes`.
    pub lazy_images_not_loaded: u64,
    /// Visible text characters per page (mean, whole number).
    pub text_chars_per_page: Option<u64>,
    /// Bytes of the resources the pages loaded, as Resource Timing reports
    /// them; pages without a byte measurement are left out.
    pub byte_pages: usize,
    pub total_bytes: u64,
    pub image_bytes: u64,
    /// `image_bytes` of `total_bytes`, percent with one decimal.
    pub image_share_percent: Option<f64>,
    /// `<image:image>` entries per sitemap URL (one decimal).
    pub sitemap_images_per_url: Option<f64>,
}

/// Total weight of the site, extrapolated from the sample.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Estimate {
    /// Always `true`: an estimate, not a measurement.
    pub estimated: bool,
    pub basis_pages: usize,
    pub average_page_bytes: u64,
    pub urls: usize,
    pub total_bytes: u64,
}

/// What a sample page showed.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Observed {
    pub generators: Vec<String>,
    pub asset_urls: Vec<String>,
    pub headers: Vec<(String, String)>,
    /// Names of the in-page detections (`tech_stack`).
    pub in_page: Vec<String>,
    pub feeds: u32,
    pub jsonld: Vec<String>,
    pub images: u32,
    /// Lazy images found not loaded, and of those, loaded by the scroll pass.
    pub lazy_images: (u32, u32),
    pub text_chars: u64,
    /// Total and image bytes, when Resource Timing answered.
    pub bytes: Option<(u64, u64)>,
}

/// One sample page: what it showed, or why it could not be read.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PageObservation {
    pub url: String,
    pub outcome: Result<Observed, String>,
}

/// Fixed inputs of [`assemble`].
#[derive(Debug, Clone)]
pub(crate) struct Run<'a> {
    pub url: &'a str,
    pub sitemap: &'a str,
    pub base_path: &'a str,
    pub today: Date,
    pub requested: usize,
}

/// The base path of the site from the requested URL: its path when it names
/// a directory (`https://make.wordpress.org/core/` → `/core/`), else `/`.
pub(crate) fn base_path_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .map(|u| u.path().to_string())
        .filter(|p| p.ends_with('/'))
        .unwrap_or_else(|| "/".to_string())
}

/// `web_checks` entries borrowing from the sitemap entries.
fn web_entries(entries: &[SitemapEntry]) -> Vec<Entry<'_>> {
    entries
        .iter()
        .map(|e| Entry {
            loc: &e.loc,
            lastmod: e.lastmod.as_deref(),
            sitemap: Some(&e.sitemap),
            images: e.images,
            videos: e.videos,
            news: e.news,
        })
        .collect()
}

/// The sample to load: method and URLs.
pub(crate) fn sample_urls(
    entries: &[SitemapEntry],
    base_path: &str,
    n: usize,
) -> (SampleMethod, Vec<String>) {
    let web = web_entries(entries);
    let options = Options {
        base_path,
        ..Options::default()
    };
    let sample = site_structure::select_sample(&web, &options, n);
    (
        sample.method,
        sample.urls.into_iter().map(str::to_string).collect(),
    )
}

fn date(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year, d.month, d.day)
}

fn confidence(c: Confidence) -> &'static str {
    c.as_str()
}

fn mean1(sum: u64, n: usize) -> Option<f64> {
    (n > 0).then(|| (sum as f64 / n as f64 * 10.0).round() / 10.0)
}

fn scope(entries: &[SitemapEntry], run: &Run) -> Scope {
    let web = web_entries(entries);
    let s = site_structure::analyze(
        &web,
        &Options {
            base_path: run.base_path,
            today: Some(run.today),
            ..Options::default()
        },
    );
    Scope {
        entries: s.total,
        urls: s.urls,
        duplicates: s.duplicates,
        invalid: s.invalid,
        outside_base: s.outside_base,
        base_path: run.base_path.to_string(),
        host: s.host,
        has_root: s.has_root,
        sections: s
            .clusters
            .into_iter()
            .map(|c| {
                let (key, kind) = match c.key {
                    ClusterKey::Segment(name) => (name, "path"),
                    ClusterKey::Dated => ("dated".to_string(), "dated"),
                };
                Section {
                    key,
                    kind,
                    urls: c.urls,
                    dated: c.dated,
                    newest: c.newest.map(date),
                }
            })
            .collect(),
        unclustered: s.unclustered,
        languages: s.languages,
        dated_paths: s.dated_paths,
        sitemaps: s
            .sitemaps
            .into_iter()
            .map(|f| SitemapFile {
                url: f.url,
                kind: f.kind.as_str(),
                urls: f.urls,
            })
            .collect(),
        images: s.media.images,
        videos: s.media.videos,
        news: s.media.news,
        urls_with_images: s.media.urls_with_images,
        lastmod: Lastmod {
            dated: s.lastmod.dated,
            invalid: s.lastmod.invalid,
            newest: s.lastmod.newest.map(date),
            oldest: s.lastmod.oldest.map(date),
            per_year: s
                .lastmod
                .per_year
                .into_iter()
                .map(|(y, n)| (y.to_string(), n))
                .collect(),
            last_30_days: s.lastmod.last_30_days,
            last_365_days: s.lastmod.last_365_days,
        },
    }
}

/// Normalized name for matching an in-page detection with a fingerprinted
/// technology: lower case, letters and digits only, a trailing `js` dropped
/// (`Nuxt.js` and `Nuxt` are one).
fn name_key(name: &str) -> String {
    let key: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    key.strip_suffix("js").map(str::to_string).unwrap_or(key)
}

fn detections(o: &Observed) -> Vec<Detection> {
    let generators: Vec<&str> = o.generators.iter().map(String::as_str).collect();
    let assets: Vec<&str> = o.asset_urls.iter().map(String::as_str).collect();
    let headers: Vec<(&str, &str)> = o
        .headers
        .iter()
        .map(|(n, v)| (n.as_str(), v.as_str()))
        .collect();
    tech::detect(&PageSignals {
        generators: &generators,
        asset_urls: &assets,
        headers: &headers,
    })
}

/// In-page detections whose technology has no fingerprint in `web_checks`.
fn libraries_of(o: &Observed) -> Vec<String> {
    let known: BTreeSet<String> = tech::TECHNOLOGIES
        .iter()
        .map(|t| name_key(t.name))
        .collect();
    o.in_page
        .iter()
        .filter(|n| !known.contains(&name_key(n)))
        .cloned()
        .collect()
}

/// Top-level JSON-LD types of the page, deduplicated.
fn schema_types_of(o: &Observed) -> BTreeSet<String> {
    web_checks::structured_data::parse_blocks(&o.jsonld)
        .into_iter()
        .flat_map(|b| b.nodes)
        .flat_map(|n| n.types)
        .collect()
}

/// Builds the profile from the sitemap entries and the sample.
pub(crate) fn assemble(
    run: &Run,
    entries: &[SitemapEntry],
    method: SampleMethod,
    pages: &[PageObservation],
) -> SiteProfile {
    let scope = scope(entries, run);

    let mut per_page_detections: Vec<Vec<Detection>> = Vec::new();
    // One input per fingerprint and technology, the first page's.
    let mut evidence: BTreeMap<&'static str, Vec<(*const tech::Fingerprint, String)>> =
        BTreeMap::new();
    let mut libraries: BTreeMap<String, usize> = BTreeMap::new();
    let mut schema_pages: BTreeMap<String, usize> = BTreeMap::new();
    let mut sample_pages = Vec::new();
    let (mut feed_pages, mut article_pages) = (0, 0);
    let (mut images, mut text_chars, mut lazy_not_loaded) = (0u64, 0u64, 0u64);
    let (mut byte_pages, mut total_bytes, mut image_bytes) = (0usize, 0u64, 0u64);

    for page in pages {
        let o = match &page.outcome {
            Ok(o) => o,
            Err(error) => {
                sample_pages.push(SamplePage {
                    url: page.url.clone(),
                    status: "failed",
                    error: Some(error.clone()),
                    technologies: Vec::new(),
                    schema_types: Vec::new(),
                    libraries: Vec::new(),
                    feeds: 0,
                    images: 0,
                    lazy_images: 0,
                    lazy_images_loaded: 0,
                    text_chars: 0,
                    total_bytes: None,
                    image_bytes: None,
                });
                continue;
            }
        };
        let ds = detections(o);
        for d in &ds {
            let list = evidence.entry(d.technology.id).or_default();
            for e in &d.evidence {
                let fingerprint: *const tech::Fingerprint = e.fingerprint;
                if list.len() < EVIDENCE_SHOWN && list.iter().all(|(f, _)| *f != fingerprint) {
                    list.push((fingerprint, e.input.clone()));
                }
            }
        }
        let libs = libraries_of(o);
        for lib in &libs {
            *libraries.entry(lib.clone()).or_default() += 1;
        }
        let types = schema_types_of(o);
        for t in &types {
            *schema_pages.entry(t.clone()).or_default() += 1;
        }
        if types
            .iter()
            .any(|t| web_checks::structured_data::is_subtype_of(t, "Article"))
        {
            article_pages += 1;
        }
        if o.feeds > 0 {
            feed_pages += 1;
        }
        images += u64::from(o.images);
        lazy_not_loaded += u64::from(o.lazy_images.0 - o.lazy_images.1);
        text_chars += o.text_chars;
        if let Some((total, img)) = o.bytes.filter(|(total, _)| *total > 0) {
            byte_pages += 1;
            total_bytes += total;
            image_bytes += img;
        }
        sample_pages.push(SamplePage {
            url: page.url.clone(),
            status: "profiled",
            error: None,
            technologies: ds.iter().map(|d| d.technology.id.to_string()).collect(),
            libraries: libs,
            schema_types: types.into_iter().collect(),
            feeds: o.feeds,
            images: o.images,
            lazy_images: o.lazy_images.0,
            lazy_images_loaded: o.lazy_images.1,
            text_chars: o.text_chars,
            total_bytes: o.bytes.map(|b| b.0),
            image_bytes: o.bytes.map(|b| b.1),
        });
        per_page_detections.push(ds);
    }

    let profiled = per_page_detections.len();
    let summary = tech::summarize(&per_page_detections);
    let stack = Stack {
        ruleset_version: tech::RULESET_VERSION,
        pages: summary.pages,
        technologies: summary
            .technologies
            .iter()
            .map(|t| Technology {
                id: t.technology.id,
                name: t.technology.name,
                category: t.technology.category.as_str(),
                pages: t.pages,
                confidence: confidence(t.confidence),
                versions: t.versions.iter().cloned().collect(),
                evidence: evidence
                    .remove(t.technology.id)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(_, input)| input)
                    .collect(),
            })
            .collect(),
        classification: summary.classification.map(|c| Classification {
            kind: c.kind.as_str(),
            technology: c.technology.id,
            confidence: confidence(c.confidence),
        }),
        libraries: sorted_counts(libraries)
            .into_iter()
            .map(|(name, pages)| Library { name, pages })
            .collect(),
    };

    let posts_sitemap_urls = scope
        .sitemaps
        .iter()
        .filter(|f| f.kind == "posts")
        .map(|f| f.urls)
        .sum();
    let mut signals = Vec::new();
    if posts_sitemap_urls > 0 {
        signals.push("posts_sitemap");
    }
    if scope.dated_paths > 0 {
        signals.push("dated_paths");
    }
    if feed_pages > 0 {
        signals.push("feed");
    }
    if article_pages > 0 {
        signals.push("article_schema");
    }
    let blog = Blog {
        confidence: match signals.len() {
            0 => None,
            1 => Some("medium"),
            _ => Some("high"),
        },
        signals,
        posts_sitemap_urls,
        dated_paths: scope.dated_paths,
        feed_pages,
        article_pages,
    };

    let media = Media {
        pages: profiled,
        images_per_page: mean1(images, profiled),
        lazy_images_not_loaded: lazy_not_loaded,
        text_chars_per_page: (profiled > 0).then(|| text_chars / profiled as u64),
        byte_pages,
        total_bytes,
        image_bytes,
        image_share_percent: (total_bytes > 0)
            .then(|| (image_bytes as f64 / total_bytes as f64 * 1000.0).round() / 10.0),
        sitemap_images_per_url: mean1(scope.images, scope.urls),
    };
    let estimate = (byte_pages > 0 && scope.urls > 0).then(|| {
        let average = total_bytes / byte_pages as u64;
        Estimate {
            estimated: true,
            basis_pages: byte_pages,
            average_page_bytes: average,
            urls: scope.urls,
            total_bytes: average.saturating_mul(scope.urls as u64),
        }
    });

    SiteProfile {
        contract: PROFILE_CONTRACT,
        tool_version: env!("CARGO_PKG_VERSION"),
        date: date(run.today),
        url: run.url.to_string(),
        sitemap: run.sitemap.to_string(),
        scope,
        sample: Sample {
            method: method.as_str(),
            requested: run.requested,
            profiled,
            pages: sample_pages,
        },
        stack,
        content: Content {
            blog,
            schema_types: sorted_counts(schema_pages)
                .into_iter()
                .map(|(schema_type, pages)| SchemaType { schema_type, pages })
                .collect(),
        },
        media,
        estimate,
    }
}

/// Counts, most first, then by name.
fn sorted_counts(counts: BTreeMap<String, usize>) -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = counts.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}
