//! robots.txt audit — informational, no score impact.
//!
//! Fetches and parses the robots.txt of the audited domain. Classifies known
//! bots by category (search engines, verified AI crawlers, unverified AI
//! crawlers, generic crawlers) and surfaces key findings in the report.

use crate::contracts::collection::{
    reason, Collected, CollectionLog, CollectionMethod, CollectorSpec,
};
use crate::sitemap::walk_sitemaps;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::ops::ControlFlow;
use std::time::Duration;

/// Status of `/llms.txt` on the audited origin (#1270).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmsTxtStatus {
    /// `/llms.txt` returned HTTP 2xx with plausible Markdown/text content.
    PresentValid,
    /// `/llms.txt` returned HTTP 2xx but looks empty or like an HTML fallback page.
    PresentInvalid,
    /// `/llms.txt` returned 404/410 or another non-2xx status.
    Missing,
}

/// robots.txt audit result (#1270).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RobotsAudit {
    /// Whether robots.txt was fetched successfully
    pub fetched: bool,
    /// HTTP or parse error, if any
    pub error: Option<String>,
    /// Parsed rule groups (one per User-agent block)
    pub groups: Vec<RobotsGroup>,
    /// Sitemap directives found in robots.txt
    pub sitemaps: Vec<String>,
    /// `Content-Signal:` directives (IETF AI Preferences / Cloudflare)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content_signals: Vec<String>,
    /// (user-agent, delay-seconds) pairs
    pub crawl_delays: Vec<(String, u32)>,
    /// True when the audited page has noindex AND appears in the sitemap.xml
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noindex_in_sitemap: Option<bool>,
    /// True when `User-agent: *` has `Disallow: /` — blocks everything
    pub has_wildcard_disallow_all: bool,
    /// True when any AI crawler (any sub-type) is blocked — legacy alias.
    /// "Blocked" here and in the four flags below means: the rules in effect
    /// for a named group disallow `/` (RFC 9309). A `Disallow` of other paths
    /// alone does not count.
    pub blocks_ai_crawlers: bool,
    /// True when training-only bots (GPTBot, ClaudeBot, CCBot, …) are blocked
    pub blocks_ai_training: bool,
    /// True when citation/search or mixed AI bots (PerplexityBot, OAI-SearchBot, meta-externalagent, …) are blocked
    pub blocks_ai_citation: bool,
    /// True when user-triggered AI fetch bots (ChatGPT-User, Claude-User, …) are blocked
    #[serde(default)]
    pub blocks_user_fetch: bool,
    /// True when web-archive crawlers (ia_archiver, archive.org_bot) are blocked
    #[serde(default)]
    pub blocks_archive: bool,
    /// True when a search-engine crawler (Googlebot, Bingbot, …) may not fetch the
    /// homepage, the audited page or pages of the site in general (a path no
    /// rule names). A `Disallow` for other paths alone does not
    /// count: the rules are matched per RFC 9309 (`*`, `$`, longest match wins,
    /// `Allow` wins a tie).
    #[serde(default)]
    pub blocks_search_engines: bool,
    /// The restricted search engines behind [`Self::blocks_search_engines`]: the
    /// user agents of their groups, and `Googlebot`/`Bingbot` where they have no
    /// group and follow `*`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocked_search_engines: Vec<String>,
    /// True when the audited page path itself is disallowed for Googlebot or Bingbot
    #[serde(default)]
    pub audited_path_blocked_for_search: bool,
    /// Result of checking `/llms.txt` on the audited origin
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llms_txt: Option<LlmsTxtStatus>,
    /// Human-readable policy label inferred from the rules
    pub inferred_policy: String,
}

/// A single rule group in robots.txt (one or more User-agents sharing Allow/Disallow rules)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RobotsGroup {
    pub user_agent: String,
    pub bot_class: BotClass,
    pub allows: Vec<String>,
    pub disallows: Vec<String>,
}

/// Bot category, used for display grouping
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotClass {
    /// Wildcard (*) rule
    Wildcard,
    /// Verified search engine crawler (Googlebot, Bingbot, …)
    SearchEngine,
    /// AI training bot — blocking is standard practice (GPTBot, ClaudeBot, CCBot, …)
    AiTraining,
    /// AI citation / search bot (PerplexityBot, OAI-SearchBot, Claude-SearchBot, …)
    AiCitation,
    /// User-triggered live fetch by AI assistants (ChatGPT-User, Claude-User, Perplexity-User, …)
    UserFetch,
    /// AI bot with mixed purpose: both training and citation (Google-Extended, meta-externalagent, …)
    AiMixed,
    /// Web archive crawler (ia_archiver, archive.org_bot)
    Archive,
    /// Unverified scrapers, SEO bots (dotbot, semrushbot, …)
    UnknownAi,
    /// General / known-good (social preview, etc.)
    General,
    /// Not in any known list
    Unknown,
}

impl BotClass {
    /// Human-readable, report-visible label for this bot class: the
    /// `seo-robots-bot-class-*` message of `locales/{en,de}/seo-issues.ftl`.
    pub fn label(&self, en: bool) -> String {
        let key = match self {
            BotClass::Wildcard => "seo-robots-bot-class-wildcard",
            BotClass::SearchEngine => "seo-robots-bot-class-search-engine",
            BotClass::AiTraining => "seo-robots-bot-class-ai-training",
            BotClass::AiCitation => "seo-robots-bot-class-ai-citation",
            BotClass::UserFetch => "seo-robots-bot-class-user-fetch",
            BotClass::AiMixed => "seo-robots-bot-class-ai-mixed",
            BotClass::Archive => "seo-robots-bot-class-archive",
            BotClass::UnknownAi => "seo-robots-bot-class-unknown-ai",
            BotClass::General => "seo-robots-bot-class-general",
            BotClass::Unknown => "seo-robots-bot-class-unknown",
        };
        crate::i18n::text(key, en)
    }
}

impl std::fmt::Display for BotClass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.label(false))
    }
}

impl RobotsAudit {
    /// Whether the rules in effect for this group's user agent disallow `/`
    /// (RFC 9309: groups of one agent merged, `*` and `$`, longest match wins,
    /// `Allow` wins a tie).
    pub(crate) fn blocks_root(&self, group: &RobotsGroup) -> bool {
        self.effective_rules(group)
            .is_some_and(|rules| rules.disallows_path("/"))
    }

    /// Whether the rules in effect for this group's user agent keep a
    /// `Disallow` that no `Allow` of the same pattern lifts. A trailing `*`
    /// matches the same paths but makes a rule longer, and the longer rule
    /// wins (RFC 9309): `Allow: /*` lifts `Disallow: /`, `Allow: /` does not
    /// lift `Disallow: /*`. On equal length `Allow` wins.
    pub(crate) fn restricts_any_path(&self, group: &RobotsGroup) -> bool {
        self.effective_rules(group).is_some_and(|rules| {
            rules.disallows.iter().any(|d| {
                !rules.allows.iter().any(|a| {
                    a.trim_end_matches('*') == d.trim_end_matches('*') && a.len() >= d.len()
                })
            })
        })
    }

    fn effective_rules(&self, group: &RobotsGroup) -> Option<web_checks::robots::Group> {
        let robots = web_checks::robots::RobotsTxt {
            groups: self
                .groups
                .iter()
                .map(|g| web_checks::robots::Group {
                    user_agent: g.user_agent.clone(),
                    bot_class: web_checks::robots::classify_bot(&g.user_agent),
                    allows: g.allows.clone(),
                    disallows: g.disallows.clone(),
                    crawl_delay: None,
                })
                .collect(),
            ..Default::default()
        };
        robots.effective_group(&group.user_agent)
    }
}

// ─── Bot Registry ────────────────────────────────────────────────────────────

/// Die Einordnung selbst kommt aus [`web_checks::robots`] — ein Register für
/// beide Werkzeuge, damit dieselbe Seite nicht zwei Antworten bekommt. Hier
/// bleibt nur die Beschriftung, die sprachabhängig ist.
impl From<web_checks::robots::BotClass> for BotClass {
    fn from(class: web_checks::robots::BotClass) -> Self {
        use web_checks::robots::BotClass as W;
        match class {
            W::Wildcard => BotClass::Wildcard,
            W::SearchEngine => BotClass::SearchEngine,
            W::AiTraining => BotClass::AiTraining,
            W::AiCitation => BotClass::AiCitation,
            W::UserFetch => BotClass::UserFetch,
            W::AiMixed => BotClass::AiMixed,
            W::Archive => BotClass::Archive,
            W::UnknownAi => BotClass::UnknownAi,
            W::General => BotClass::General,
            W::Unknown => BotClass::Unknown,
        }
    }
}

// ─── Fetch ───────────────────────────────────────────────────────────────────

/// A path no real site uses, matched like any other page. A search engine that
/// may not fetch it may not fetch pages of the site in general, even when the
/// homepage and the audited page are free (`Disallow: /` with `Allow: /$`,
/// #1386). Sites that block their content by listing path prefixes are not
/// caught by it. It does not start with `/_`, which rules for build folders
/// such as `/_next/` could reach.
const SEARCH_PROBE_PATH: &str = "/auditmysite-robots-probe";

/// robots.txt of the audited origin.
pub(crate) static ROBOTS_TXT: CollectorSpec = CollectorSpec {
    id: "seo.robots_txt",
    module: "seo",
    method: CollectionMethod::Http,
    method_version: 1,
    scoring: false,
};

/// The first sitemap declared in robots.txt, read for the noindex check.
/// Version 2 follows a sitemap index.
pub(crate) static SITEMAP_NOINDEX: CollectorSpec = CollectorSpec {
    id: "seo.sitemap_noindex",
    module: "seo",
    method: CollectionMethod::Http,
    method_version: 2,
    scoring: false,
};

/// `/llms.txt` of the audited origin (#1270).
pub(crate) static LLMS_TXT: CollectorSpec = CollectorSpec {
    id: "seo.llms_txt",
    module: "seo",
    method: CollectionMethod::Http,
    method_version: 1,
    scoring: false,
};

/// Fetch and parse the robots.txt for the given URL's domain.
/// If `canonical_url` is provided and `is_noindex` is true, also checks
/// whether the page appears in the first declared sitemap or its children.
///
/// `None` when robots.txt could not be requested: an unanswered request is
/// no evidence of a missing robots.txt (#777). An error status is a
/// measured result (`fetched: false`).
pub async fn audit_robots_txt(
    url: &str,
    canonical_url: Option<&str>,
    is_noindex: bool,
    locale: &str,
    log: &CollectionLog,
) -> Option<RobotsAudit> {
    let audit = fetch_robots_txt(url, locale).await;
    let mut audit = log.record(&ROBOTS_TXT, audit).into_value()?;

    // noindex-in-sitemap check: only run when page is noindex and we have a canonical URL
    if is_noindex && audit.fetched {
        if let Some(canon) = canonical_url {
            let checked = if audit.sitemaps.is_empty() {
                Collected::NotApplicable("no_sitemap_declared")
            } else {
                check_noindex_in_sitemaps(&audit.sitemaps, canon).await
            };
            audit.noindex_in_sitemap = log.record(&SITEMAP_NOINDEX, checked).into_value();
        }
    }

    // /llms.txt presence & basic validity check (#1270)
    let llms = fetch_llms_txt(url).await;
    audit.llms_txt = log.record(&LLMS_TXT, llms).into_value();

    Some(audit)
}

async fn fetch_llms_txt(url: &str) -> Collected<LlmsTxtStatus> {
    let base = extract_base(url);
    let llms_url = format!("{}/llms.txt", base.trim_end_matches('/'));
    let client = match Client::builder()
        .timeout(Duration::from_secs(6))
        .user_agent("auditmysite/1.0")
        .build()
    {
        Ok(c) => c,
        Err(_) => return Collected::Failed(reason::HTTP_REQUEST_FAILED),
    };

    match client.get(&llms_url).send().await {
        Ok(resp) if resp.status().is_success() => {
            let is_html = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/html"));
            let body = resp.text().await.unwrap_or_default();
            Collected::Measured(classify_llms_txt(is_html, &body))
        }
        Ok(_) => Collected::Measured(LlmsTxtStatus::Missing),
        Err(_) => Collected::Failed(reason::HTTP_REQUEST_FAILED),
    }
}

/// A `/llms.txt` answered with success: an HTML page (a framework's fallback
/// route) or an empty body is no guidance file; Markdown starts with a
/// heading or lists links.
fn classify_llms_txt(is_html: bool, body: &str) -> LlmsTxtStatus {
    let trimmed = body.trim();
    let html_body = trimmed.starts_with("<!DOCTYPE")
        || trimmed.starts_with("<!doctype")
        || trimmed.starts_with("<html");
    if is_html || trimmed.is_empty() || html_body {
        LlmsTxtStatus::PresentInvalid
    } else if trimmed.starts_with('#')
        || trimmed.contains("http://")
        || trimmed.contains("https://")
    {
        LlmsTxtStatus::PresentValid
    } else {
        LlmsTxtStatus::PresentInvalid
    }
}

async fn fetch_robots_txt(url: &str, locale: &str) -> Collected<RobotsAudit> {
    let base = extract_base(url);
    let robots_url = format!("{}/robots.txt", base.trim_end_matches('/'));

    let client = match Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("auditmysite/1.0")
        .build()
    {
        Ok(c) => c,
        Err(_) => return Collected::Failed(reason::HTTP_REQUEST_FAILED),
    };

    let text = match client.get(&robots_url).send().await {
        Ok(resp) if resp.status().is_success() => match resp.text().await {
            Ok(t) => t,
            Err(_) => return Collected::Failed(reason::HTTP_REQUEST_FAILED),
        },
        // The server answered: there is no usable robots.txt. That is a
        // measurement, not a failure.
        Ok(resp) => {
            return Collected::Measured(RobotsAudit {
                error: Some(format!("HTTP {}", resp.status())),
                ..Default::default()
            })
        }
        Err(_) => return Collected::Failed(reason::HTTP_REQUEST_FAILED),
    };

    let mut audit = parse_robots_txt_for_url(&text, Some(url), locale);
    audit.fetched = true;
    Collected::Measured(audit)
}

/// Most URL sets of a sitemap index one noindex check reads.
const MAX_NOINDEX_URL_SETS: usize = 50;
/// Time limit of one noindex check over all sitemap documents.
const NOINDEX_SITEMAP_BUDGET: Duration = Duration::from_secs(20);

/// Check all `Sitemap:` URLs declared in `robots.txt` (#1444), deduplicated.
/// Returns `Measured(true)` as soon as any sitemap lists `canonical_url`,
/// `Failed` if any sitemap could not be fully read and none matched, and
/// `Measured(false)` only when every declared sitemap was read without a match.
async fn check_noindex_in_sitemaps(
    sitemap_urls: &[String],
    canonical_url: &str,
) -> Collected<bool> {
    let mut seen = std::collections::HashSet::new();
    let mut first_failure: Option<&'static str> = None;
    for sitemap_url in sitemap_urls {
        if !seen.insert(sitemap_url.as_str()) {
            continue;
        }
        match check_noindex_in_sitemap(sitemap_url, canonical_url).await {
            Collected::Measured(true) => return Collected::Measured(true),
            Collected::Measured(false) => {}
            Collected::Failed(r) => {
                if first_failure.is_none() {
                    first_failure = Some(r);
                }
            }
            other => {
                if first_failure.is_none() {
                    return other;
                }
            }
        }
    }
    match first_failure {
        Some(r) => Collected::Failed(r),
        None => Collected::Measured(false),
    }
}

/// Read the declared sitemap, with the children of an index, and check whether
/// it lists `canonical_url`. A sitemap that could not be read, or not to its
/// end, says nothing about an unlisted page (#777).
async fn check_noindex_in_sitemap(sitemap_url: &str, canonical_url: &str) -> Collected<bool> {
    // Normalise URL for comparison: strip trailing slash
    let norm = |s: &str| s.trim_end_matches('/').to_lowercase();
    let target = norm(canonical_url);

    let mut listed = false;
    let mut url_sets = 0;
    let walk = walk_sitemaps(sitemap_url, |_, entries| {
        url_sets += 1;
        listed = entries.iter().any(|entry| norm(&entry.loc) == target);
        Ok(if listed || url_sets > MAX_NOINDEX_URL_SETS {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        })
    });
    let walked = tokio::time::timeout(NOINDEX_SITEMAP_BUDGET, walk).await;
    match walked {
        Ok(Ok(_)) if listed => Collected::Measured(true),
        Ok(Ok(_)) if url_sets <= MAX_NOINDEX_URL_SETS => Collected::Measured(false),
        Ok(Err(_)) => Collected::Failed("sitemap_not_readable"),
        Ok(Ok(_)) | Err(_) => Collected::Failed("sitemap_not_fully_read"),
    }
}

fn extract_base(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("https://") {
        let host = rest.split('/').next().unwrap_or(rest);
        return format!("https://{}", host);
    }
    if let Some(rest) = url.strip_prefix("http://") {
        let host = rest.split('/').next().unwrap_or(rest);
        return format!("http://{}", host);
    }
    url.to_string()
}

// ─── Parser ──────────────────────────────────────────────────────────────────

#[cfg(test)]
fn parse_robots_txt(text: &str, locale: &str) -> RobotsAudit {
    parse_robots_txt_for_url(text, None, locale)
}

pub fn parse_robots_txt_for_url(text: &str, url: Option<&str>, locale: &str) -> RobotsAudit {
    use web_checks::robots::BlockScope;
    let en = locale == "en";

    // Grammatik und Bot-Einordnung kommen aus web-checks; astro-post-audit
    // benutzt dieselbe Auswertung an einem gebauten dist/.
    let parsed = web_checks::robots::parse(text);
    let sitemaps = parsed.sitemaps.clone();
    let content_signals = parsed.content_signals.clone();
    let crawl_delays = parsed.crawl_delays();

    let has_wildcard_disallow_all = parsed.groups.iter().any(|g| {
        g.bot_class == web_checks::robots::BotClass::Wildcard && g.block_scope() == BlockScope::Full
    });

    // robots.txt rules match the path together with its query (RFC 9309 2.2.2).
    let audited_path = url
        .and_then(|u| url::Url::parse(u).ok())
        .map(|u| match u.query() {
            Some(query) => format!("{}?{}", u.path(), query),
            None => u.path().to_string(),
        });

    // A search engine is restricted only when a rule actually reaches the
    // homepage, the audited page or the probe path; a `Disallow` of system paths
    // elsewhere (`/.cm4all/`, `*meta_robots-noindex`) leaves the content crawlable.
    let restricted = |rules: &web_checks::robots::Group| {
        rules.disallows_path("/")
            || rules.disallows_path(SEARCH_PROBE_PATH)
            || audited_path
                .as_deref()
                .is_some_and(|path| rules.disallows_path(path))
    };
    let mut blocked_search_engines: Vec<String> = Vec::new();
    for g in parsed
        .groups
        .iter()
        .filter(|g| g.bot_class == web_checks::robots::BotClass::SearchEngine)
    {
        if parsed
            .effective_group(&g.user_agent)
            .is_some_and(|rules| restricted(&rules))
            && !blocked_search_engines.contains(&g.user_agent)
        {
            blocked_search_engines.push(g.user_agent.clone());
        }
    }
    // Without a group of its own a crawler follows `*` (RFC 9309 2.2.1).
    for bot in ["Googlebot", "Bingbot"] {
        if parsed.effective_group(bot).is_some_and(|rules| {
            rules.bot_class == web_checks::robots::BotClass::Wildcard && restricted(&rules)
        }) {
            blocked_search_engines.push(bot.to_string());
        }
    }
    let blocks_search_engines = !blocked_search_engines.is_empty();

    let audited_path_blocked_for_search = audited_path.as_deref().is_some_and(|path| {
        ["Googlebot", "Bingbot"].iter().any(|bot| {
            parsed
                .effective_group(bot)
                .is_some_and(|g| g.disallows_path(path))
        })
    });

    let groups: Vec<RobotsGroup> = parsed
        .groups
        .into_iter()
        .map(|g| RobotsGroup {
            user_agent: g.user_agent,
            bot_class: g.bot_class.into(),
            allows: g.allows,
            disallows: g.disallows,
        })
        .collect();

    let mut audit = RobotsAudit {
        fetched: false, // set by caller after network step
        error: None,
        groups,
        sitemaps,
        content_signals,
        crawl_delays,
        has_wildcard_disallow_all,
        blocks_ai_crawlers: false,
        blocks_ai_training: false,
        blocks_ai_citation: false,
        blocks_user_fetch: false,
        blocks_archive: false,
        blocks_search_engines,
        blocked_search_engines,
        audited_path_blocked_for_search,
        llms_txt: None,
        inferred_policy: String::new(),
        noindex_in_sitemap: None,
    };

    // The AI and archive policies are site-wide statements: a group restricts
    // only when its effective rules reach `/`.
    let blocks = |classes: &[BotClass]| {
        audit
            .groups
            .iter()
            .any(|g| classes.contains(&g.bot_class) && audit.blocks_root(g))
    };
    let blocks_ai_training = blocks(&[BotClass::AiTraining]);
    let blocks_ai_citation = blocks(&[BotClass::AiCitation, BotClass::AiMixed]);
    let blocks_user_fetch = blocks(&[BotClass::UserFetch]);
    let blocks_archive = blocks(&[BotClass::Archive]);
    let blocks_ai_crawlers = blocks_ai_training
        || blocks_ai_citation
        || blocks_user_fetch
        || blocks(&[BotClass::UnknownAi]);
    audit.blocks_ai_training = blocks_ai_training;
    audit.blocks_ai_citation = blocks_ai_citation;
    audit.blocks_user_fetch = blocks_user_fetch;
    audit.blocks_archive = blocks_archive;
    audit.blocks_ai_crawlers = blocks_ai_crawlers;

    // Bake the policy label in the requested language. The PDF re-derives a
    // localized label from the same pure function at presentation time (#406).
    audit.inferred_policy = infer_robots_policy(&audit, en);
    audit
}

/// Classification of a robots.txt / llms.txt finding (#1269, #1270).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RobotsFindingKind {
    Error,
    Policy,
    Hint,
}

/// A finding derived from [`RobotsAudit`] for the unified finding contract (#1270).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RobotsFinding {
    pub check: &'static str,
    pub kind: RobotsFindingKind,
    pub severity: crate::taxonomy::Severity,
    /// User agents of the restricted groups the message names; empty for
    /// checks that name none.
    pub bots: Vec<String>,
}

impl RobotsFinding {
    /// The message in the requested language: `en = true` is the canonical
    /// English of the JSON, the PDF calls it with the run language (#406).
    pub fn message(&self, en: bool) -> String {
        robots_finding_text(self.check, &self.bots, en)
    }
}

/// The only source of the robots.txt / llms.txt finding wording (#406, #1270):
/// the `seo-robots-finding-*` message of `check` in
/// `locales/{en,de}/seo-issues.ftl`, with the restricted user agents as `$bots`.
pub fn robots_finding_text(check: &str, bots: &[String], en: bool) -> String {
    let key = match check {
        "robots_disallow_all" => "seo-robots-finding-robots-disallow-all",
        "robots_audited_page_blocked" => "seo-robots-finding-robots-audited-page-blocked",
        "robots_search_engine_blocked" => "seo-robots-finding-robots-search-engine-blocked",
        "robots_policy_ai_citation_blocked" => {
            "seo-robots-finding-robots-policy-ai-citation-blocked"
        }
        "robots_policy_user_fetch_blocked" => "seo-robots-finding-robots-policy-user-fetch-blocked",
        "robots_policy_ai_training_blocked" => {
            "seo-robots-finding-robots-policy-ai-training-blocked"
        }
        "robots_policy_archive_blocked" => "seo-robots-finding-robots-policy-archive-blocked",
        "llms_txt_invalid" => "seo-robots-finding-llms-txt-invalid",
        "llms_txt_missing" => "seo-robots-finding-llms-txt-missing",
        other => unreachable!("robots check without a text: {other}"),
    };
    crate::i18n::text_args(
        key,
        &[("bots", fluent_bundle::FluentValue::from(bots.join(", ")))],
        en,
    )
}

/// Derive contract findings (errors, operator policies, hints) from [`RobotsAudit`].
pub fn collect_robots_findings(robots: &RobotsAudit) -> Vec<RobotsFinding> {
    use crate::taxonomy::Severity;
    let mut out = Vec::new();
    if !robots.fetched {
        return out;
    }
    let finding = |check, kind, severity, bots: Vec<String>| RobotsFinding {
        check,
        kind,
        severity,
        bots,
    };

    if robots.has_wildcard_disallow_all {
        out.push(finding(
            "robots_disallow_all",
            RobotsFindingKind::Error,
            Severity::Critical,
            Vec::new(),
        ));
        return out;
    }

    if robots.audited_path_blocked_for_search {
        out.push(finding(
            "robots_audited_page_blocked",
            RobotsFindingKind::Error,
            Severity::High,
            Vec::new(),
        ));
    }

    let collect_bots = |classes: &[BotClass]| -> Vec<String> {
        let mut bots: Vec<String> = Vec::new();
        for g in &robots.groups {
            if classes.contains(&g.bot_class)
                && robots.blocks_root(g)
                && !bots.contains(&g.user_agent)
            {
                bots.push(g.user_agent.clone());
            }
        }
        bots
    };

    // Engines that are restricted only through `*` are already covered by the
    // audited-page finding when that one fires: one finding for one fact.
    let only_through_wildcard = robots.blocked_search_engines.iter().all(|bot| {
        !robots
            .groups
            .iter()
            .any(|g| g.bot_class == BotClass::SearchEngine && g.user_agent == *bot)
    });
    if robots.blocks_search_engines
        && !(robots.audited_path_blocked_for_search && only_through_wildcard)
    {
        out.push(finding(
            "robots_search_engine_blocked",
            RobotsFindingKind::Error,
            Severity::High,
            robots.blocked_search_engines.clone(),
        ));
    }

    for (blocked, check, classes) in [
        (
            robots.blocks_ai_citation,
            "robots_policy_ai_citation_blocked",
            &[BotClass::AiCitation, BotClass::AiMixed][..],
        ),
        (
            robots.blocks_user_fetch,
            "robots_policy_user_fetch_blocked",
            &[BotClass::UserFetch][..],
        ),
        (
            robots.blocks_ai_training,
            "robots_policy_ai_training_blocked",
            &[BotClass::AiTraining][..],
        ),
        (
            robots.blocks_archive,
            "robots_policy_archive_blocked",
            &[BotClass::Archive][..],
        ),
    ] {
        if blocked {
            out.push(finding(
                check,
                RobotsFindingKind::Policy,
                Severity::Low,
                collect_bots(classes),
            ));
        }
    }

    match robots.llms_txt {
        Some(LlmsTxtStatus::PresentInvalid) => {
            out.push(finding(
                "llms_txt_invalid",
                RobotsFindingKind::Hint,
                Severity::Low,
                Vec::new(),
            ));
        }
        Some(LlmsTxtStatus::Missing) if !robots.blocks_ai_citation => {
            out.push(finding(
                "llms_txt_missing",
                RobotsFindingKind::Hint,
                Severity::Low,
                Vec::new(),
            ));
        }
        _ => {}
    }

    out
}

/// Re-derive the human-readable robots policy label in the requested language.
///
/// Pure function of the stored audit fields — used both at analysis time
/// (canonical English, for JSON) and by the PDF to localize without re-fetching
/// robots.txt (#406).
pub fn infer_robots_policy(audit: &RobotsAudit, en: bool) -> String {
    let blocks_ai_mixed = audit
        .groups
        .iter()
        .any(|g| g.bot_class == BotClass::AiMixed && audit.blocks_root(g));

    let has_any_ai_rule = audit.groups.iter().any(|g| {
        matches!(
            g.bot_class,
            BotClass::AiTraining | BotClass::AiCitation | BotClass::AiMixed
        )
    });

    let index = if audit.has_wildcard_disallow_all {
        0
    } else if audit.blocks_ai_citation {
        1
    } else if blocks_ai_mixed && audit.blocks_ai_training {
        2
    } else if audit.blocks_ai_training {
        3
    } else if has_any_ai_rule {
        4
    } else {
        5
    };
    crate::i18n::text(POLICY_LABELS[index], en)
}

/// The messages of the policy labels (`locales/{en,de}/seo-issues.ftl`), in
/// the order [`infer_robots_policy`] tests them.
const POLICY_LABELS: [&str; 6] = [
    "seo-robots-policy-everything-blocked",
    "seo-robots-policy-ai-fully-blocked",
    "seo-robots-policy-ai-training-blocked-conservative",
    "seo-robots-policy-ai-training-blocked-search-allowed",
    "seo-robots-policy-ai-access-open",
    "seo-robots-policy-no-explicit-ai-rule",
];

/// The policy label stored in canonical English (AI visibility copies it from
/// the robots audit) in the requested language; any other text is returned
/// unchanged.
pub fn localize_policy_label(canonical: &str, en: bool) -> String {
    match POLICY_LABELS
        .iter()
        .find(|key| crate::i18n::text(key, true) == canonical)
    {
        Some(key) if !en => crate::i18n::text(key, false),
        _ => canonical.to_string(),
    }
}

// ─── Tests ───────────────────────────────────────────────────────────────────

/// Counter-cases of [`ROBOTS_TXT`], [`SITEMAP_NOINDEX`] (#777) and [`LLMS_TXT`]
/// (#1270).
#[cfg(test)]
pub(crate) fn counter_cases() {
    use crate::contracts::collection::{CollectionLog, CollectionState};
    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
            .block_on(f)
    }
    // Nothing answers on the discard port: no robots.txt verdict at all.
    let log = CollectionLog::new();
    let audit = block_on(audit_robots_txt(
        "http://127.0.0.1:9/page",
        Some("http://127.0.0.1:9/page"),
        true,
        "en",
        &log,
    ));
    assert!(
        audit.is_none(),
        "an unanswered request is no missing robots.txt"
    );
    let records = log.into_records();
    assert_eq!(records.len(), 1, "no sitemap check without robots.txt");
    assert_eq!(records[0].state, CollectionState::Failed);

    // An unreadable sitemap says nothing about the page.
    let checked = block_on(check_noindex_in_sitemap(
        "http://127.0.0.1:9/sitemap.xml",
        "http://127.0.0.1:9/page",
    ));
    assert_eq!(checked.state(), CollectionState::Failed);

    // An unanswered /llms.txt request is no missing file; a success answer
    // is judged by its body.
    let unanswered = block_on(fetch_llms_txt("http://127.0.0.1:9/page"));
    assert_eq!(unanswered.state(), CollectionState::Failed);
    for (is_html, body, expected) in [
        (
            true,
            "# Site\n- [Docs](https://example.com/docs)",
            LlmsTxtStatus::PresentInvalid,
        ),
        (
            false,
            "<!DOCTYPE html><html></html>",
            LlmsTxtStatus::PresentInvalid,
        ),
        (false, "  \n", LlmsTxtStatus::PresentInvalid),
        (
            false,
            "plain words without links",
            LlmsTxtStatus::PresentInvalid,
        ),
        (false, "# Example\n> Summary", LlmsTxtStatus::PresentValid),
        (
            false,
            "- https://example.com/docs",
            LlmsTxtStatus::PresentValid,
        ),
    ] {
        assert_eq!(classify_llms_txt(is_html, body), expected, "{body:?}");
    }
}

#[cfg(test)]
mod tests {
    /// Die Einordnung selbst liegt in web-checks und ist dort geprüft; hier
    /// steht nur, dass die Zuordnung auf diese Typen stimmt.
    fn bot_class(ua: &str) -> BotClass {
        web_checks::robots::classify_bot(ua).into()
    }

    use super::*;

    /// Answers `path` with a body, anything else with 404. `{base}` in a body
    /// is the server's own origin.
    fn serve(routes: Vec<(String, String)>) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let origin = base.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(&stream);
                let mut request_line = String::new();
                let _ = reader.read_line(&mut request_line);
                let mut header = String::new();
                while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
                    header.clear();
                }
                let path = request_line.split(' ').nth(1).unwrap_or("");
                let (status, body) = routes
                    .iter()
                    .find(|(p, _)| p == path)
                    .map_or(("404 Not Found", String::new()), |(_, body)| {
                        ("200 OK", body.replace("{base}", &origin))
                    });
                let _ = write!(
                    &stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        base
    }

    /// The noindex-in-sitemap answer for `{base}/hidden/`, with the recorded
    /// collection state.
    async fn noindex_in_sitemap(
        sitemaps: Vec<(String, String)>,
    ) -> (Option<bool>, crate::contracts::collection::CollectionState) {
        let mut routes = vec![(
            "/robots.txt".to_string(),
            "User-agent: *\nAllow: /\nSitemap: {base}/sitemap.xml\n".to_string(),
        )];
        routes.extend(sitemaps);
        let page = format!("{}/hidden/", serve(routes));
        let log = CollectionLog::new();
        let audit = audit_robots_txt(&page, Some(&page), true, "en", &log)
            .await
            .unwrap();
        let state = log
            .into_records()
            .into_iter()
            .find(|r| r.collector == SITEMAP_NOINDEX.id)
            .unwrap()
            .state;
        (audit.noindex_in_sitemap, state)
    }

    fn index(children: usize) -> (String, String) {
        let entries: String = (0..children)
            .map(|n| format!("<sitemap><loc>{{base}}/{n}.xml</loc></sitemap>"))
            .collect();
        (
            "/sitemap.xml".to_string(),
            format!("<sitemapindex>{entries}</sitemapindex>"),
        )
    }

    fn url_set(path: &str, page: &str) -> (String, String) {
        (
            path.to_string(),
            format!("<urlset><url><loc>{{base}}{page}</loc></url></urlset>"),
        )
    }

    #[tokio::test]
    async fn a_noindex_page_is_found_through_a_sitemap_index() {
        use crate::contracts::collection::CollectionState;
        let found = noindex_in_sitemap(vec![
            index(2),
            url_set("/0.xml", "/other"),
            url_set("/1.xml", "/hidden"),
        ])
        .await;
        assert_eq!(found, (Some(true), CollectionState::Measured));

        // A flat sitemap is read as before, and an unlisted page stays one.
        let flat = noindex_in_sitemap(vec![url_set("/sitemap.xml", "/hidden/")]).await;
        assert_eq!(flat, (Some(true), CollectionState::Measured));
        let unlisted = noindex_in_sitemap(vec![
            index(2),
            url_set("/0.xml", "/other"),
            url_set("/1.xml", "/more"),
        ])
        .await;
        assert_eq!(unlisted, (Some(false), CollectionState::Measured));
    }

    /// An unread part of the sitemap says nothing about the page.
    #[tokio::test]
    async fn an_unread_child_sitemap_is_no_unlisted_page() {
        use crate::contracts::collection::CollectionState;
        let missing_child = noindex_in_sitemap(vec![index(2), url_set("/0.xml", "/other")]).await;
        assert_eq!(missing_child, (None, CollectionState::Failed));
    }

    const SAMPLE: &str = r#"
User-agent: *
Disallow: /admin/
Allow: /

User-agent: GPTBot
Disallow: /

User-agent: Googlebot
Allow: /

Sitemap: https://example.com/sitemap.xml
Crawl-delay: 10
"#;

    #[test]
    fn test_parse_basic() {
        let audit = parse_robots_txt(SAMPLE, "de");
        assert!(!audit.has_wildcard_disallow_all);
        assert!(audit.blocks_ai_crawlers);
        assert!(audit
            .sitemaps
            .contains(&"https://example.com/sitemap.xml".to_string()));
    }

    #[test]
    fn test_wildcard_disallow_all() {
        let text = "User-agent: *\nDisallow: /\n";
        let audit = parse_robots_txt(text, "de");
        assert!(audit.has_wildcard_disallow_all);
    }

    #[test]
    fn test_bot_classification() {
        assert_eq!(bot_class("GPTBot"), BotClass::AiTraining);
        assert_eq!(bot_class("Googlebot"), BotClass::SearchEngine);
        assert_eq!(bot_class("CCBot"), BotClass::AiTraining);
        assert_eq!(bot_class("*"), BotClass::Wildcard);
        assert_eq!(bot_class("SomeRandomBot"), BotClass::Unknown);
        assert_eq!(bot_class("claudebot"), BotClass::AiTraining);
        assert_eq!(bot_class("ChatGPT-User"), BotClass::UserFetch);
        assert_eq!(bot_class("Google-Extended"), BotClass::AiMixed);
        assert_eq!(bot_class("ia_archiver"), BotClass::Archive);
        assert_eq!(bot_class("archive.org_bot"), BotClass::Archive);
        assert_eq!(bot_class("Applebot"), BotClass::SearchEngine);
        assert_eq!(bot_class("PerplexityBot"), BotClass::AiCitation);
        assert_eq!(bot_class("semrushbot"), BotClass::UnknownAi);
    }

    #[test]
    fn test_extract_base() {
        assert_eq!(
            extract_base("https://example.com/path?q=1"),
            "https://example.com"
        );
        assert_eq!(
            extract_base("http://sub.example.com/"),
            "http://sub.example.com"
        );
    }
}

#[cfg(test)]
mod policy_label_tests {
    use super::*;

    #[test]
    fn every_canonical_label_has_a_german_form_without_english() {
        for key in POLICY_LABELS {
            let english = crate::i18n::text(key, true);
            let german = crate::i18n::text(key, false);
            assert_eq!(localize_policy_label(&english, true), english);
            assert_eq!(localize_policy_label(&english, false), german);
            assert_ne!(english, german);
        }
        assert_eq!(
            localize_policy_label("something else", false),
            "something else"
        );
    }

    #[test]
    fn casoon_fixture_reports_policies_without_errors() {
        let txt = "\
User-agent: GPTBot
Disallow: /

User-agent: ClaudeBot
Disallow: /

User-agent: meta-externalagent
Disallow: /

User-agent: ia_archiver
Disallow: /

User-agent: archive.org_bot
Disallow: /
";
        let mut audit = parse_robots_txt_for_url(txt, Some("https://casoon.de/"), "en");
        audit.fetched = true;
        assert!(audit.blocks_ai_training);
        assert!(audit.blocks_ai_citation);
        assert!(audit.blocks_archive);
        assert!(!audit.blocks_search_engines);
        assert!(!audit.audited_path_blocked_for_search);

        let findings = collect_robots_findings(&audit);
        assert!(
            findings.iter().all(|f| f.kind == RobotsFindingKind::Policy),
            "expected only Policy findings, got: {findings:?}"
        );
        assert!(findings
            .iter()
            .any(|f| f.check == "robots_policy_ai_training_blocked"));
        assert!(findings
            .iter()
            .any(|f| f.check == "robots_policy_ai_citation_blocked"));
        assert!(findings
            .iter()
            .any(|f| f.check == "robots_policy_archive_blocked"));
    }

    #[test]
    fn disallow_all_and_partial_search_engine_blocks_produce_errors() {
        use crate::taxonomy::Severity;

        let mut full = parse_robots_txt_for_url(
            "User-agent: *\nDisallow: /\n",
            Some("https://example.com/"),
            "en",
        );
        full.fetched = true;
        let full_findings = collect_robots_findings(&full);
        assert!(full_findings
            .iter()
            .any(|f| f.check == "robots_disallow_all"
                && f.kind == RobotsFindingKind::Error
                && f.severity == Severity::Critical));

        let mut partial = parse_robots_txt_for_url(
            "User-agent: Googlebot\nDisallow: /shop/\n",
            Some("https://example.com/shop/item-1"),
            "en",
        );
        partial.fetched = true;
        assert!(partial.blocks_search_engines);
        assert!(partial.audited_path_blocked_for_search);
        let partial_findings = collect_robots_findings(&partial);
        assert!(partial_findings
            .iter()
            .any(|f| f.check == "robots_audited_page_blocked"
                && f.kind == RobotsFindingKind::Error
                && f.severity == Severity::High));
        assert!(partial_findings
            .iter()
            .any(|f| f.check == "robots_search_engine_blocked"
                && f.kind == RobotsFindingKind::Error
                && f.severity == Severity::High));
    }

    /// A CM4all robots.txt names the search engines and disallows only system
    /// paths and a pattern without leading `/`: homepage and content stay
    /// crawlable, so there is no restriction to report.
    const CM4ALL_ROBOTS: &str = "\
User-agent: Googlebot
User-agent: BingBot
User-agent: DuckDuckBot
Allow: /.cm4all/mediadb/
Allow: /.cm4all/sysdb/
Allow: /.cm4all/uproc.php/
Allow: /.cm4all/iproc.php/
Disallow: /.cm4all/
Disallow: *meta_robots-noindex

User-agent: *
Crawl-delay: 10
Allow: /.cm4all/mediadb/
Allow: /.cm4all/sysdb/
Allow: /.cm4all/uproc.php/
Disallow: /.cm4all/
Disallow: *meta_robots-noindex

Sitemap: https://bestattungshaus-wolff.de/sitemap.xml
";

    fn findings_for(txt: &str, url: &str) -> (RobotsAudit, Vec<RobotsFinding>) {
        let mut audit = parse_robots_txt_for_url(txt, Some(url), "en");
        audit.fetched = true;
        let findings = collect_robots_findings(&audit);
        (audit, findings)
    }

    #[test]
    fn system_path_disallows_do_not_restrict_search_engines() {
        for url in [
            "https://bestattungshaus-wolff.de/",
            "https://bestattungshaus-wolff.de/kontakt",
        ] {
            let (audit, findings) = findings_for(CM4ALL_ROBOTS, url);
            assert!(!audit.blocks_search_engines, "{url}");
            assert!(audit.blocked_search_engines.is_empty(), "{url}");
            assert!(!audit.audited_path_blocked_for_search, "{url}");
            let errors: Vec<_> = findings
                .iter()
                .filter(|f| f.kind == RobotsFindingKind::Error)
                .collect();
            assert!(errors.is_empty(), "{url}: {errors:?}");
        }
    }

    #[test]
    fn wildcard_pattern_blocks_the_page_it_matches() {
        // `*meta_robots-noindex` reaches a page whose URL carries it, query included.
        let (audit, findings) = findings_for(
            CM4ALL_ROBOTS,
            "https://bestattungshaus-wolff.de/seite?meta_robots-noindex",
        );
        assert!(audit.audited_path_blocked_for_search);
        assert_eq!(
            audit.blocked_search_engines,
            ["Googlebot", "BingBot", "DuckDuckBot"]
        );
        assert!(findings
            .iter()
            .any(|f| f.check == "robots_audited_page_blocked"));
    }

    #[test]
    fn disallow_root_for_a_search_engine_is_still_reported() {
        let (audit, findings) = findings_for(
            "User-agent: Googlebot\nDisallow: /\n\nUser-agent: *\nAllow: /\n",
            "https://example.com/kontakt",
        );
        assert_eq!(audit.blocked_search_engines, ["Googlebot"]);
        let restricted = findings
            .iter()
            .find(|f| f.check == "robots_search_engine_blocked")
            .expect("search engine restriction");
        assert_eq!(restricted.bots, ["Googlebot"]);
        assert!(restricted.message(true).contains("Googlebot"));
    }

    #[test]
    fn a_free_homepage_alone_does_not_hide_that_every_other_page_is_blocked() {
        let (audit, findings) = findings_for(
            "User-agent: Googlebot\nDisallow: /\nAllow: /$\n",
            "https://example.com/",
        );
        assert!(!audit.audited_path_blocked_for_search);
        assert_eq!(audit.blocked_search_engines, ["Googlebot"]);
        assert!(findings
            .iter()
            .any(|f| f.check == "robots_search_engine_blocked"));
    }

    fn search_checks(findings: &[RobotsFinding]) -> Vec<&'static str> {
        findings
            .iter()
            .filter(|f| f.kind == RobotsFindingKind::Error)
            .map(|f| f.check)
            .collect()
    }

    #[test]
    fn search_engines_without_a_group_follow_the_wildcard_group() {
        let txt = "User-agent: *\nDisallow: /\nAllow: /$\n";
        let (home, findings) = findings_for(txt, "https://example.com/");
        assert_eq!(home.blocked_search_engines, ["Googlebot", "Bingbot"]);
        assert_eq!(search_checks(&findings), ["robots_search_engine_blocked"]);
        for en in [true, false] {
            assert!(findings[0].message(en).contains("Googlebot, Bingbot"));
        }

        let (page, findings) = findings_for(txt, "https://example.com/kontakt");
        assert!(page.blocks_search_engines);
        assert_eq!(search_checks(&findings), ["robots_audited_page_blocked"]);
    }

    #[test]
    fn each_robots_situation_yields_one_search_finding() {
        for (txt, url, expected) in [
            (
                "User-agent: *\nDisallow: /\n",
                "https://example.com/",
                vec!["robots_disallow_all"],
            ),
            (
                "User-agent: *\nDisallow: /blog/\n",
                "https://example.com/blog/post",
                vec!["robots_audited_page_blocked"],
            ),
            (
                "User-agent: Googlebot\nAllow: /\n\nUser-agent: Bingbot\nAllow: /\n\n\
                 User-agent: *\nDisallow: /\nAllow: /$\n",
                "https://example.com/",
                vec![],
            ),
            (
                "User-agent: Googlebot\nDisallow: /\nAllow: /$\n\nUser-agent: *\nAllow: /\n",
                "https://example.com/",
                vec!["robots_search_engine_blocked"],
            ),
            (CM4ALL_ROBOTS, "https://bestattungshaus-wolff.de/", vec![]),
            (
                "User-agent: *\nDisallow: /.cm4all/\nDisallow: *meta_robots-noindex\n",
                "https://bestattungshaus-wolff.de/",
                vec![],
            ),
        ] {
            let (_, findings) = findings_for(txt, url);
            assert_eq!(search_checks(&findings), expected, "{txt:?} {url}");
        }
    }

    #[test]
    fn a_blocked_directory_does_not_restrict_search_engines() {
        for rules in ["Disallow: /admin/", "Disallow: /_"] {
            let (audit, findings) = findings_for(
                &format!("User-agent: Googlebot\n{rules}\n"),
                "https://example.com/",
            );
            assert!(!audit.blocks_search_engines, "{rules}");
            assert!(findings.is_empty(), "{rules}: {findings:?}");
        }
    }

    #[test]
    fn allow_wins_a_tie_and_end_anchor_limits_the_rule() {
        // `Allow: /$` frees exactly the homepage against `Disallow: /`.
        let txt = "User-agent: Googlebot\nDisallow: /\nAllow: /$\n";
        let (home, _) = findings_for(txt, "https://example.com/");
        assert!(!home.audited_path_blocked_for_search);
        let (page, findings) = findings_for(txt, "https://example.com/kontakt");
        assert!(page.audited_path_blocked_for_search);
        assert!(findings
            .iter()
            .any(|f| f.check == "robots_search_engine_blocked"));
    }

    const POLICY_AGENTS: [&str; 5] = [
        "GPTBot",
        "OAI-SearchBot",
        "ChatGPT-User",
        "ia_archiver",
        "dotbot",
    ];

    fn policy_audit(rules: &str) -> (RobotsAudit, Vec<RobotsFinding>) {
        let txt: String = POLICY_AGENTS
            .iter()
            .map(|agent| format!("User-agent: {agent}\n{rules}\n"))
            .collect();
        findings_for(&txt, "https://example.com/admin/page")
    }

    fn policy_flags(audit: &RobotsAudit) -> [bool; 5] {
        [
            audit.blocks_ai_training,
            audit.blocks_ai_citation,
            audit.blocks_user_fetch,
            audit.blocks_archive,
            audit.blocks_ai_crawlers,
        ]
    }

    #[test]
    fn rules_that_leave_the_root_free_restrict_no_policy() {
        for rules in [
            "Disallow: /admin/\n",
            "Disallow: /\nAllow: /\n",
            "Disallow: /\nAllow: /$\n",
            "Disallow:\n",
        ] {
            let (audit, findings) = policy_audit(rules);
            assert_eq!(policy_flags(&audit), [false; 5], "{rules:?}");
            assert!(findings.is_empty(), "{rules:?}: {findings:?}");
        }
    }

    #[test]
    fn rules_that_reach_the_root_restrict_every_policy() {
        for rules in ["Disallow: /\n", "Disallow: /*\n"] {
            let (audit, findings) = policy_audit(rules);
            assert_eq!(policy_flags(&audit), [true; 5], "{rules:?}");
            assert_eq!(findings.len(), 4, "{rules:?}: {findings:?}");
        }
    }

    #[test]
    fn policy_findings_name_only_groups_whose_merged_rules_block_the_root() {
        let (audit, findings) = findings_for(
            "User-agent: GPTBot\nDisallow: /\n\n\
             User-agent: CCBot\nDisallow: /admin/\n\n\
             User-agent: ClaudeBot\nDisallow: /\n\n\
             User-agent: ClaudeBot\nAllow: /\n\n\
             User-agent: GPTBot\nDisallow: /tmp/\n",
            "https://example.com/",
        );
        assert!(audit.blocks_ai_training);
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].bots, ["GPTBot"]);
    }

    #[test]
    fn policy_label_follows_the_effective_rules_of_a_mixed_bot() {
        let (mut audit, _) = findings_for(
            "User-agent: Google-Extended\nDisallow: /*\n",
            "https://example.com/",
        );
        // Citation off, training on: the label then depends on the mixed group alone.
        audit.blocks_ai_citation = false;
        audit.blocks_ai_training = true;
        assert_eq!(
            infer_robots_policy(&audit, true),
            "AI training blocked (conservative)"
        );
        audit.groups[0].allows.push("/*".to_string());
        assert_eq!(
            infer_robots_policy(&audit, true),
            "AI training blocked, AI search allowed"
        );
    }

    #[test]
    fn robots_policy_report_texts_never_claim_default_or_recommended() {
        let forbidden = [
            "standardkonfiguration",
            "(standard)",
            "empfohlen",
            "kein problem",
            "recommended default",
            "(default)",
            "not a problem",
        ];
        for key in [
            "pdf-robots-limit-ai-body",
            "pdf-robots-limit-ai-title",
            "pdf-robots-training-blocked-body",
            "pdf-robots-training-blocked-title",
        ] {
            for en in [false, true] {
                let msg = crate::i18n::text(key, en).to_ascii_lowercase();
                for word in forbidden {
                    assert!(
                        !msg.contains(word),
                        "robots policy text {key} (en={en}) must not contain '{word}': {msg}"
                    );
                }
            }
        }
    }
}
