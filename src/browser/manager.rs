//! Browser Manager - Chrome lifecycle management
//!
//! Handles launching Chrome in headless mode with optimized flags,
//! managing CDP connections, and graceful shutdown.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::browser::BrowserContextId;
use chromiumoxide::cdp::browser_protocol::target::{
    CreateBrowserContextParams, CreateTargetParams,
};
use chromiumoxide::Page;
use futures::StreamExt;
use tokio::sync::Mutex;
use tracing::{debug, info, warn};

use super::detection::{verify_executable, ChromeInfo};
use super::platform::Platform;
use super::provenance::{BrowserProvenance, HeadlessModeKind};
use super::resolver::{self, BrowserResolveOptions};
use super::types::DetectedBrowser;
use crate::error::{AuditError, Result};

/// Upper bound for a browser to start and accept a DevTools connection.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(15);

/// The shortest navigation budget of a throttled measurement, in seconds,
/// whatever the page timeout is (`BrowserManager::navigate_throttled`).
const THROTTLED_NAVIGATION_SECS: u64 = 60;

/// How much of the page timeout `goto()` may use: half of it, at least 10 s,
/// but never more than three quarters. The rest is for the readyState check
/// that decides when `goto()` does not return; a fixed 10 s left it nothing
/// with `-t 10` or less, so every page failed as a timeout.
fn goto_timeout(timeout: Duration) -> Duration {
    (timeout / 2).max(Duration::from_secs(10).min(timeout * 3 / 4))
}

/// Property set on the open document right before a navigation; only the
/// document that replaces it lacks it.
const NAVIGATION_MARK: &str = "__ams_previous_document";

static BROWSER_PROFILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Prefix of every Chrome profile directory this tool creates in the temp
/// dir: `auditmysite-chrome-<owner pid>-<nanos>-<n>`.
const PROFILE_PREFIX: &str = "auditmysite-chrome-";

/// chromiumoxide 0.9's default Chrome arguments, which it no longer adds
/// itself (`disable_default_args`, see `build_launch_args`), without the ones
/// `build_launch_args` sets on its own: `--lang`, `--disable-features`,
/// `--disable-default-apps`, `--metrics-recording-only`, `--no-first-run`.
const CHROMIUMOXIDE_DEFAULT_ARGS: &[&str] = &[
    "--disable-background-networking",
    "--enable-features=NetworkService,NetworkServiceInProcess",
    "--disable-background-timer-throttling",
    "--disable-backgrounding-occluded-windows",
    "--disable-breakpad",
    "--disable-client-side-phishing-detection",
    "--disable-component-extensions-with-background-pages",
    "--disable-dev-shm-usage",
    "--disable-hang-monitor",
    "--disable-ipc-flooding-protection",
    "--disable-popup-blocking",
    "--disable-prompt-on-repost",
    "--disable-renderer-backgrounding",
    "--disable-sync",
    "--force-color-profile=srgb",
    "--enable-automation",
    "--password-store=basic",
    "--use-mock-keychain",
    "--enable-blink-features=IdleDetection",
];

/// Orphaned profiles are reaped once per process, before the first launch.
static REAP_ORPHANS: std::sync::Once = std::sync::Once::new();

/// Which cookies, storage and cache pages of one run share (#787).
///
/// The choice is part of the measurement profile and is stored in the report:
/// the same URL measured under another policy is another measurement.
#[derive(
    clap::ValueEnum,
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum SessionPolicy {
    /// Every URL runs in a browser context of its own: no cookies, storage
    /// or cache survive from the pages audited before it, so order and
    /// repetition cannot change a result.
    #[default]
    #[value(name = "isolated")]
    Isolated,
    /// All pages share one browser profile; a consent choice, login or cart
    /// created by one page is seen by the next.
    #[value(name = "shared")]
    Shared,
}

impl SessionPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Isolated => "isolated",
            Self::Shared => "shared",
        }
    }
}

/// The languages a browser sends and reports when none are asked for
/// (`--accept-language`, #1110): American English, then English. A plain
/// list of language tags; Chrome derives the quality values itself.
pub const DEFAULT_ACCEPT_LANGUAGE: &str = "en-US,en";

/// Checks a `--accept-language` value: one to eight comma-separated language
/// tags (`de-DE,de`), no spaces and no quality values.
///
/// Chrome's `--accept-lang` takes the plain list and writes the `;q=` values
/// of the header itself. A value that already carries one (`en;q=0.9`) is not
/// understood as a quality: the tool used to pass `en-US,en;q=0.9` and sent
/// `en-US,en;q=0.9,en;q=0.9;q=0.8`, with `navigator.languages` holding the
/// entry `en;q=0.9`.
pub fn validate_accept_language(value: &str) -> std::result::Result<(), String> {
    let well_formed = |tag: &str| {
        let mut parts = tag.split('-');
        let primary_ok = parts.next().is_some_and(|p| {
            (2..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphabetic())
        });
        primary_ok
            && parts
                .all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
    };
    let tags: Vec<&str> = value.split(',').collect();
    if tags.len() > 8 || !tags.iter().all(|tag| well_formed(tag)) {
        return Err(format!(
            "invalid --accept-language `{value}`: expected one to eight comma-separated language tags such as `de-DE,de` (no spaces, no quality values: Chrome adds them)"
        ));
    }
    Ok(())
}

/// The `Accept-Language` header for a plain list of tags, written the way
/// Chrome writes it: the first tag as is, every further one with a quality
/// that falls by 0.1 (`de-DE,de;q=0.9,en-US;q=0.8`).
fn accept_language_header(languages: &[&str]) -> String {
    languages
        .iter()
        .enumerate()
        .map(|(rank, tag)| {
            if rank == 0 {
                (*tag).to_string()
            } else {
                format!("{tag};q=0.{}", 10usize.saturating_sub(rank).max(1))
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Browser configuration options
#[derive(Debug, Clone)]
pub struct BrowserOptions {
    /// Manual Chrome path override
    pub chrome_path: Option<String>,
    /// Run in headless mode (default: true)
    pub headless: bool,
    /// Disable GPU acceleration (default: true for headless)
    pub disable_gpu: bool,
    /// Disable sandbox (required for Docker/root)
    pub no_sandbox: bool,
    /// Disable images for faster loading
    pub disable_images: bool,
    /// Window size for consistent viewport
    pub window_size: (u32, u32),
    /// Page load timeout in seconds
    pub timeout_secs: u64,
    /// Enable verbose browser logging
    pub verbose: bool,
    /// Override the user-agent string (None = use default browser simulation UA)
    pub user_agent_override: Option<String>,
    /// Report every page as focused and visible (CDP focus emulation). Only
    /// parallel batch pages need it; see [`BrowserManager::new_page`].
    pub focus_emulation: bool,
    /// Whether the pages of a pool share cookies and storage (#787).
    pub session: SessionPolicy,
    /// Languages the browser sends as `Accept-Language` and reports as
    /// `navigator.languages`, a validated plain list (see
    /// [`validate_accept_language`]). Fixed per browser: the header would
    /// otherwise follow the machine's language and a run could not be
    /// reproduced elsewhere (#1110).
    pub accept_language: String,
}

impl Default for BrowserOptions {
    fn default() -> Self {
        Self {
            chrome_path: None,
            headless: true,
            disable_gpu: true,
            no_sandbox: false,
            disable_images: false,
            window_size: (1920, 1080),
            timeout_secs: 30,
            verbose: false,
            user_agent_override: None,
            focus_emulation: false,
            session: SessionPolicy::default(),
            accept_language: DEFAULT_ACCEPT_LANGUAGE.to_string(),
        }
    }
}

/// Browser Manager - handles Chrome lifecycle
pub struct BrowserManager {
    browser: Browser,
    chrome_info: ChromeInfo,
    provenance: BrowserProvenance,
    options: BrowserOptions,
    user_data_dir: PathBuf,
    _handler: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

/// Why no launch strategy started the browser.
pub(super) struct LaunchFailure {
    pub reason: String,
    /// The browser started but never offered a DevTools endpoint in time
    pub timed_out: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct LaunchPlan {
    headless_mode: HeadlessModeKind,
    disable_gpu: bool,
    pub(super) label: &'static str,
}

/// The URL the loaded document was served from: the browser's current URL,
/// else the requested one. Modules that ask what belongs to the page (its
/// host, its canonical) read this, never the requested URL: an entry on
/// `example.com` may be served by `www.example.com`.
pub(crate) async fn document_url(page: &Page, requested: &str) -> String {
    page.url()
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| requested.to_string())
}

impl BrowserManager {
    /// Create a new BrowserManager with default options
    pub async fn new() -> Result<Self> {
        Self::with_options(BrowserOptions::default()).await
    }

    /// Create a new BrowserManager with custom options
    ///
    /// The browser is chosen by [`resolver::resolve_browser`]. An automatically
    /// selected browser that fails to start hands over to the next viable
    /// candidate; every failed attempt is kept in the final error. An explicit
    /// path is never replaced silently.
    pub async fn with_options(options: BrowserOptions) -> Result<Self> {
        REAP_ORPHANS.call_once(|| {
            let reaped = reap_orphaned_profiles(&std::env::temp_dir());
            if reaped > 0 {
                info!(
                    "Removed {} orphaned browser profile(s) of ended runs",
                    reaped
                );
            }
        });

        let resolve_opts = BrowserResolveOptions {
            browser_path: options.chrome_path.clone(),
            browser_preference: None,
            strict: false,
            fallback_to_auto: false,
        };

        let resolved = resolver::resolve_browser(&resolve_opts)?;
        let mut manager = Self::launch_chain(resolved.launch_chain(), options).await?;
        manager
            .provenance
            .record_discarded(resolved.discarded_before_launch());
        Ok(manager)
    }

    /// Launch the first browser of `chain` that starts, in order.
    pub(crate) async fn launch_chain(
        chain: Vec<DetectedBrowser>,
        options: BrowserOptions,
    ) -> Result<Self> {
        let mut attempts: Vec<String> = Vec::new();

        for browser in chain {
            let launched_before = attempts.len() as u32;
            let chrome_info = ChromeInfo::from(&browser);
            info!(
                "Trying {}: {} v{}",
                browser.kind.display_name(),
                browser.path.display(),
                browser.version.as_deref().unwrap_or("unknown")
            );

            if let Err(e) = verify_executable(&browser.path) {
                warn!("{} skipped: {}", browser.path.display(), e);
                attempts.push(format!("{}: {}", browser.path.display(), e));
                continue;
            }

            let user_data_dir = Self::create_user_data_dir()?;
            match Self::launch_one(
                &browser.path,
                chrome_info.version.as_deref(),
                &user_data_dir,
                &options,
                LAUNCH_TIMEOUT,
            )
            .await
            {
                Ok((chromium, mut handler, plan)) => {
                    let handler_task = tokio::spawn(async move {
                        while let Some(event) = handler.next().await {
                            debug!("Browser event: {:?}", event);
                        }
                    });

                    info!(
                        "Browser launched successfully with strategy '{}'",
                        plan.label
                    );

                    // Detection may not have a version (`--version` is
                    // optional); the browser's own answer fills the gap.
                    let version = match chrome_info.version.clone() {
                        Some(version) => Some(version),
                        None => chromium
                            .version()
                            .await
                            .ok()
                            .and_then(|v| v.product.split('/').nth(1).map(str::to_string)),
                    };
                    let mut provenance = BrowserProvenance::new(
                        browser.kind,
                        browser.source,
                        version,
                        Platform::current(),
                        plan.headless_mode,
                    );
                    provenance.record_discarded(launched_before);

                    return Ok(Self {
                        browser: chromium,
                        chrome_info,
                        provenance,
                        options,
                        user_data_dir,
                        _handler: Arc::new(Mutex::new(Some(handler_task))),
                    });
                }
                Err(failure) => {
                    let _ = std::fs::remove_dir_all(&user_data_dir);
                    warn!(
                        "{} failed to launch: {}",
                        browser.path.display(),
                        failure.reason
                    );
                    attempts.push(format!("{}: {}", browser.path.display(), failure.reason));
                }
            }
        }

        Err(AuditError::BrowserLaunchFailed {
            reason: attempts.join(" || "),
        })
    }

    /// Start `browser_path` headless and connect over CDP, trying the launch
    /// strategies in order. The `Err` carries one entry per strategy. A launch
    /// that times out ends the attempt: another flag set will not cure a
    /// browser that never answers.
    pub(super) async fn launch_one(
        browser_path: &Path,
        version: Option<&str>,
        user_data_dir: &Path,
        options: &BrowserOptions,
        launch_timeout: Duration,
    ) -> std::result::Result<(Browser, chromiumoxide::Handler, LaunchPlan), LaunchFailure> {
        let mut launch_errors = Vec::new();
        let mut timed_out = false;

        for plan in Self::launch_plans(options) {
            let config = Self::build_browser_config(
                browser_path,
                user_data_dir,
                options,
                plan,
                version,
                launch_timeout,
            )
            .map_err(|e| LaunchFailure {
                reason: e.to_string(),
                timed_out: false,
            })?;

            info!(
                "Launching browser with strategy '{}' (headless={:?}, disable_gpu={})",
                plan.label, plan.headless_mode, plan.disable_gpu
            );

            match Browser::launch(config).await {
                Ok((browser, handler)) => return Ok((browser, handler, plan)),
                Err(e) => {
                    debug!("Browser launch strategy '{}' failed: {}", plan.label, e);
                    launch_errors.push(format!("{}: {}", plan.label, e));
                    if matches!(e, chromiumoxide::error::CdpError::LaunchTimeout(_)) {
                        timed_out = true;
                        break;
                    }
                }
            }
        }

        Err(LaunchFailure {
            reason: launch_errors.join(" | "),
            timed_out,
        })
    }

    /// Build Chrome launch arguments based on options
    fn launch_plans(options: &BrowserOptions) -> Vec<LaunchPlan> {
        if !options.headless {
            return vec![LaunchPlan {
                headless_mode: HeadlessModeKind::Headful,
                disable_gpu: options.disable_gpu,
                label: "headful",
            }];
        }

        let mut plans = vec![
            LaunchPlan {
                headless_mode: HeadlessModeKind::New,
                disable_gpu: options.disable_gpu,
                label: "headless-new",
            },
            LaunchPlan {
                headless_mode: HeadlessModeKind::Legacy,
                disable_gpu: options.disable_gpu,
                label: "headless-legacy",
            },
        ];

        if options.disable_gpu {
            plans.push(LaunchPlan {
                headless_mode: HeadlessModeKind::Legacy,
                disable_gpu: false,
                label: "headless-legacy-gpu-enabled",
            });
        }

        plans
    }

    fn build_browser_config(
        browser_path: &std::path::Path,
        user_data_dir: &std::path::Path,
        options: &BrowserOptions,
        plan: LaunchPlan,
        chrome_version: Option<&str>,
        launch_timeout: Duration,
    ) -> Result<BrowserConfig> {
        let builder = BrowserConfig::builder()
            .chrome_executable(browser_path)
            .user_data_dir(user_data_dir)
            .window_size(options.window_size.0, options.window_size.1);
        // chromiumoxide 0.9 no longer exports its `HeadlessMode`; its builder
        // starts in legacy headless mode and switches through these two calls.
        let builder = match plan.headless_mode {
            HeadlessModeKind::Headful => builder.with_head(),
            HeadlessModeKind::New => builder.new_headless_mode(),
            HeadlessModeKind::Legacy => builder,
        };
        let mut builder = builder
            .launch_timeout(launch_timeout)
            .viewport(None)
            .disable_default_args();
        // chromiumoxide 0.9 takes an argument as key and values and writes the
        // leading `--` itself: a whole `"--key=value"` string would reach Chrome
        // as `----key=value` and be ignored. A key it also sets, such as
        // `disable-features`, has its values joined with ours.
        let launch_args = Self::build_launch_args(options, plan.disable_gpu, chrome_version);
        for raw in &launch_args {
            let arg = raw.strip_prefix("--").unwrap_or(raw);
            builder = match arg.split_once('=') {
                Some((key, value)) => builder.arg((key, value)),
                None => builder.arg(arg),
            };
        }

        if options.no_sandbox {
            builder = builder.no_sandbox();
        }

        builder
            .build()
            .map_err(|e| AuditError::BrowserLaunchFailed {
                reason: e.to_string(),
            })
    }

    fn build_launch_args(
        options: &BrowserOptions,
        disable_gpu: bool,
        chrome_version: Option<&str>,
    ) -> Vec<String> {
        let version = chrome_version.unwrap_or("131.0.0.0");
        // The trailing `auditmysite/<version>` token lets a site owner keep
        // audit runs out of their analytics (match the User-Agent), as
        // `Chrome-Lighthouse` does. A token in the User-Agent, unlike a custom
        // request header, triggers no CORS preflight on cross-origin requests.
        let user_agent = options.user_agent_override.clone().unwrap_or_else(|| {
            format!(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{} Safari/537.36 auditmysite/{}",
                version,
                env!("CARGO_PKG_VERSION")
            )
        });

        // chromiumoxide's own defaults are switched off (`disable_default_args`):
        // it joins the values of a repeated key, so its `--lang=en_US` and ours
        // would reach Chrome as one invalid `--lang=en_US,de-DE`. Its other
        // defaults are passed here instead, `TranslateUI` in `--disable-features`
        // below.
        let mut args: Vec<String> = CHROMIUMOXIDE_DEFAULT_ARGS
            .iter()
            .map(|a| a.to_string())
            .collect();
        args.extend([
            // Note: headless mode, user data dir, window size, and sandbox
            // are configured through BrowserConfig and should not be duplicated here.
            "--no-default-browser-check".to_string(),
            "--disable-translate".to_string(),
            "--disable-infobars".to_string(),
            // Suppress first-run dialogs and visible windows (important on Windows)
            "--no-first-run".to_string(),
            "--disable-default-apps".to_string(),
            "--hide-crash-restore-bubble".to_string(),
            "--disable-session-crashed-bubble".to_string(),
            // Site isolation off (IsolateOrigins, site-per-process and the
            // trial switch): cross-site iframes then render in the page's own
            // process, so the frame pass (`audit::frames`) reaches them
            // through the page session like any other frame (#720). With it
            // on, a cross-site frame lives in its own renderer, which
            // chromiumoxide gives no session to. The profile is fresh and
            // holds no user data, so the process boundary between sites
            // protects nothing here. Should Chrome ever ignore these flags,
            // such frames show up again as `skipped: cross_origin`.
            "--disable-features=TranslateUI,ChromeWhatsNewUI,MediaRouter,DialMediaRouteProvider,IsolateOrigins,site-per-process".to_string(),
            "--disable-site-isolation-trials".to_string(),
            "--metrics-recording-only".to_string(),
            "--mute-audio".to_string(),
            // Autoplay with sound without a user gesture. Headless Chrome
            // blocks it, so every autoplaying medium would read `paused` and
            // `media/audio-autoplay-measured` could never see one playing. A
            // visitor can get the worst case: Chrome lets autoplay with sound
            // through once the site has media engagement. The measure is the
            // element's own state; `--mute-audio` above keeps the machine
            // quiet without touching `muted`.
            "--autoplay-policy=no-user-gesture-required".to_string(),
            "--hide-scrollbars".to_string(),
            // Suppress navigator.webdriver and other headless signals that trigger bot detection
            "--disable-blink-features=AutomationControlled".to_string(),
            // Use the real installed Chrome version in the UA to avoid bot-detection fingerprint mismatch
            format!("--user-agent={}", user_agent),
            // Language header — many bot detectors reject requests with no Accept-Language.
            // `--accept-lang` is a plain list (Chrome writes the q-values);
            // `--lang` is the UI locale and alone leaves the header to the
            // machine's language.
            format!(
                "--lang={}",
                options.accept_language.split(',').next().unwrap_or("en-US")
            ),
            format!("--accept-lang={}", options.accept_language),
        ]);

        if disable_gpu {
            args.push("--disable-gpu".to_string());
            args.push("--disable-software-rasterizer".to_string());
        }

        if options.disable_images {
            args.push("--blink-settings=imagesEnabled=false".to_string());
        }

        // Windows: additional flags to prevent visible window flashes
        #[cfg(target_os = "windows")]
        {
            args.push("--disable-background-mode".to_string());
            args.push("--disable-extensions".to_string());
        }

        args
    }

    pub(super) fn create_user_data_dir() -> Result<PathBuf> {
        let pid = std::process::id();
        let nonce = BROWSER_PROFILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| AuditError::BrowserLaunchFailed {
                reason: format!("Failed to create browser profile timestamp: {}", e),
            })?
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("{PROFILE_PREFIX}{}-{}-{}", pid, unique, nonce));
        std::fs::create_dir_all(&dir).map_err(|e| AuditError::BrowserLaunchFailed {
            reason: format!(
                "Failed to create browser profile directory {}: {}",
                dir.display(),
                e
            ),
        })?;
        Ok(dir)
    }

    /// The languages this browser sends and reports (`--accept-language`).
    pub fn accept_language(&self) -> &str {
        &self.options.accept_language
    }

    /// The session policy this browser was launched with.
    pub fn session_policy(&self) -> SessionPolicy {
        self.options.session
    }

    /// Create a new page (tab) in the browser's default context.
    pub async fn new_page(&self) -> Result<Page> {
        self.new_page_in(None, true).await
    }

    /// Create a page in a browser context of its own: no cookies, storage or
    /// cache are shared with any other page (session policy `isolated`).
    /// Dispose the context with [`Self::dispose_context`] when the page is
    /// done.
    pub async fn new_isolated_page(&self) -> Result<(Page, BrowserContextId)> {
        self.isolated_page(true).await
    }

    /// Like [`Self::new_isolated_page`], but the visitor sends no
    /// Do-Not-Track / Global Privacy Control signal: the page behaves as for
    /// an ordinary first visit. The privacy first-visit capture needs this,
    /// because a site that honours the signal would hide the trackers a
    /// regular visitor receives.
    pub async fn new_first_visit_page(&self) -> Result<(Page, BrowserContextId)> {
        self.isolated_page(false).await
    }

    async fn isolated_page(&self, privacy_signals: bool) -> Result<(Page, BrowserContextId)> {
        let context = self
            .browser
            .create_browser_context(CreateBrowserContextParams::default())
            .await
            .map_err(|e| AuditError::BrowserLaunchFailed {
                reason: format!("Failed to create isolated browser context: {e}"),
            })?;
        match self
            .new_page_in(Some(context.clone()), privacy_signals)
            .await
        {
            Ok(page) => Ok((page, context)),
            Err(e) => {
                self.dispose_context(context).await;
                Err(e)
            }
        }
    }

    /// Every cookie a browser context holds, whatever host set it. Unlike
    /// `Network.getCookies` of a page, this is not limited to the cookies that
    /// would be sent to the page's own URL.
    pub async fn context_cookies(
        &self,
        context: &BrowserContextId,
    ) -> Result<Vec<chromiumoxide::cdp::browser_protocol::network::Cookie>> {
        use chromiumoxide::cdp::browser_protocol::storage::GetCookiesParams;
        let params = GetCookiesParams {
            browser_context_id: Some(context.clone()),
        };
        let response = self
            .browser
            .execute(params)
            .await
            .map_err(|e| AuditError::CdpError(format!("Storage.getCookies: {e}")))?;
        Ok(response.result.cookies.clone())
    }

    /// Drop a context created by [`Self::new_isolated_page`] with everything
    /// it stored.
    pub async fn dispose_context(&self, context: BrowserContextId) {
        if let Err(e) = self.browser.dispose_browser_context(context).await {
            warn!("Failed to dispose browser context: {e}");
        }
    }

    /// How many non-default browser contexts Chrome holds right now. Lets a
    /// test see that an isolated page's context is gone once the page is
    /// (#856).
    #[doc(hidden)]
    pub async fn browser_context_count(&self) -> Result<usize> {
        use chromiumoxide::cdp::browser_protocol::target::GetBrowserContextsParams;
        let response = self
            .browser
            .execute(GetBrowserContextsParams::default())
            .await
            .map_err(|e| AuditError::BrowserLaunchFailed {
                reason: format!("Failed to list browser contexts: {e}"),
            })?;
        Ok(response.result.browser_context_ids.len())
    }

    async fn new_page_in(
        &self,
        context: Option<BrowserContextId>,
        privacy_signals: bool,
    ) -> Result<Page> {
        use chromiumoxide::cdp::browser_protocol::emulation::SetFocusEmulationEnabledParams;
        use chromiumoxide::cdp::browser_protocol::page::AddScriptToEvaluateOnNewDocumentParams;

        let mut target = CreateTargetParams::new("about:blank");
        target.browser_context_id = context;
        let page =
            self.browser
                .new_page(target)
                .await
                .map_err(|e| AuditError::BrowserLaunchFailed {
                    reason: format!("Failed to create new page: {}", e),
                })?;

        // Tabs of one window are hidden except the active one: a hidden page
        // never runs requestAnimationFrame and has no focus. In a batch that
        // timed out the tab walk on 7 of 10 pages and measured focus
        // differently than a single-URL run of the same page. Focus
        // emulation makes every tab focused and visible; an own window per
        // page did the same but stalled Chrome with several heavy sites
        // rendering at once.
        //
        // Only for parallel pages. A lone page is the active tab anyway, and
        // with emulation a full Chrome on macOS stalled completely in 3 of 6
        // single-URL audits of www.deutschebahn.com (every CDP command timed
        // out, the audit ran past rankinglab's 12-minute limit); without it
        // 6 of 6 finished with identical results.
        if self.options.focus_emulation {
            page.execute(SetFocusEmulationEnabledParams::new(true))
                .await
                .map_err(|e| AuditError::BrowserLaunchFailed {
                    reason: format!("Failed to enable focus emulation: {}", e),
                })?;
        }

        // Patch navigator.webdriver = undefined on every document load.
        // --disable-blink-features=AutomationControlled removes it at the Blink level,
        // but some sites probe it via JS after load; this CDP injection covers that gap.
        let _ = page
            .execute(AddScriptToEvaluateOnNewDocumentParams::new(
                "Object.defineProperty(navigator,'webdriver',{get:()=>undefined});",
            ))
            .await;

        // The languages are set on the page itself, not only at launch: a
        // browser context other than the default one (a batch under the
        // `isolated` session policy) ignores `--accept-lang` and falls back to
        // the list of the UI locale (`de-DE,de,en-US,en` for `de-DE`), so the
        // header would differ between a single run and a batch (#1110).
        let languages: Vec<&str> = self.options.accept_language.split(',').collect();
        let _ = page
            .execute(AddScriptToEvaluateOnNewDocumentParams::new(format!(
                "(() => {{ const l = Object.freeze({}); \
                 Object.defineProperty(Navigator.prototype, 'languages', {{ get: () => l, configurable: true }}); \
                 Object.defineProperty(Navigator.prototype, 'language', {{ get: () => l[0], configurable: true }}); }})();",
                serde_json::json!(languages)
            )))
            .await;

        if privacy_signals {
            // Send Do-Not-Track / Global Privacy Control on every request, and
            // expose the matching JS-visible navigator properties (headers alone
            // aren't visible to page scripts that check `navigator.doNotTrack`/
            // `navigator.globalPrivacyControl` instead of the request headers).
            // This is a real, non-blocking privacy signal sent by actual
            // browsers (Firefox, Brave) -- it identifies the visit as
            // opted-out-of-tracking, not as a bot, so it carries none of the
            // detection/blocking risk a custom "bot" User-Agent would. Best
            // effort by design: GA4/Hotjar-style tools mostly ignore it, but
            // GPC is increasingly honored by CMPs under US state privacy law
            // (CPRA/Colorado/Connecticut) and by consent-mode-aware setups. An
            // audit visit shouldn't pollute the site owner's real analytics
            // regardless, so this is unconditional rather than opt-in.
            let _ = page
                .execute(AddScriptToEvaluateOnNewDocumentParams::new(
                    "Object.defineProperty(navigator,'doNotTrack',{get:()=>'1'});\
                     Object.defineProperty(navigator,'globalPrivacyControl',{get:()=>true});",
                ))
                .await;
        }
        self.apply_request_headers(&page, privacy_signals).await;

        Ok(page)
    }

    /// Sets the headers every request of `page` carries: `Accept-Language`
    /// and, with `privacy_signals`, `DNT` and `Sec-GPC`.
    ///
    /// The headers only apply while the CDP `Network` domain is enabled on
    /// the page (the audit pipeline enables it before its first navigation
    /// and leaves it on, #1110).
    async fn apply_request_headers(&self, page: &Page, privacy_signals: bool) {
        use chromiumoxide::cdp::browser_protocol::network::{Headers, SetExtraHttpHeadersParams};

        let languages: Vec<&str> = self.options.accept_language.split(',').collect();
        let mut headers = serde_json::json!({
            "Accept-Language": accept_language_header(&languages),
        });
        if privacy_signals {
            headers["DNT"] = "1".into();
            headers["Sec-GPC"] = "1".into();
        }
        let _ = page
            .execute(SetExtraHttpHeadersParams::new(Headers::new(headers)))
            .await;
    }

    /// Navigate a page to a URL and wait for load.
    ///
    /// When the loaded document is a transient refresh interstitial (a bot or
    /// traffic check such as berlin.de's "Einen Augenblick bitte / Just a moment
    /// please" that sends the visitor back to the requested URL via a short
    /// `<meta http-equiv="refresh">`), the refresh is followed so that the audit
    /// sees the page a visitor ends up reading, not the interstitial. A genuine
    /// meta-refresh redirect to another page is not followed: the requested page
    /// is loaded again, its pending refresh is cancelled once it has finished
    /// loading, and it is audited as served.
    ///
    /// Returns what was done about a short meta refresh, `None` when the
    /// loaded document had none.
    pub async fn navigate(&self, page: &Page, url: &str) -> Result<Option<MetaRefresh>> {
        self.navigate_within(page, url, self.options.timeout_secs)
            .await
    }

    /// Navigate for a throttled measurement. The mobile throttle slows the
    /// page down by a factor, so a page timeout that is generous for the
    /// unthrottled load can end the throttled one before the page painted,
    /// and the measurement then falls back to the unthrottled run (#1367).
    /// The throttled load therefore gets at least 60 s, whatever the page
    /// timeout is.
    pub async fn navigate_throttled(&self, page: &Page, url: &str) -> Result<Option<MetaRefresh>> {
        self.navigate_within(
            page,
            url,
            self.options.timeout_secs.max(THROTTLED_NAVIGATION_SECS),
        )
        .await
    }

    async fn navigate_within(
        &self,
        page: &Page,
        url: &str,
        timeout_secs: u64,
    ) -> Result<Option<MetaRefresh>> {
        self.load(page, url, timeout_secs).await?;
        let refresh = follow_refresh_interstitial(page, url).await;
        if refresh.is_some_and(|r| r.outcome == MetaRefreshOutcome::RedirectNotFollowed) {
            info!(
                "Meta refresh on {} leads to another page; auditing the requested page as served",
                url
            );
            self.load(page, url, timeout_secs).await?;
            cancel_pending_refresh(page).await;
        }
        Ok(refresh)
    }

    /// Navigate once (with retry) and wait until the document is interactive.
    async fn load(&self, page: &Page, url: &str, timeout_secs: u64) -> Result<()> {
        let timeout = Duration::from_secs(timeout_secs);
        let max_retries = 1;
        let mut last_error = None;

        for attempt in 0..=max_retries {
            if attempt > 0 {
                warn!(
                    "Retrying navigation to {} (attempt {}/{})",
                    url,
                    attempt + 1,
                    max_retries + 1
                );
                tokio::time::sleep(Duration::from_secs(2)).await;
            }

            // Step 1: fire goto() with a shorter timeout.
            // chromiumoxide's goto() waits for the CDP Page.navigate response, which some
            // sites (e.g. Astro View Transitions, aggressive keep-alive) never send back
            // cleanly. We treat a goto timeout as a soft failure and check readyState next.
            let goto_timeout = goto_timeout(timeout);
            // Mark the document that is open now. After a goto timeout the
            // navigation may still be in flight and the document that is
            // still open says `complete`: without the mark the poll below
            // cannot tell the old page from the new one, and a throttled
            // pass reads the page of the pass before it (#1367).
            // Bounded: while the navigation of the attempt before is still in
            // flight (a server that never answers) the evaluate can wait for
            // it without end, and nothing else would cut the retry short.
            let _ = tokio::time::timeout(
                Duration::from_secs(5),
                page.evaluate(format!("window.{NAVIGATION_MARK} = true")),
            )
            .await;
            let started = tokio::time::Instant::now();
            let goto_result = tokio::time::timeout(goto_timeout, page.goto(url)).await;
            let goto_timed_out = goto_result.is_err();

            let hard_navigation_error = match goto_result {
                Ok(Ok(_)) => None,
                Ok(Err(e)) => {
                    // CDP returned an explicit error (SSL, DNS, etc.)
                    let msg = e.to_string();
                    if msg.contains("ERR_") || msg.contains("net::") {
                        Some(AuditError::NavigationFailed {
                            url: url.to_string(),
                            reason: msg,
                        })
                    } else {
                        None
                    }
                }
                Err(_) => {
                    // goto() timed out — page may still be loading in Chrome
                    debug!("goto() timed out for {}; checking readyState", url);
                    None
                }
            };

            if let Some(err) = hard_navigation_error {
                last_error = Some(err);
                continue;
            }

            // Step 2: poll document.readyState until interactive/complete or timeout.
            // What goto() did not use of the page timeout is left for the poll.
            let remaining = timeout.saturating_sub(started.elapsed());
            let dom_ready = tokio::time::timeout(remaining, async {
                loop {
                    let probe = if goto_timed_out {
                        format!("window.{NAVIGATION_MARK} ? 'previous' : document.readyState")
                    } else {
                        "document.readyState".to_string()
                    };
                    if let Ok(result) = page.evaluate(probe).await {
                        let state = result.value().and_then(|v| v.as_str()).unwrap_or("");
                        if state == "complete" || state == "interactive" {
                            return true;
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            })
            .await
            .unwrap_or(false);

            if dom_ready {
                debug!("Successfully navigated to: {}", url);
                return Ok(());
            }

            last_error = Some(AuditError::PageLoadTimeout {
                url: url.to_string(),
                timeout_secs,
            });
        }

        Err(last_error.unwrap_or(AuditError::NavigationFailed {
            url: url.to_string(),
            reason: "Navigation failed with no recorded error".to_string(),
        }))
    }

    /// Get Chrome installation info
    pub fn chrome_info(&self) -> &ChromeInfo {
        &self.chrome_info
    }

    /// Get Chrome binary path
    pub fn chrome_path(&self) -> &PathBuf {
        &self.chrome_info.path
    }

    /// Get Chrome version
    pub fn chrome_version(&self) -> Option<&str> {
        self.chrome_info.version.as_deref()
    }

    /// Which browser measures: product, version, source, platform, headless
    /// mode and failover, without paths (#787).
    pub fn provenance(&self) -> &BrowserProvenance {
        &self.provenance
    }

    /// Whether this browser session runs headless. Exposed for report
    /// provenance without leaking executable paths or launch arguments.
    pub fn is_headless(&self) -> bool {
        self.options.headless
    }

    /// Close the browser gracefully
    pub async fn close(mut self) -> Result<()> {
        info!("Closing browser...");

        if let Ok(pages) = self.browser.pages().await {
            for page in pages {
                match page.close().await {
                    Ok(_) => {}
                    // The list can still hold a page closed a moment ago
                    // (`run_single_audit` closes its own): already gone.
                    Err(e) if e.to_string().contains("Session with given id not found") => {
                        debug!("Page already closed: {}", e);
                    }
                    Err(e) => warn!("Failed to close page: {}", e),
                }
            }
        }

        // Close the Chrome process explicitly so chromiumoxide's own `Drop`
        // (which runs when `self.browser` is dropped below) sees the child
        // already exited instead of logging its own "was not closed
        // manually" warning on every single run.
        if let Err(e) = self.browser.close().await {
            warn!("Failed to close browser: {}", e);
        }
        if let Err(e) = self.browser.wait().await {
            warn!("Failed to wait for browser process exit: {}", e);
        }

        if let Err(e) = std::fs::remove_dir_all(&self.user_data_dir) {
            warn!(
                "Failed to remove browser profile directory {}: {}",
                self.user_data_dir.display(),
                e
            );
        }

        info!("Browser closed");
        Ok(())
    }
}

impl Drop for BrowserManager {
    fn drop(&mut self) {
        // `close()` already removes the profile directory on the graceful
        // path; this is a backstop for panics and early returns that skip
        // it, so a crashed audit doesn't leak a Chrome profile directory
        // under the OS temp dir forever (#QA-041). Only synchronous
        // filesystem cleanup is possible here — `Drop` can't run the async
        // CDP page-close calls `close()` does, but the Chrome child process
        // itself is already handled by `Browser`'s own `kill_on_drop`.
        if self.user_data_dir.exists() {
            if let Err(e) = std::fs::remove_dir_all(&self.user_data_dir) {
                warn!(
                    "Failed to remove browser profile directory {} on drop: {}",
                    self.user_data_dir.display(),
                    e
                );
            }
        }
    }
}

impl std::fmt::Debug for BrowserManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserManager")
            .field("chrome_info", &self.chrome_info)
            .field("options", &self.options)
            .finish()
    }
}

/// A `<meta http-equiv="refresh">` firing within this many seconds marks the
/// loaded document as a transient interstitial candidate.
const INTERSTITIAL_REFRESH_MAX_SECS: u64 = 5;
/// Upper bound on consecutive refreshes followed for one navigation.
const INTERSTITIAL_MAX_HOPS: u32 = 3;
/// Extra time, beyond the refresh delay, for the next document to become interactive.
const INTERSTITIAL_LOAD_BUDGET: Duration = Duration::from_secs(10);

const META_REFRESH_CONTENT_JS: &str = include_str!("js/meta_refresh_content.js");

/// What [`BrowserManager::navigate`] did about a short `<meta http-equiv="refresh">`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MetaRefresh {
    pub outcome: MetaRefreshOutcome,
    /// Refreshes followed before the chain settled.
    pub hops: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetaRefreshOutcome {
    /// The refresh chain ended on the requested URL: the loaded document was a
    /// transient interstitial, and the page after it is what was audited.
    InterstitialFollowed,
    /// The refresh chain ended on another URL: the requested page was loaded
    /// again with its refresh cancelled, and audited as served.
    RedirectNotFollowed,
}

/// Delay in seconds of a meta-refresh `content` value (`"2; url=/x"`, `"0"`)
/// when it fires within [`INTERSTITIAL_REFRESH_MAX_SECS`].
fn short_refresh_delay_secs(content: &str) -> Option<u64> {
    let digits: String = content
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let secs: u64 = digits.parse().ok()?;
    (secs <= INTERSTITIAL_REFRESH_MAX_SECS).then_some(secs)
}

/// Whether two URLs address the same document (fragment ignored).
fn same_document_url(a: &str, b: &str) -> bool {
    match (url::Url::parse(a), url::Url::parse(b)) {
        (Ok(mut a), Ok(mut b)) => {
            a.set_fragment(None);
            b.set_fragment(None);
            a == b
        }
        _ => a == b,
    }
}

async fn main_frame(page: &Page) -> Option<chromiumoxide::cdp::browser_protocol::page::Frame> {
    use chromiumoxide::cdp::browser_protocol::page::GetFrameTreeParams;
    page.execute(GetFrameTreeParams::default())
        .await
        .ok()
        .map(|r| r.result.frame_tree.frame.clone())
}

async fn pending_short_refresh(page: &Page) -> Option<u64> {
    let value = page.evaluate(META_REFRESH_CONTENT_JS).await.ok()?;
    short_refresh_delay_secs(value.value()?.as_str()?)
}

/// Waits (bounded) for the document to finish loading, then cancels its
/// scheduled meta refresh with `window.stop()`, which at that point has nothing
/// else left to stop.
async fn cancel_pending_refresh(page: &Page) {
    let _ = tokio::time::timeout(INTERSTITIAL_LOAD_BUDGET, async {
        loop {
            if let Ok(state) = page.evaluate("document.readyState").await {
                if state.value().and_then(|v| v.as_str()) == Some("complete") {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
    if let Err(e) = page.evaluate("window.stop()").await {
        warn!("Cancelling the meta refresh failed: {}", e);
    }
}

/// Follows short meta refreshes until the main frame holds a document without
/// one, then reports whether that document is the requested URL.
///
/// `None` when the loaded document had no short meta refresh.
async fn follow_refresh_interstitial(page: &Page, url: &str) -> Option<MetaRefresh> {
    let mut hops = 0;
    while hops < INTERSTITIAL_MAX_HOPS {
        let Some(delay) = pending_short_refresh(page).await else {
            break;
        };
        let Some(before) = main_frame(page).await else {
            break;
        };
        hops += 1;
        info!(
            "Document at {} refreshes after {}s (interstitial?); waiting for the next document",
            before.url, delay
        );
        let deadline = Duration::from_secs(delay) + INTERSTITIAL_LOAD_BUDGET;
        let replaced = tokio::time::timeout(deadline, async {
            loop {
                tokio::time::sleep(Duration::from_millis(250)).await;
                let Some(frame) = main_frame(page).await else {
                    continue;
                };
                if frame.loader_id == before.loader_id {
                    continue;
                }
                if let Ok(state) = page.evaluate("document.readyState").await {
                    if matches!(
                        state.value().and_then(|v| v.as_str()),
                        Some("interactive" | "complete")
                    ) {
                        return;
                    }
                }
            }
        })
        .await
        .is_ok();
        if !replaced {
            warn!(
                "Meta refresh on {} did not produce a new document",
                before.url
            );
            break;
        }
        // Back on the requested URL: that document is the page (a self-reloading
        // page is audited after its first reload, not followed further).
        if main_frame(page)
            .await
            .is_some_and(|frame| same_document_url(&frame.url, url))
        {
            break;
        }
    }
    if hops == 0 {
        return None;
    }
    let outcome = match main_frame(page).await {
        Some(frame) if !same_document_url(&frame.url, url) => {
            MetaRefreshOutcome::RedirectNotFollowed
        }
        _ => {
            info!(
                "Refresh interstitial on {} resolved after {} hop(s)",
                url, hops
            );
            MetaRefreshOutcome::InterstitialFollowed
        }
    };
    Some(MetaRefresh { outcome, hops })
}

/// Removes what runs ended from outside left behind. A run killed by
/// SIGKILL, a test-harness timeout or a supervisor never reaches `close()` or
/// `Drop`: its headless Chrome keeps running under init and its profile stays
/// in the temp dir. A profile whose owning auditmysite process is gone is
/// orphaned; the Chrome still holding it (named in Chrome's own
/// `SingletonLock`) is ended before the directory is removed. Returns the
/// number of removed profiles.
#[cfg(unix)]
fn reap_orphaned_profiles(temp_dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(temp_dir) else {
        return 0;
    };
    let mut reaped = 0;
    for entry in entries.flatten() {
        let Some(owner) = entry.file_name().to_str().and_then(profile_owner_pid) else {
            continue;
        };
        // A live owner (or a reused pid we cannot tell apart) keeps its profile.
        if owner == std::process::id() || process_command(owner).is_some() {
            continue;
        }
        let dir = entry.path();
        if let Some(chrome) = singleton_lock_pid(&dir) {
            // Only a process that runs on this very profile is ended, never
            // whatever else got the pid since.
            let profile = dir.to_string_lossy();
            if process_command(chrome).is_some_and(|cmd| cmd.contains(profile.as_ref())) {
                end_process(chrome);
            }
        }
        if std::fs::remove_dir_all(&dir).is_ok() {
            reaped += 1;
        }
    }
    reaped
}

#[cfg(not(unix))]
fn reap_orphaned_profiles(_temp_dir: &Path) -> usize {
    0
}

/// The owning auditmysite pid encoded in a profile directory name.
#[cfg(any(unix, test))]
fn profile_owner_pid(name: &str) -> Option<u32> {
    name.strip_prefix(PROFILE_PREFIX)?
        .split('-')
        .next()?
        .parse()
        .ok()
}

/// The pid of the Chrome holding `dir`, from its `SingletonLock` symlink
/// (`<hostname>-<pid>`).
#[cfg(any(unix, test))]
fn singleton_lock_pid(dir: &Path) -> Option<u32> {
    let target = std::fs::read_link(dir.join("SingletonLock")).ok()?;
    target.to_str()?.rsplit('-').next()?.parse().ok()
}

/// The command line of a running process, `None` when there is none.
#[cfg(unix)]
fn process_command(pid: u32) -> Option<String> {
    let output = std::process::Command::new("ps")
        .args(["-o", "command=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    let command = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (output.status.success() && !command.is_empty()).then_some(command)
}

/// SIGTERM, then SIGKILL if the process is still there after two seconds.
#[cfg(unix)]
fn end_process(pid: u32) {
    let signal = |sig: &str| {
        let _ = std::process::Command::new("kill")
            .args([sig, &pid.to_string()])
            .status();
    };
    signal("-TERM");
    for _ in 0..20 {
        if process_command(pid).is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    signal("-KILL");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_owner_and_lock_pid_are_parsed() {
        assert_eq!(
            profile_owner_pid("auditmysite-chrome-51833-1793097415612468000-0"),
            Some(51833)
        );
        assert_eq!(profile_owner_pid("auditmysite-chrome-x-1-0"), None);
        assert_eq!(profile_owner_pid("com.google.Chrome.7IUZYP"), None);

        let dir = tempfile::tempdir().unwrap();
        assert_eq!(singleton_lock_pid(dir.path()), None);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("Mac-mini-52181", dir.path().join("SingletonLock")).unwrap();
            assert_eq!(singleton_lock_pid(dir.path()), Some(52181));
        }
    }

    /// A pid that is certainly free right now: a child that has exited.
    #[cfg(unix)]
    fn dead_pid() -> u32 {
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        pid
    }

    #[cfg(unix)]
    #[test]
    fn orphaned_profile_and_its_chrome_are_reaped_but_live_ones_are_kept() {
        use std::os::unix::process::ExitStatusExt;

        let temp = tempfile::tempdir().unwrap();
        let orphan = temp
            .path()
            .join(format!("{PROFILE_PREFIX}{}-1-0", dead_pid()));
        let own = temp
            .path()
            .join(format!("{PROFILE_PREFIX}{}-1-0", std::process::id()));
        let unrelated = temp.path().join("someone-elses-dir");
        for dir in [&orphan, &own, &unrelated] {
            std::fs::create_dir(dir).unwrap();
        }

        // Stand-in for the orphaned Chrome: a process whose command line
        // names the profile, like `--user-data-dir=<profile>` does. The `;`
        // keeps `sh` from exec-ing `sleep` and dropping the argument.
        let mut chrome = std::process::Command::new("sh")
            .args(["-c", "sleep 30; :", "chrome"])
            .arg(&orphan)
            .spawn()
            .unwrap();
        std::os::unix::fs::symlink(
            format!("host-{}", chrome.id()),
            orphan.join("SingletonLock"),
        )
        .unwrap();

        assert_eq!(reap_orphaned_profiles(temp.path()), 1);
        assert!(!orphan.exists());
        assert!(own.exists(), "a live owner keeps its profile");
        assert!(unrelated.exists(), "foreign directories are never touched");
        assert!(
            chrome.wait().unwrap().signal().is_some(),
            "the orphaned Chrome was ended"
        );
    }

    /// The lock may name a pid that now belongs to another program; that
    /// program must survive, only the profile goes.
    #[cfg(unix)]
    #[test]
    fn a_reused_lock_pid_is_not_killed() {
        let temp = tempfile::tempdir().unwrap();
        let orphan = temp
            .path()
            .join(format!("{PROFILE_PREFIX}{}-1-0", dead_pid()));
        std::fs::create_dir(&orphan).unwrap();
        let mut other = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        std::os::unix::fs::symlink(format!("host-{}", other.id()), orphan.join("SingletonLock"))
            .unwrap();

        assert_eq!(reap_orphaned_profiles(temp.path()), 1);
        assert!(
            other.try_wait().unwrap().is_none(),
            "unrelated process still runs"
        );
        other.kill().unwrap();
        let _ = other.wait();
    }

    #[test]
    fn test_short_refresh_delay_secs() {
        assert_eq!(short_refresh_delay_secs("2; url=/~~delay/"), Some(2));
        assert_eq!(short_refresh_delay_secs("0"), Some(0));
        assert_eq!(
            short_refresh_delay_secs(" 5;URL='https://example.com/'"),
            Some(5)
        );
        assert_eq!(short_refresh_delay_secs("6; url=/x"), None);
        assert_eq!(short_refresh_delay_secs("300"), None);
        assert_eq!(short_refresh_delay_secs("; url=/x"), None);
        assert_eq!(short_refresh_delay_secs(""), None);
    }

    #[test]
    fn test_same_document_url_ignores_fragment_only() {
        assert!(same_document_url(
            "https://www.berlin.de/",
            "https://www.berlin.de/#top"
        ));
        assert!(same_document_url(
            "https://www.berlin.de",
            "https://www.berlin.de/"
        ));
        assert!(!same_document_url(
            "https://www.berlin.de/",
            "https://www.berlin.de/~~delay/"
        ));
        assert!(!same_document_url(
            "https://example.com/old",
            "https://example.com/new"
        ));
    }

    #[test]
    fn test_default_browser_options() {
        let opts = BrowserOptions::default();
        assert!(opts.headless);
        assert!(opts.disable_gpu);
        assert!(!opts.no_sandbox);
        assert!(!opts.disable_images);
        assert_eq!(opts.window_size, (1920, 1080));
        assert_eq!(opts.timeout_secs, 30);
    }

    /// `goto()` always leaves time for the readyState check, also with a
    /// short `-t`; from 20 s on it gets half of the page timeout.
    #[test]
    fn goto_leaves_time_for_the_ready_state_check() {
        for secs in 1..=120 {
            let timeout = Duration::from_secs(secs);
            assert!(goto_timeout(timeout) <= timeout * 3 / 4, "{secs} s");
        }
        for (secs, goto) in [(15, 10), (20, 10), (30, 15), (60, 30)] {
            assert_eq!(goto_timeout(Duration::from_secs(secs)).as_secs(), goto);
        }
    }

    #[test]
    fn test_build_launch_args_headless() {
        let opts = BrowserOptions::default();
        let args = BrowserManager::build_launch_args(&opts, opts.disable_gpu, None);

        // --headless is applied through the BrowserConfig builder, not in args
        assert!(args
            .iter()
            .all(|a| a != "--headless" && a != "--headless=new"));
        assert!(args.iter().any(|a| a == "--disable-gpu"));
        assert!(args.iter().any(|a| a == "--no-default-browser-check"));
        // #720: cross-site frames in the page's process.
        assert!(args.iter().any(|a| a == "--disable-site-isolation-trials"));
        assert!(args
            .iter()
            .any(|a| a.starts_with("--disable-features=") && a.contains("site-per-process")));
        assert!(!args.iter().any(|a| a.starts_with("--user-data-dir=")));
        assert!(!args.iter().any(|a| a.starts_with("--window-size=")));
        // Autoplay with sound is measured, not blocked by the headless policy.
        assert!(args
            .iter()
            .any(|a| a == "--autoplay-policy=no-user-gesture-required"));
    }

    /// chromiumoxide joins the values of a repeated key with commas, so a key
    /// given twice reaches Chrome as one value: two `--lang` would become an
    /// invalid locale.
    #[test]
    fn every_launch_arg_key_is_given_once() {
        let opts = BrowserOptions {
            disable_images: true,
            ..BrowserOptions::default()
        };
        let args = BrowserManager::build_launch_args(&opts, true, None);
        let mut keys: Vec<&str> = args
            .iter()
            .map(|a| {
                let a = a.strip_prefix("--").expect("argument starts with --");
                a.split_once('=').map_or(a, |(key, _)| key)
            })
            .collect();
        keys.sort_unstable();
        let total = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), total, "a launch argument key repeats: {args:?}");
        assert!(args.iter().any(|a| a == "--lang=en-US"));
    }

    #[test]
    fn test_build_launch_args_docker() {
        let opts = BrowserOptions {
            no_sandbox: true,
            ..Default::default()
        };
        let args = BrowserManager::build_launch_args(&opts, opts.disable_gpu, None);

        // The sandbox switches come from `BrowserConfig::no_sandbox`;
        // `--disable-dev-shm-usage` is one of chromiumoxide's defaults, passed
        // in every run.
        assert!(!args.iter().any(|a| a == "--no-sandbox"));
        assert_eq!(
            args.iter()
                .filter(|a| *a == "--disable-dev-shm-usage")
                .count(),
            1
        );
    }

    /// The default User-Agent is a real Chrome one with an `auditmysite`
    /// token at the end, so audit runs can be filtered out of analytics.
    #[test]
    fn launch_args_mark_the_user_agent() {
        let args =
            BrowserManager::build_launch_args(&BrowserOptions::default(), true, Some("140.0.0.0"));
        let ua = args
            .iter()
            .find_map(|a| a.strip_prefix("--user-agent="))
            .expect("user agent arg");
        assert!(ua.contains("Chrome/140.0.0.0 Safari/537.36"));
        assert!(ua.ends_with(concat!(" auditmysite/", env!("CARGO_PKG_VERSION"))));
    }

    /// The languages go to Chrome as the plain list it expects (#1110): a
    /// `;q=` in it was written into the header a second time.
    #[test]
    fn launch_args_pass_the_languages_as_a_plain_list() {
        let default = BrowserManager::build_launch_args(&BrowserOptions::default(), true, None);
        assert!(default.contains(&"--accept-lang=en-US,en".to_string()));
        assert!(default.contains(&"--lang=en-US".to_string()));
        let german = BrowserOptions {
            accept_language: "de-DE,de".to_string(),
            ..Default::default()
        };
        let args = BrowserManager::build_launch_args(&german, true, None);
        assert!(args.contains(&"--accept-lang=de-DE,de".to_string()));
        assert!(args.contains(&"--lang=de-DE".to_string()));
        assert!(!args.iter().any(|a| a.contains("q=")));
    }

    #[test]
    fn the_header_carries_falling_qualities_like_chromes() {
        assert_eq!(accept_language_header(&["de"]), "de");
        assert_eq!(accept_language_header(&["en-US", "en"]), "en-US,en;q=0.9");
        assert_eq!(
            accept_language_header(&["de-DE", "de", "en-US", "en"]),
            "de-DE,de;q=0.9,en-US;q=0.8,en;q=0.7"
        );
        let eight = accept_language_header(&["a1", "b2", "c3", "d4", "e5", "f6", "g7", "h8"]);
        assert!(eight.ends_with("h8;q=0.3"), "{eight}");
    }

    #[test]
    fn accept_language_is_a_plain_list_of_language_tags() {
        for ok in [
            "en-US,en",
            "de",
            "de-DE,de,en-US,en",
            "zh-Hant-TW",
            "es-419",
        ] {
            assert!(validate_accept_language(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "en-US,en;q=0.9",
            "en-US, en",
            "e",
            "english",
            "en_US",
            "*",
            "en,,de",
            "a1,b,c,d,e,f,g,h,i",
        ] {
            assert!(validate_accept_language(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn test_build_launch_args_with_images_disabled() {
        let opts = BrowserOptions {
            disable_images: true,
            ..Default::default()
        };
        let args = BrowserManager::build_launch_args(&opts, opts.disable_gpu, None);

        assert!(args.iter().any(|a| a.contains("imagesEnabled=false")));
    }

    #[test]
    fn test_launch_plans_include_fallbacks_for_headless() {
        let plans = BrowserManager::launch_plans(&BrowserOptions::default());
        assert_eq!(plans.len(), 3);
        assert_eq!(plans[0].label, "headless-new");
        assert_eq!(plans[1].label, "headless-legacy");
        assert_eq!(plans[2].label, "headless-legacy-gpu-enabled");
    }
}

#[cfg(all(test, unix))]
mod failover_tests {
    use super::super::probe::test_support::script;
    use super::super::types::{BrowserKind, BrowserSource};
    use super::*;

    fn candidate(path: PathBuf) -> DetectedBrowser {
        DetectedBrowser {
            kind: BrowserKind::Chrome,
            path,
            version: None,
            source: BrowserSource::SystemPath,
        }
    }

    /// Passes the `--version` check but exits before offering DevTools.
    fn failing_browser(dir: &Path, name: &str) -> PathBuf {
        script(
            dir,
            name,
            "case \"$1\" in --version) echo 'Google Chrome 131.0.1.2';; *) echo 'cannot open display' >&2; exit 1;; esac",
        )
    }

    fn real_chrome() -> DetectedBrowser {
        let info = super::super::detection::find_chrome(None).expect("Chrome required");
        DetectedBrowser {
            kind: BrowserKind::Chrome,
            path: info.path,
            version: info.version,
            source: BrowserSource::SystemPath,
        }
    }

    #[tokio::test]
    async fn every_failed_attempt_is_kept_in_the_final_error() {
        let dir = tempfile::tempdir().unwrap();
        let a = failing_browser(dir.path(), "browser-a");
        let b = failing_browser(dir.path(), "browser-b");
        let err = BrowserManager::launch_chain(
            vec![candidate(a.clone()), candidate(b.clone())],
            BrowserOptions::default(),
        )
        .await
        .unwrap_err();
        let AuditError::BrowserLaunchFailed { reason } = err else {
            panic!("expected BrowserLaunchFailed");
        };
        assert!(reason.contains(&a.display().to_string()), "{reason}");
        assert!(reason.contains(&b.display().to_string()), "{reason}");
    }

    #[tokio::test]
    async fn an_explicit_path_that_fails_to_launch_does_not_switch_browsers() {
        let dir = tempfile::tempdir().unwrap();
        let path = failing_browser(dir.path(), "explicit");
        let err = BrowserManager::with_options(BrowserOptions {
            chrome_path: Some(path.to_string_lossy().into_owned()),
            ..BrowserOptions::default()
        })
        .await
        .unwrap_err();
        let AuditError::BrowserLaunchFailed { reason } = err else {
            panic!("expected BrowserLaunchFailed, got {err}");
        };
        // Only the explicit browser was tried.
        assert_eq!(reason.matches(" || ").count(), 0, "{reason}");
        assert!(reason.contains(&path.display().to_string()), "{reason}");
    }

    #[tokio::test]
    #[ignore = "needs Chrome"]
    async fn first_candidate_fails_second_launches() {
        let dir = tempfile::tempdir().unwrap();
        let broken = failing_browser(dir.path(), "broken");
        let real = real_chrome();
        let manager = BrowserManager::launch_chain(
            vec![candidate(broken), real.clone()],
            BrowserOptions {
                no_sandbox: std::env::var_os("CI").is_some(),
                ..BrowserOptions::default()
            },
        )
        .await
        .expect("the second candidate must start");
        assert_eq!(manager.chrome_path(), &real.path);
        manager.close().await.unwrap();
    }

    #[tokio::test]
    #[ignore = "needs Chrome; waits for the launch time limit"]
    async fn a_candidate_that_hangs_is_cut_off_and_the_next_one_launches() {
        let dir = tempfile::tempdir().unwrap();
        let hang = script(
            dir.path(),
            "hang",
            "case \"$1\" in --version) echo 'Google Chrome 131.0.1.2';; *) exec sleep 60;; esac",
        );
        let real = real_chrome();
        let started = std::time::Instant::now();
        let manager = BrowserManager::launch_chain(
            vec![candidate(hang), real.clone()],
            BrowserOptions {
                no_sandbox: std::env::var_os("CI").is_some(),
                ..BrowserOptions::default()
            },
        )
        .await
        .expect("the second candidate must start");
        assert_eq!(manager.chrome_path(), &real.path);
        assert!(started.elapsed() < LAUNCH_TIMEOUT + Duration::from_secs(20));
        manager.close().await.unwrap();
    }
}
