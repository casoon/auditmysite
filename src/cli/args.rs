//! CLI argument parsing using clap
//!
//! Defines all command-line arguments and their validation.

use clap::{Parser, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// AuditMySite - WCAG 2.2 AA accessibility checker
///
/// Analyzes web pages for WCAG accessibility violations using
/// Chrome DevTools Protocol and the Accessibility Tree.
// The doc comments on these fields are clap's `--help` text before they are
// rustdoc, and a bare example URL is what a terminal should show. Wrapping one
// in angle brackets or backticks to satisfy `bare_urls` would put that markup
// in front of every user running `--help`.
#[allow(rustdoc::bare_urls)]
#[derive(Parser, Debug, Clone)]
#[command(
    name = "auditmysite",
    version,
    author,
    about = "WCAG 2.2 AA accessibility checker in Rust that audits rendered pages via Chrome's accessibility tree",
    long_about = "AuditMySite analyzes web pages for WCAG 2.2 AA accessibility violations.\n\n\
It uses Chrome's Accessibility Tree via CDP for accurate detection of:\n\
- Missing alt text on images (1.1.1)\n\
- Heading hierarchy issues (2.4.6)\n\
- Unlabeled form controls (4.1.2)\n\
- Insufficient color contrast (1.4.3)\n\n\
Supported output formats: json, table, pdf, ai, summary, sarif, csv, gitlab.\n\
Supported inputs: a single URL, --sitemap, or --url-file.\n\n\
Default behavior: print a terminal table and write nothing. Use -o <FILE> to write a report."
)]
pub struct Args {
    /// Subcommand
    #[command(subcommand)]
    pub command: Option<Command>,

    /// URL to audit (single page)
    ///
    /// Example: https://example.com
    #[arg(value_name = "URL")]
    pub url: Option<String>,

    /// Sitemap URL to audit all pages
    ///
    /// Example: --sitemap https://example.com/sitemap.xml
    #[arg(short = 's', long, value_name = "SITEMAP_URL", global = true)]
    pub sitemap: Option<String>,

    /// File containing URLs to audit (one per line)
    ///
    /// Example: --url-file urls.txt
    #[arg(short = 'u', long, value_name = "FILE", global = true)]
    pub url_file: Option<PathBuf>,

    /// Crawl a site from the given base URL and discover same-domain pages automatically.
    ///
    /// NOTE: Crawl mode sends additional HTTP requests beyond the browser-based audit —
    /// one HEAD/GET per discovered link (including external links up to a cap of 100 unique targets).
    /// This generates observable traffic to third-party domains and increases audit time.
    /// Use --crawl deliberately, not in every CI run, to avoid repeated external traffic.
    #[arg(long, global = true)]
    pub crawl: bool,

    /// WCAG conformance level to check.
    ///
    /// `A` checks only level A.
    /// `AA` checks level A and AA.
    /// `AAA` checks levels A, AA, and AAA.
    #[arg(short = 'l', long, default_value = "aa", value_enum)]
    pub level: WcagLevel,

    /// Output format: `json`, `table`, `pdf`, `ai`, `summary`, `sarif`, `csv` or `gitlab`.
    ///
    /// Without `-f` the format follows the extension of `-o` (`.json`, `.pdf`,
    /// `.sarif`); otherwise a table is printed and nothing is written.
    #[arg(short = 'f', long, value_enum, global = true)]
    pub format: Option<OutputFormat>,

    /// Output file path.
    ///
    /// Without `-o`, `table`, `json` and the other text formats print to stdout
    /// and write no file. `-f pdf` without `-o` writes
    /// `./<domain>-<date>-<report-level>.pdf`.
    /// With `--per-page-reports`, `-o` is treated as the target directory.
    #[arg(short = 'o', long, value_name = "FILE", global = true)]
    pub output: Option<PathBuf>,

    /// Custom browser binary path (overrides auto-detection)
    ///
    /// Can also be set via AUDITMYSITE_BROWSER or CHROME_PATH env var.
    #[arg(
        long = "browser-path",
        alias = "chrome-path",
        value_name = "PATH",
        env = "AUDITMYSITE_BROWSER"
    )]
    pub chrome_path: Option<String>,

    /// Refused: every audit starts its own browser.
    ///
    /// The flags and the fresh profile it starts with are part of the
    /// measurement, and it is closed after the run.
    #[arg(long, value_name = "PORT", hide = true)]
    pub remote_debugging_port: Option<u16>,

    /// Maximum number of pages to audit (0 = unlimited)
    #[arg(
        short = 'm',
        long,
        default_value = "0",
        value_name = "NUM",
        global = true
    )]
    pub max_pages: usize,

    /// Batch: measure performance on at most NUM pages per URL template
    /// (0 = every page, the default).
    ///
    /// Pages of one template (`/blog/*`, see --sample-strategy spread) tend
    /// to share LCP, CLS and TBT; the throttled measurement dominates the run
    /// time of large sitemaps. With this flag the remaining pages are audited
    /// without the performance module (no performance score for them), the
    /// measured ones are spread evenly through each template. Opt-in; outliers
    /// inside a template are not caught.
    #[arg(long, default_value = "0", value_name = "NUM")]
    pub performance_sample: usize,

    /// Maximum crawl depth for `--crawl` (BFS levels from seed URL).
    ///
    /// Depth 1 = only links on the seed page. Depth 2 = seed + one level deeper.
    /// Higher values multiply the number of HTTP link-check requests.
    #[arg(long, default_value = "2", value_name = "NUM")]
    pub crawl_depth: usize,

    /// Number of concurrent browser tabs [default: 3]
    #[arg(short = 'c', long, value_name = "NUM")]
    pub concurrency: Option<usize>,

    /// Page load timeout in seconds [default: 30]
    #[arg(short = 't', long, value_name = "SECS")]
    pub timeout: Option<u64>,

    /// Maximum wait for late hydration and DOM stabilization after navigation;
    /// the same budget again bounds the wait for finite CSS animations to end.
    #[arg(long, default_value = "1500", value_name = "MS", global = true)]
    pub stability_budget_ms: u64,

    /// Disable sandbox mode (required for Docker/root)
    ///
    /// WARNING: Reduces security. Only use in containerized environments.
    #[arg(long)]
    pub no_sandbox: bool,

    /// Disable loading images (faster but no contrast check)
    #[arg(long)]
    pub disable_images: bool,

    /// Verbose output (show progress and debug info)
    #[arg(short = 'v', long)]
    pub verbose: bool,

    /// Quiet mode (only show errors)
    #[arg(short = 'q', long, global = true)]
    pub quiet: bool,

    /// Terminal color policy for table output and batch progress (#529)
    #[arg(long, default_value = "auto")]
    pub color: ColorPolicy,

    /// Batch lifecycle progress policy, independent of --quiet (#530)
    #[arg(long, default_value = "auto")]
    pub progress: ProgressPolicy,

    /// Run every module (the default); states it explicitly in scripts.
    ///
    /// Excludes `--modules`.
    #[arg(long, global = true, conflicts_with = "modules")]
    pub full: bool,

    /// Run only these modules next to the accessibility checks
    /// (comma-separated): `performance`, `seo`, `security`, `mobile`,
    /// `html-conform`, `stack`; `a11y` alone runs the WCAG rules only.
    ///
    /// Without `--modules` every module runs.
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        value_name = "LIST",
        global = true
    )]
    pub modules: Vec<ModuleChoice>,

    /// Switch on experimental indicators (comma-separated): `ux`, `journey`,
    /// `ai-visibility`, `content-visibility`, `source-quality`, `commerce`.
    ///
    /// Heuristics whose signal contract is unvalidated (no calibration set
    /// yet) and that feed no score. Off by default and in no `--full` run.
    /// Only in a build with the Cargo feature `experimental` (`cargo install
    /// auditmysite --features experimental`); the default build refuses the
    /// flag.
    /// Results appear in the JSON under `experimental` and in the table, never
    /// in the PDF. `content-visibility` also runs `source-quality` and
    /// `ai-visibility` (and `source-quality` runs `ux`), because it is
    /// derived from them; `commerce` carries the add-to-cart and
    /// quantity-stepper journeys (they also need `--allow-state-changes`).
    #[arg(long, value_enum, value_delimiter = ',', value_name = "LIST")]
    pub experimental: Vec<crate::audit::ExperimentalIndicator>,

    /// Report what a first visit sets and contacts before any consent
    /// (requests, cookies, storage, classified by provider; opt-in,
    /// score-neutral, #871). Opens one extra clean browser context per
    /// audited page; not part of `--full`. Technical observation, no legal
    /// verdict.
    #[arg(long)]
    pub privacy_check: bool,

    /// Measure the isolated main-thread impact of individual third-party
    /// scripts (tag managers, chat widgets, tracking pixels) via CDP
    /// request-blocking (#531).
    ///
    /// For each of the top 5 third-party origins found on the page, reloads
    /// the page once with that origin's requests blocked and diffs the
    /// resulting Total Blocking Time against the normal audit pass. Opt-in
    /// and costly (up to 5 extra full page reloads per audited page) —
    /// requires performance checking (the default module set or
    /// `--modules performance`) to also be active; runs in single-URL and batch mode alike.
    #[arg(long)]
    pub isolate_third_party_impact: bool,

    /// Measure each throttled performance profile N times (1-9; default 3 for
    /// a single URL, 1 for sitemap and URL-file batches). The performance
    /// vitals (LCP, FCP, CLS, TBT, TTI) are the median of the runs, each with
    /// its min/median/max, and the module is marked unstable when the LCP of
    /// the runs differs by more than 25 % of its median (`performance.runs`,
    /// `performance.stability`). A single lab run varies from load to load;
    /// repeated runs show how much. Each run is one more page load per
    /// throttle profile; `--perf-runs 1` restores a single run. Needs
    /// performance checking (the default module set or `--modules performance`).
    #[arg(long)]
    pub perf_runs: Option<u32>,

    /// Detect SSR/hydration content gaps by reloading the page a second
    /// time with JavaScript execution disabled (CDP
    /// `Emulation.setScriptExecutionDisabled`) and comparing visible
    /// content length against the normal, JavaScript-enabled load (#534).
    ///
    /// Relevant for hybrid/partial-hydration frameworks (e.g. Astro
    /// Islands) where essential content may only appear client-side —
    /// search crawlers and assistive tools that do not execute JavaScript
    /// would see substantially less content. Opt-in and costly (one extra
    /// full page reload per audited page) — requires SEO checking
    /// (the default module set or `--modules seo`) to also be active; runs in single-URL
    /// and batch mode alike.
    #[arg(long)]
    pub check_ssr_content: bool,

    /// Attempt to dismiss cookie consent banners before auditing.
    ///
    /// Injects known CMP consent cookies before navigation and clicks
    /// accept buttons if a banner is still detected after load.
    /// Without this flag, detected banners are reported as audit_flags.
    #[arg(long)]
    pub dismiss_consent: bool,

    /// Exclude the subtree matched by a CSS selector from the findings
    /// (repeatable), e.g. intentionally broken teaching specimens.
    ///
    /// The page is still audited; only findings whose element lies inside a
    /// matched subtree are dropped. The report lists every selector, how many
    /// elements it matched (also zero) and how many findings it removed.
    /// `[data-audit-exclude]` is always honoured without this flag.
    #[arg(long = "exclude-selector", value_name = "CSS")]
    pub exclude_selector: Vec<String>,

    /// Whether the audited pages are meant to be indexed by search engines.
    ///
    /// `true`: a `noindex` directive is a technical blocker (SEO score capped,
    /// decision reason). `false`: `noindex` is intended and not reported.
    /// Unset: a `noindex` stays a finding to review; sitemap runs assume
    /// `true`, because a sitemap lists the URLs a site wants indexed.
    #[arg(long = "expect-indexable", value_name = "BOOL")]
    pub expect_indexable: Option<bool>,

    /// Gate this run against a findings baseline written by `--write-baseline`:
    /// findings whose id is in the file are `known` and do not affect the
    /// exit code; only new findings do.
    ///
    /// Scores and the finding list stay unchanged. In a batch a finding is
    /// known per URL. The score thresholds of `[verdict]` are not baselined.
    /// A malformed file, or one written under another finding id scheme,
    /// exits 3. The baseline's digest is stored in `decision.profile`.
    #[arg(long, value_name = "FILE")]
    pub baseline: Option<PathBuf>,

    /// Write the finding ids of this run (with URL, tool version and time) to
    /// FILE as a baseline for later `--baseline` runs.
    ///
    /// Records every finding of the run, known or not. The verdict and exit
    /// code of this run are unaffected; combine with `--report-mode` to only
    /// record. Not written when no URL produced a report.
    #[arg(long = "write-baseline", value_name = "FILE")]
    pub write_baseline: Option<PathBuf>,

    /// Which cookies, storage and cache the audited pages share.
    ///
    /// `isolated` (default) — every URL runs in a browser context of its own,
    /// so audit order and repetition cannot change a result.
    /// `shared` — all pages use one profile: a consent choice, login or cart
    /// created by one page reaches the next. Stored in the report's
    /// measurement profile.
    #[arg(long, value_enum, default_value = "isolated")]
    pub session: crate::browser::SessionPolicy,

    /// Languages the browser sends as `Accept-Language` and reports as
    /// `navigator.languages`, most preferred first: a plain comma-separated
    /// list of language tags such as `de-DE,de` (no spaces, no quality
    /// values; the browser adds them).
    ///
    /// Default `en-US,en`, or `[audit] accept_language` in the config file.
    /// A site that redirects or renders by language answers to it, so a run
    /// is reproducible only with the same value; it is stored in the
    /// report's measurement profile. It is not the report language
    /// (`--lang`) and cannot change the region a server infers from the IP
    /// address.
    #[arg(long = "accept-language", value_name = "TAGS")]
    pub accept_language: Option<String>,

    /// Start every page from a declared browser state: a Playwright-style
    /// `storage-state` JSON (`cookies[]`, `origins[].localStorage[]`), for a
    /// reproducible login, consent or SPA state.
    ///
    /// Digest and counts — never values — are stored in the report's
    /// measurement profile. The file may hold credentials: keep it out of
    /// version control.
    #[arg(long = "storage-state", value_name = "FILE")]
    pub storage_state: Option<std::path::PathBuf>,

    /// Name of the declared state (for example `logged-in`, `consent-all`),
    /// stored in the measurement profile so a result names the state it was
    /// measured in.
    #[arg(long = "state-id", value_name = "ID")]
    pub state_id: Option<String>,

    /// Allow journeys that can change page or account state: clicking a
    /// form's submit button, an add-to-cart trigger, a quantity stepper (the
    /// last two belong to `--experimental commerce`).
    ///
    /// Off by default, so an audit only observes. Needs `--interactive full`;
    /// the permitted journeys are listed in the report's measurement profile
    /// (`state_changing_journeys`). Use only on pages and shops you may
    /// submit to.
    #[arg(long = "allow-state-changes")]
    pub allow_state_changes: bool,

    /// Run the Accessibility-Journey-Layer for interactive checks
    /// (tab walk, modal focus trap, skip-link verification, …).
    ///
    /// `off`   — no interactive phase, fastest.
    /// `basic` — tab walk + skip link + obvious pattern journeys.
    /// `full`  (default) — adds SPA navigation, form-error announcement,
    ///           link-text inventory and outline export. Submit buttons and
    ///           add-to-cart triggers are only clicked with
    ///           `--allow-state-changes`.
    ///
    /// Adds a few seconds per URL; recommended for single-URL audits.
    #[arg(long, value_enum, default_value = "full")]
    pub interactive: InteractiveMode,

    /// Audit the page in one display mode of the data-display convention.
    ///
    /// Before navigation the choice is stored in `localStorage.display`, and
    /// `calm`/`text` also emulate `prefers-reduced-motion: reduce` — so sites
    /// without the convention that honour the media query render their
    /// reduced variant too. Without this flag the site default is audited.
    ///
    /// `all` audits every mode separately and writes one report per mode
    /// (file name suffix `-calm`, `-text`, `-visual`), never a blended score.
    /// `visual` only runs for pages with `figure[data-viz="3d|interactive"]`,
    /// with twice the page timeout. Needs `--output` unless the format is PDF;
    /// with per-page reports an output directory, which
    /// becomes `<DIR>-calm`, `<DIR>-text`, `<DIR>-visual`.
    #[arg(long, value_enum, value_name = "MODE")]
    pub display: Option<DisplaySelection>,

    /// Answer a single-URL run from the stored snapshot of an earlier run with
    /// the same configuration, when there is one. Without it every run
    /// measures afresh.
    #[arg(long)]
    pub reuse_cache: bool,

    /// If a populated sitemap is discovered for a base URL, scan it directly
    #[arg(long)]
    pub prefer_sitemap: bool,

    /// For sitemap or URL-file inputs, generate one single-page report per URL
    ///
    /// Batch inputs normally create one aggregated domain report. With this flag,
    /// auditmysite still scans all URLs but writes individual reports per page.
    #[arg(long)]
    pub per_page_reports: bool,

    /// Only audit batch URLs whose path matches this glob (repeatable).
    ///
    /// Applies to --sitemap, --url-file and --crawl, before -m/--max-pages.
    /// Matched against the whole, percent-decoded URL path (no host, no
    /// query): `*` and `?` stay within one path segment, `**` crosses
    /// segments, `/**/` also matches a single `/`. Example: `/blog/**`
    /// selects everything below /blog/ (but not /blog itself). With several
    /// patterns a URL is kept when it matches any of them.
    #[arg(long = "include-path", value_name = "GLOB")]
    pub include_path: Vec<String>,

    /// Skip batch URLs whose path matches this glob (repeatable).
    ///
    /// Same glob rules as --include-path; exclusion wins over inclusion.
    /// Example: `--exclude-path '/tag/**' --exclude-path '/**/page/*'`.
    #[arg(long = "exclude-path", value_name = "GLOB")]
    pub exclude_path: Vec<String>,

    /// How `--max-pages` picks URLs from a batch input.
    ///
    /// `spread` (default) groups the URLs by URL template (variable segments
    /// such as ids, dates and slugs collapsed, plus section, depth, language
    /// prefix and file extension) and draws deterministically round-robin
    /// across the templates, home page first, largest templates first, so the
    /// audited pages cover different page types. `first` takes the first N in
    /// source order. `stratified` is the coarser grouping by language prefix,
    /// first path section and file extension. All three are samples: none
    /// makes a statement about the pages left out; DOM fingerprints are not
    /// compared. Without `--max-pages`, or with a cap above the URL count,
    /// every URL is audited and the choice has no effect.
    #[arg(
        long,
        visible_alias = "sample",
        value_enum,
        default_value = "spread",
        value_name = "STRATEGY"
    )]
    pub sample_strategy: SampleStrategy,

    /// Also write the screen-reader sidecar JSON
    /// (`<output>-screen-reader-audit.json`).
    ///
    /// Off by default; the screen-reader summary inside the main report is
    /// always there.
    #[arg(long)]
    pub screen_reader_report: bool,

    /// PDF detail level of a single-page report: `quick` (first contact,
    /// 2-3 pages: verdict, check status, top findings, caveat, next step),
    /// `executive` (management report, 5-8 pages: verdict, score drivers,
    /// problem profile, risks, priority actions), `standard` or `technical`.
    /// A batch report has no per-finding chapters: there `quick` and
    /// `executive` both give the overview without the contents page and the
    /// detail tables, `technical` adds the detail chapters.
    #[arg(long, default_value = "standard", value_enum, global = true)]
    pub report_level: ReportLevel,

    /// Further PDF detail levels of a single-page report, rendered from the
    /// same audit run as `--report-level` (repeatable or comma separated,
    /// e.g. `--also-report-level quick,executive`). Every level shows the same
    /// scores because no second audit and no second lab measurement runs.
    /// With `-o report.pdf` the extra files are `report-<level>.pdf`; without
    /// `-o` they use the default name of their level. Needs `-f pdf`; has no
    /// effect on a batch report, which is one overview.
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        value_name = "LEVEL",
        global = true
    )]
    pub also_report_level: Vec<ReportLevel>,

    /// Report language (PDF and table text)
    #[arg(long, default_value = "en", value_parser = ["de", "en"], global = true)]
    pub lang: String,

    /// Also write a JSON report next to the output file, from the same audit.
    ///
    /// With `-o` and any format but `json`, the file is the `-o` path with the
    /// extension `.json` (`report.sarif` -> `report.json`), with the content
    /// `-f json` writes; `-o` itself must not end in `.json`. Without `-o`
    /// only `-f pdf` writes it; other formats print a warning. Single and
    /// batch modes.
    #[arg(long, global = true)]
    pub also_json: bool,

    /// Logo image path for PDF cover page
    #[arg(long, value_name = "PATH")]
    pub logo: Option<PathBuf>,

    /// Maintainer options of the `auditmysite-dev` binary (`--debug-typ`,
    /// `--export-snapshot`, #912). Not a flag of this CLI: always the default
    /// here, filled by the dev binary after parsing.
    #[arg(skip)]
    pub dev: DevOptions,

    /// Include an additional regulatory/editorial appendix section in the PDF report.
    ///
    /// Opt-in only — this section is not part of the default report ("Zusatz").
    /// `en301549` adds an EN 301 549 (chapter 9, "Web") clause mapping: which
    /// clauses have automatically detected violations, which were checked
    /// automatically with no violations found, and which require manual
    /// review, plus a disclaimer and the chapters outside this tool's scope.
    /// `bik` adds a chapter mapping onto the "BIK für Alle" editorial
    /// accessibility guide (Bilder/Alt-Text, Linktext, Struktur, Leichte
    /// Sprache, PDFs, Videos) — a re-grouping of already-computed findings,
    /// no new checks. The underlying `en301549_annex`/`bik_guide` JSON data
    /// is always included regardless of this flag — it only gates the
    /// optional PDF section.
    #[arg(long, value_enum)]
    pub annex: Option<AnnexKind>,

    /// How the browser should identify itself when making requests.
    ///
    /// `browser` (default) simulates a real browser; `bot` identifies as an
    /// audit bot (transparent, RFC 9309).
    #[arg(long, default_value = "browser", value_enum)]
    pub request_mode: RequestMode,

    /// Show external assessments of findings in the report, without changing results.
    ///
    /// Reads an annotation file (schema 1, defined in barrierlab:
    /// docs/a11y/reference/annotations.md) and shows each assessment next to the
    /// finding it belongs to (`finding_id`, optionally `pattern_id`), or at the
    /// screen-reader section (scope `reading_flow`). Annotations never change
    /// outcome, severity, scores, risk level, exit code or `--fail-on`; annotations
    /// matching no finding of this run are listed as unmatched. Used by `-f json`,
    /// `-f pdf` and `-f ai`. An invalid file is refused before the audit (exit 2).
    #[arg(long, value_name = "FILE", value_parser = parse_annotations_path, global = true)]
    pub annotations: Option<PathBuf>,

    /// Exit 0 whenever the requested report artifacts were written successfully,
    /// regardless of the computed verdict (PASS/WARN/FAIL).
    ///
    /// Without this flag, the process exit code encodes the verdict (0/1/2),
    /// which is useful for CI gates but forces report-generation and batch-ranking
    /// consumers to special-case non-zero exits. Technical/runtime failures
    /// (browser errors, timeouts, invalid arguments, write failures) still exit
    /// non-zero either way. The verdict itself is unaffected and still appears
    /// in CLI, JSON and PDF output.
    #[arg(long, global = true)]
    pub report_mode: bool,
}

/// clap value parser for `--annotations`: the file is validated up front, so a
/// bad file fails like any other invalid argument instead of after the audit.
fn parse_annotations_path(raw: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(raw);
    crate::annotations::AnnotationFile::load(&path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Subcommands
#[derive(Subcommand, Debug, Clone)]
pub enum Command {
    /// Manage browser detection and installation
    Browser {
        #[command(subcommand)]
        action: BrowserAction,
    },
    /// Run diagnostics and check system health
    Doctor,
    /// Describe a website instead of auditing it: size, sections, tooling,
    /// content types and media share (no score, no verdict, no findings)
    ///
    /// The size comes from the sitemap alone (every URL, no page fetched):
    /// `--sitemap URL`, else the sitemap found for the URL (robots.txt and the
    /// usual names). Tooling, content types and media share come from a
    /// browser sample spread across the sections the URL paths show (the
    /// first URLs of the sitemap when there are none). `--format` is `table`
    /// (default), `json` or `pdf`; `-o FILE` writes the result to a file
    /// (`pdf` needs it).
    Profile {
        /// The site (home page or base path, e.g. `https://example.com/`)
        #[arg(value_name = "URL")]
        url: String,
        /// Pages loaded in the browser for tooling, content and media
        #[arg(long, default_value_t = crate::profile::DEFAULT_SAMPLE, value_name = "N")]
        sample: usize,
    },
    /// Serve audits to agents over the Model Context Protocol (stdio)
    ///
    /// Tools: `run_audit`, `get_audit_status`, `get_summary`, `get_pages`,
    /// `get_findings`. Each audit runs as its own `auditmysite` process and
    /// leaves its JSON report in the results directory. Needs a build with the
    /// Cargo feature `mcp` (`cargo install auditmysite --features mcp`).
    Mcp {
        /// Directory for job results (default: the user cache directory)
        #[arg(long, value_name = "DIR")]
        results_dir: Option<PathBuf>,
        /// How many audits run at the same time (each starts its own browser)
        #[arg(long, default_value = "1", value_name = "NUM")]
        jobs: usize,
        /// How many finished jobs are kept in the results directory
        #[arg(long, default_value = "20", value_name = "NUM")]
        keep: usize,
    },
}

/// Maintainer options that only the `auditmysite-dev` binary can set (#912).
#[derive(Debug, Clone, Default)]
pub struct DevOptions {
    /// With `--format pdf`, also write the intermediate Typst source as a
    /// `.typ` sidecar next to the PDF (single + batch), for wording review.
    pub debug_typ: bool,
    /// Export AXTree snapshots and journey traces as YAML (Playwright's ARIA
    /// snapshot format) in addition to a JSON report.
    pub export_snapshot: Option<PathBuf>,
}

/// Browser management actions
#[derive(Subcommand, Debug, Clone)]
pub enum BrowserAction {
    /// Detect all installed browsers
    Detect,
    /// Install Chrome for Testing
    Install {
        /// Install headless-shell instead (smaller, faster)
        #[arg(long)]
        headless_shell: bool,
        /// Install specific version (default: latest stable)
        #[arg(long)]
        version: Option<String>,
        /// Force reinstall even if already present
        #[arg(long)]
        force: bool,
        /// No network: use a previously validated managed browser or fail
        #[arg(long)]
        offline: bool,
    },
    /// Make sure a browser is available; downloads Chrome for Testing only with --yes
    Ensure {
        /// Consent to the one-time managed download if no browser is found
        /// (required in non-interactive and CI runs)
        #[arg(long)]
        yes: bool,
        /// Install headless-shell instead (smaller, faster)
        #[arg(long)]
        headless_shell: bool,
        /// No network: only report an existing browser
        #[arg(long)]
        offline: bool,
    },
    /// Remove managed browser installation
    Remove {
        /// Remove all managed browsers
        #[arg(long)]
        all: bool,
    },
    /// Print path of the active browser
    Path,
}

pub use crate::model::{AnnexKind, ColorPolicy, InteractiveMode, ReportLevel, WcagLevel};

/// `--display`: one mode of the data-display convention, or `all` (#653).
#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
#[value(rename_all = "lowercase")]
pub enum DisplaySelection {
    Calm,
    Text,
    Visual,
    All,
}

impl DisplaySelection {
    /// The single mode to audit, `None` for `all`.
    pub fn mode(self) -> Option<crate::display::DisplayMode> {
        match self {
            DisplaySelection::Calm => Some(crate::display::DisplayMode::Calm),
            DisplaySelection::Text => Some(crate::display::DisplayMode::Text),
            DisplaySelection::Visual => Some(crate::display::DisplayMode::Visual),
            DisplaySelection::All => None,
        }
    }
}

/// A module `--modules` can select next to the accessibility checks (#913).
#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleChoice {
    /// The accessibility checks alone; they run in every selection.
    #[value(name = "a11y")]
    A11y,
    /// Core Web Vitals and the throttled performance passes.
    #[value(name = "performance", alias = "perf")]
    Performance,
    /// Meta tags, headings, structured data.
    #[value(name = "seo")]
    Seo,
    /// Security headers.
    #[value(name = "security")]
    Security,
    /// Mobile friendliness.
    #[value(name = "mobile")]
    Mobile,
    /// HTML5 spec-conformance.
    #[value(name = "html-conform")]
    HtmlConform,
    /// Tech stack detection from in-page signals.
    #[value(name = "stack")]
    Stack,
}

impl ModuleChoice {
    /// The pipeline module this choice selects; `a11y` selects none.
    pub fn module(self) -> Option<crate::audit::Module> {
        use crate::audit::Module;
        match self {
            ModuleChoice::A11y => None,
            ModuleChoice::Performance => Some(Module::Performance),
            ModuleChoice::Seo => Some(Module::Seo),
            ModuleChoice::Security => Some(Module::Security),
            ModuleChoice::Mobile => Some(Module::Mobile),
            ModuleChoice::HtmlConform => Some(Module::HtmlConform),
            ModuleChoice::Stack => Some(Module::Stack),
        }
    }
}

/// Output format options
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    /// JSON output (machine-readable)
    #[value(name = "json")]
    Json,
    /// CLI table output (human-readable)
    #[value(name = "table")]
    Table,
    /// PDF report output (via Typst)
    #[value(name = "pdf")]
    Pdf,
    /// AI/LLM-optimised JSON output (task-oriented, impact-sorted)
    #[value(name = "ai")]
    Ai,
    /// Compact summary JSON for ranking dashboards (lastAudit-compatible)
    #[value(name = "summary")]
    Summary,
    /// SARIF 2.1.0 output for GitHub Code Scanning and other SARIF consumers
    #[value(name = "sarif")]
    Sarif,
    /// CSV output with one row per occurrence (formula-injection safe)
    #[value(name = "csv")]
    Csv,
    /// GitLab Code Quality JSON output
    #[value(name = "gitlab")]
    Gitlab,
}

/// Batch lifecycle progress policy, independent of `--quiet` (#530).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum ProgressPolicy {
    /// Interactive bar for a terminal, bounded lifecycle lines otherwise (default)
    #[default]
    #[value(name = "auto")]
    Auto,
    /// Force the interactive bar even when not a terminal
    #[value(name = "always")]
    Always,
    /// No progress/lifecycle output at all
    #[value(name = "never")]
    Never,
}

/// How `--max-pages` selects URLs from a batch input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[value(rename_all = "kebab-case")]
pub enum SampleStrategy {
    /// The first N URLs in source order
    #[value(name = "first", alias = "first-n")]
    #[serde(rename = "first", alias = "first-n")]
    FirstN,
    /// Deterministic round-robin across URL templates, home page first
    #[default]
    Spread,
    /// Deterministic draw across structural strata (language, section, extension)
    Stratified,
}

/// How the browser should identify itself when making requests
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RequestMode {
    /// Simulate a real browser (avoids bot detection)
    #[default]
    Browser,
    /// Identify as an audit bot (transparent, RFC 9309)
    Bot,
}

impl std::fmt::Display for OutputFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OutputFormat::Json => write!(f, "json"),
            OutputFormat::Table => write!(f, "table"),
            OutputFormat::Pdf => write!(f, "pdf"),
            OutputFormat::Ai => write!(f, "ai"),
            OutputFormat::Summary => write!(f, "summary"),
            OutputFormat::Sarif => write!(f, "sarif"),
            OutputFormat::Csv => write!(f, "csv"),
            OutputFormat::Gitlab => write!(f, "gitlab"),
        }
    }
}

impl Args {
    /// Returns the effective timeout in seconds (CLI value or default 30).
    pub fn effective_timeout(&self) -> u64 {
        self.timeout.unwrap_or(30)
    }

    /// The browser languages of the run: `--accept-language`, else
    /// `[audit] accept_language`, else [`crate::browser::DEFAULT_ACCEPT_LANGUAGE`].
    pub fn effective_accept_language(&self) -> String {
        self.accept_language
            .clone()
            .unwrap_or_else(|| crate::browser::DEFAULT_ACCEPT_LANGUAGE.to_string())
    }

    /// Returns the effective concurrency: the CLI value, else 3 — or 1 when
    /// journeys run on a browser that stalls under parallel keyboard
    /// journeys (full browser on macOS).
    pub fn effective_concurrency(&self) -> usize {
        self.concurrency.unwrap_or_else(|| {
            if self.interactive.is_enabled()
                && crate::browser::resolver::parallel_journeys_stall(self.chrome_path.as_deref())
            {
                1
            } else {
                3
            }
        })
    }

    pub fn effective_format(&self) -> OutputFormat {
        if let Some(format) = self.format {
            return format;
        }
        match self.format_from_output() {
            Some(format) => format,
            None if self.per_page_reports => OutputFormat::Pdf,
            None => OutputFormat::Table,
        }
    }

    /// The format the extension of `-o` names.
    pub(crate) fn format_from_output(&self) -> Option<OutputFormat> {
        let extension = self.output.as_deref()?.extension()?.to_str()?;
        match extension.to_ascii_lowercase().as_str() {
            "json" => Some(OutputFormat::Json),
            "pdf" => Some(OutputFormat::Pdf),
            "sarif" => Some(OutputFormat::Sarif),
            "csv" => Some(OutputFormat::Csv),
            _ => None,
        }
    }

    /// A sitemap, URL-file or crawl run audits many pages.
    pub fn is_batch(&self) -> bool {
        self.sitemap.is_some() || self.url_file.is_some() || self.crawl
    }

    /// Measurement runs per throttle profile: `--perf-runs`, else 3 for a
    /// single URL and 1 for a batch (#1231).
    pub fn effective_perf_runs(&self) -> u32 {
        self.perf_runs.unwrap_or(
            if self.is_batch() || !self.module_enabled(ModuleChoice::Performance) {
                1
            } else {
                crate::audit::DEFAULT_PERF_RUNS
            },
        )
    }

    /// Whether `module` runs: every module by default, only the listed ones
    /// with `--modules`.
    pub fn module_enabled(&self, module: ModuleChoice) -> bool {
        self.modules.is_empty() || self.modules.contains(&module)
    }

    /// Whether every module of a full audit runs: no `--modules`, or one that
    /// lists all six.
    pub fn full_audit_enabled(&self) -> bool {
        self.module_set()
            .contains_all(crate::audit::ModuleSet::full())
    }

    /// The modules of the run for the pipeline: every module by default, only
    /// the listed ones with `--modules`, plus the privacy check with
    /// `--privacy-check`.
    pub fn module_set(&self) -> crate::audit::ModuleSet {
        use crate::audit::{Module, ModuleSet};
        let selected = if self.modules.is_empty() {
            ModuleSet::full()
        } else {
            self.modules
                .iter()
                .filter_map(|choice| choice.module())
                .collect()
        };
        if self.privacy_check {
            selected.with(Module::Privacy)
        } else {
            selected
        }
    }

    /// Validate arguments
    /// The declared browser state, if `--storage-state` names one.
    pub fn load_storage_state(&self) -> Result<Option<crate::browser::StorageState>, String> {
        self.storage_state
            .as_deref()
            .map(|path| crate::browser::StorageState::load(path).map_err(|e| e.to_string()))
            .transpose()
    }

    /// The findings baseline, if `--baseline` names one.
    pub fn load_baseline(&self) -> Result<Option<crate::audit::Baseline>, String> {
        self.baseline
            .as_deref()
            .map(|path| {
                crate::audit::Baseline::read(path).map_err(|e| match e {
                    crate::error::AuditError::ConfigError(message) => message,
                    other => other.to_string(),
                })
            })
            .transpose()
    }

    pub fn validate(&self) -> Result<(), String> {
        // Subcommands don't need URL validation
        if self.command.is_some() {
            return Ok(());
        }
        #[cfg(not(feature = "experimental"))]
        if !self.experimental.is_empty() {
            let names: Vec<&str> = self
                .experimental
                .iter()
                .map(|indicator| indicator.flag_name())
                .collect();
            return Err(format!(
                "--experimental {} needs the Cargo feature `experimental`, which this build \
                 does not have. Install with `cargo install auditmysite --features experimental` \
                 or build with `cargo build --features experimental`.",
                names.join(",")
            ));
        }
        if self.remote_debugging_port.is_some() {
            return Err(
                "--remote-debugging-port is not supported: auditmysite starts its own browser with \
                 a fresh profile and cannot attach to a running one. Choose the browser with \
                 --browser-path and a logged-in or consented state with --storage-state."
                    .to_string(),
            );
        }
        self.load_storage_state()?;
        self.load_baseline()?;
        crate::browser::validate_accept_language(&self.effective_accept_language())?;
        if self.write_baseline.is_some() && self.display == Some(DisplaySelection::All) {
            return Err(
                "--write-baseline records one run; --display all runs one audit per mode"
                    .to_string(),
            );
        }

        // At least one input source required
        if self.url.is_none() && self.sitemap.is_none() && self.url_file.is_none() {
            return Err("No input specified. Provide a URL, --sitemap, or --url-file.".to_string());
        }

        // Cannot specify multiple input sources
        let input_count = [
            self.url.is_some(),
            self.sitemap.is_some(),
            self.url_file.is_some(),
        ]
        .iter()
        .filter(|&&x| x)
        .count();

        if input_count > 1 {
            return Err(
                "Only one input source allowed. Use URL, --sitemap, OR --url-file.".to_string(),
            );
        }

        if self.crawl && self.url.is_none() {
            return Err("--crawl requires a base URL input".to_string());
        }

        if self.crawl && (self.sitemap.is_some() || self.url_file.is_some()) {
            return Err("--crawl can only be combined with a single base URL".to_string());
        }

        // Validate URL format if provided
        if let Some(ref url) = self.url {
            url::Url::parse(url).map_err(|e| format!("Invalid URL '{}': {}", url, e))?;
        }

        // Validate sitemap URL format if provided
        if let Some(ref sitemap) = self.sitemap {
            url::Url::parse(sitemap)
                .map_err(|e| format!("Invalid sitemap URL '{}': {}", sitemap, e))?;
        }

        // Validate URL file exists
        if let Some(ref file) = self.url_file {
            if !file.exists() {
                return Err(format!("URL file not found: {:?}", file));
            }
        }

        // Validate concurrency
        let concurrency = self.effective_concurrency();
        if concurrency == 0 {
            return Err("Concurrency must be at least 1".to_string());
        }
        if concurrency > 10 {
            return Err("Concurrency cannot exceed 10".to_string());
        }

        let is_batch = self.is_batch();
        if self.perf_runs.is_some_and(|runs| !(1..=9).contains(&runs)) {
            return Err("--perf-runs must be between 1 and 9".to_string());
        }
        if self.perf_runs.is_some_and(|runs| runs > 1) {
            // The throttled passes it repeats exist for a single URL only.
            if is_batch {
                return Err(
                    "--perf-runs measures the throttled passes of a single URL; it is not run in batch mode"
                        .to_string(),
                );
            }
            if !self.module_enabled(ModuleChoice::Performance) {
                return Err(
                    "--perf-runs needs performance checking (do not narrow --modules to exclude performance)"
                        .to_string(),
                );
            }
        }
        // Opt-in extra checks: run in the requested mode or are refused here,
        // never silently reduced to "off" later (#788).
        crate::audit::support_matrix::ExtraCheckRequest {
            isolate_third_party_impact: self.isolate_third_party_impact,
            check_ssr_content: self.check_ssr_content,
            privacy_check: self.privacy_check,
            performance_active: self.module_enabled(ModuleChoice::Performance),
            seo_active: self.module_enabled(ModuleChoice::Seo),
            content_visibility_active: crate::audit::ExperimentalIndicator::closure(
                &self.experimental,
            )
            .contains(&crate::audit::ExperimentalIndicator::ContentVisibility),
            batch: is_batch,
            reuse_cache: self.reuse_cache,
            replay: false,
        }
        .validate()?;
        if !is_batch && !(self.include_path.is_empty() && self.exclude_path.is_empty()) {
            return Err(
                "--include-path/--exclude-path need a batch input: --sitemap, --url-file or --crawl"
                    .to_string(),
            );
        }
        if self.sample_strategy == SampleStrategy::Stratified {
            if !is_batch {
                return Err(
                    "--sample-strategy stratified needs a batch input: --sitemap, --url-file or --crawl"
                        .to_string(),
                );
            }
            if self.max_pages == 0 {
                return Err(
                    "--sample-strategy stratified needs --max-pages as the sample budget"
                        .to_string(),
                );
            }
        }
        for pattern in self.include_path.iter().chain(&self.exclude_path) {
            if !(pattern.starts_with('/') || pattern.starts_with('*')) {
                return Err(format!(
                    "Path pattern '{pattern}' must start with '/' or '*': it is matched \
                     against the URL path, e.g. '/{pattern}'"
                ));
            }
        }

        if self.crawl_depth == 0 {
            return Err("Crawl depth must be at least 1".to_string());
        }

        // Cannot be both verbose and quiet
        if self.verbose && self.quiet {
            return Err("Cannot use --verbose and --quiet together".to_string());
        }

        // One report per mode: a single stdout stream cannot carry several
        // JSON/SARIF documents. PDF derives a file name, table prints each.
        if self.display == Some(DisplaySelection::All)
            && self.output.is_none()
            && !matches!(
                self.effective_format(),
                OutputFormat::Pdf | OutputFormat::Table
            )
        {
            return Err(
                "--display all writes one report per mode; pass --output <FILE>".to_string(),
            );
        }

        // `--also-json` writes `<-o without extension>.json`; per-page runs
        // name their own files.
        if self.also_json
            && !self.per_page_reports
            && self.effective_format() != OutputFormat::Json
            && self.output.as_ref().is_some_and(|path| {
                path.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            })
        {
            return Err("--also-json would overwrite the --output file; \
                 give --output another extension than .json"
                .to_string());
        }

        // Per-page reports write into a directory; each
        // mode needs its own, or the modes overwrite each other's page files
        // and index.json/findings.jsonl. `-o DIR` becomes `DIR-calm`, ...
        if self.display == Some(DisplaySelection::All)
            && self.per_page_reports
            && self.output.as_ref().is_none_or(|p| p.extension().is_some())
        {
            return Err("--display all with per-page reports needs \
                 --output <DIR> without a file extension; each mode writes to <DIR>-<mode>"
                .to_string());
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn test_output_format_display() {
        assert_eq!(OutputFormat::Json.to_string(), "json");
        assert_eq!(OutputFormat::Table.to_string(), "table");
        assert_eq!(OutputFormat::Pdf.to_string(), "pdf");
    }

    #[test]
    fn test_interactive_defaults_to_full() {
        let args = Args::parse_from(["auditmysite", "https://example.com"]);
        assert_eq!(args.interactive, InteractiveMode::Full);
    }

    #[test]
    fn test_interactive_can_be_disabled_explicitly() {
        let args = Args::parse_from(["auditmysite", "https://example.com", "--interactive", "off"]);
        assert_eq!(args.interactive, InteractiveMode::Off);
    }

    #[test]
    fn test_report_mode_defaults_to_false_and_can_be_enabled() {
        let args = Args::parse_from(["auditmysite", "https://example.com"]);
        assert!(!args.report_mode);

        let args = Args::parse_from(["auditmysite", "https://example.com", "--report-mode"]);
        assert!(args.report_mode);
    }

    #[test]
    fn test_help_does_not_reference_removed_formats_or_flags() {
        let mut command = Args::command();
        let help = command.render_long_help().to_string();

        assert!(help.contains("--browser-path"));
        assert!(help.contains("--url-file"));
        assert!(help.contains("json"));
        assert!(help.contains("table"));
        assert!(help.contains("pdf"));
        assert!(help.contains("Default behavior: print a terminal table and write nothing."));
        // `html-conform` is a module name, not the removed html format.
        assert!(!help.replace("html-conform", "").contains("html"));
        assert!(!help.contains("markdown"));
        assert!(!help.contains("--urls"));
    }

    fn test_args(url: Option<&str>) -> Args {
        Args {
            expect_indexable: None,
            baseline: None,
            write_baseline: None,
            command: None,
            url: url.map(|s| s.to_string()),
            sitemap: None,
            url_file: None,
            crawl: false,
            level: WcagLevel::AA,
            format: None,
            output: None,
            chrome_path: None,
            remote_debugging_port: None,
            max_pages: 0,
            performance_sample: 0,
            crawl_depth: 2,
            concurrency: None,
            timeout: None,
            stability_budget_ms: 1500,
            no_sandbox: false,
            disable_images: false,
            verbose: false,
            quiet: false,
            color: ColorPolicy::Auto,
            progress: ProgressPolicy::Auto,
            full: false,
            modules: Vec::new(),
            experimental: Vec::new(),
            privacy_check: false,
            isolate_third_party_impact: false,
            perf_runs: None,
            check_ssr_content: false,
            reuse_cache: false,
            prefer_sitemap: false,
            per_page_reports: false,
            include_path: Vec::new(),
            exclude_path: Vec::new(),
            sample_strategy: SampleStrategy::Spread,
            screen_reader_report: false,
            dismiss_consent: false,
            exclude_selector: Vec::new(),
            interactive: InteractiveMode::Off,
            session: Default::default(),
            accept_language: None,
            allow_state_changes: false,
            storage_state: None,
            state_id: None,
            display: None,
            report_level: ReportLevel::Standard,
            also_report_level: Vec::new(),
            lang: "en".to_string(),
            also_json: false,
            logo: None,
            dev: DevOptions::default(),
            annex: None,
            request_mode: RequestMode::Browser,
            report_mode: false,
            annotations: None,
        }
    }

    #[test]
    fn test_validate_no_input() {
        assert!(test_args(None).validate().is_err());
    }

    /// The default stays `en-US,en`; a value with a quality is refused before
    /// a browser starts (#1110).
    #[test]
    fn accept_language_defaults_and_is_validated() {
        let args = test_args(Some("https://example.com"));
        assert_eq!(args.effective_accept_language(), "en-US,en");
        let mut german = test_args(Some("https://example.com"));
        german.accept_language = Some("de-DE,de".to_string());
        assert!(german.validate().is_ok());
        let mut quality = test_args(Some("https://example.com"));
        quality.accept_language = Some("en-US,en;q=0.9".to_string());
        assert!(quality
            .validate()
            .unwrap_err()
            .contains("--accept-language"));
    }

    #[test]
    fn test_validate_with_url() {
        assert!(test_args(Some("https://example.com")).validate().is_ok());
    }

    #[test]
    fn test_validate_invalid_url() {
        assert!(test_args(Some("not-a-valid-url")).validate().is_err());
    }

    #[test]
    fn test_validate_verbose_and_quiet() {
        let mut args = test_args(Some("https://example.com"));
        args.verbose = true;
        args.quiet = true;
        assert!(args.validate().is_err());
    }

    #[test]
    fn test_validate_crawl_requires_url() {
        let mut args = test_args(None);
        args.crawl = true;
        assert!(args.validate().is_err());
    }

    #[test]
    fn test_validate_crawl_conflicts_with_sitemap() {
        let mut args = test_args(Some("https://example.com"));
        args.crawl = true;
        args.sitemap = Some("https://example.com/sitemap.xml".to_string());
        assert!(args.validate().is_err());
    }

    #[test]
    fn test_effective_format_defaults_to_table_for_single_url() {
        let args = test_args(Some("https://example.com"));
        assert_eq!(args.effective_format(), OutputFormat::Table);
    }

    #[test]
    fn test_effective_format_defaults_to_table_for_batch() {
        let mut args = test_args(None);
        args.sitemap = Some("https://example.com/sitemap.xml".to_string());
        assert_eq!(args.effective_format(), OutputFormat::Table);
    }

    #[test]
    fn test_effective_format_follows_the_output_extension() {
        let mut args = test_args(Some("https://example.com"));
        for (path, expected) in [
            ("report.json", OutputFormat::Json),
            ("report.JSON", OutputFormat::Json),
            ("report.pdf", OutputFormat::Pdf),
            ("report.sarif", OutputFormat::Sarif),
            ("report.txt", OutputFormat::Table),
            ("report", OutputFormat::Table),
        ] {
            args.output = Some(PathBuf::from(path));
            assert_eq!(args.effective_format(), expected, "{path}");
        }
        args.output = Some(PathBuf::from("report.json"));
        args.format = Some(OutputFormat::Pdf);
        assert_eq!(args.effective_format(), OutputFormat::Pdf, "-f wins");
    }

    #[test]
    fn test_default_run_is_english_and_writes_nothing() {
        let args = Args::parse_from(["auditmysite", "https://example.com"]);
        assert_eq!(args.lang, "en");
        assert_eq!(args.effective_format(), OutputFormat::Table);
        assert!(args.output.is_none());
        assert!(!args.screen_reader_report);
        assert!(
            Args::try_parse_from(["auditmysite", "https://example.com", "--lang", "de"]).is_ok()
        );
        assert!(Args::try_parse_from([
            "auditmysite",
            "https://example.com",
            "--no-screen-reader-report"
        ])
        .is_err());
    }

    #[test]
    fn test_effective_format_defaults_to_pdf_for_per_page_batch_reports() {
        let mut args = test_args(None);
        args.sitemap = Some("https://example.com/sitemap.xml".to_string());
        args.per_page_reports = true;
        assert_eq!(args.effective_format(), OutputFormat::Pdf);
    }

    #[test]
    fn test_full_audit_enabled_by_default() {
        let args = test_args(Some("https://example.com"));
        assert!(args.full_audit_enabled());
    }

    #[test]
    fn test_modules_narrow_the_default_set() {
        let args = Args::parse_from([
            "auditmysite",
            "https://example.com",
            "--modules",
            "seo,perf",
        ]);
        assert!(!args.full_audit_enabled());
        assert!(args.module_enabled(ModuleChoice::Seo));
        assert!(args.module_enabled(ModuleChoice::Performance));
        assert!(!args.module_enabled(ModuleChoice::Mobile));
        assert!(!args.module_enabled(ModuleChoice::Security));

        let args = Args::parse_from(["auditmysite", "https://example.com", "--modules", "a11y"]);
        assert!(!args.module_enabled(ModuleChoice::Performance));
        assert!(!args.module_enabled(ModuleChoice::HtmlConform));
        assert!(!args.module_enabled(ModuleChoice::Stack));
    }

    #[test]
    fn test_modules_and_full_exclude_each_other() {
        assert!(Args::try_parse_from([
            "auditmysite",
            "https://example.com",
            "--full",
            "--modules",
            "seo"
        ])
        .is_err());
        assert!(
            Args::try_parse_from(["auditmysite", "https://example.com", "--modules", "pdf"])
                .is_err()
        );
    }

    #[test]
    fn test_removed_flags_are_unknown() {
        for flag in [
            "--performance",
            "--skip-performance",
            "--seo",
            "--security",
            "--mobile",
            "--skip-mobile",
            "--html-conform",
            "--stack",
            "--force-refresh",
            "--no-sitemap-suggest",
            "--detect-chrome",
            "--technician",
        ] {
            assert!(
                Args::try_parse_from(["auditmysite", "https://example.com", flag]).is_err(),
                "{flag} is still accepted"
            );
        }
    }

    fn per_page_json_args(extra: &[&str]) -> Args {
        let mut argv = vec![
            "auditmysite",
            "--sitemap",
            "https://example.com/sitemap.xml",
            "--per-page-reports",
            "-f",
            "json",
            "--modules",
            "seo,html-conform",
        ];
        argv.extend_from_slice(extra);
        Args::parse_from(argv)
    }

    #[test]
    fn display_all_with_per_page_reports_needs_an_output_directory() {
        let mut args = per_page_json_args(&["--display", "all"]);
        args.output = None;
        assert!(args.validate().unwrap_err().contains("--display all"));
        args.output = Some(PathBuf::from("reports/geo.json"));
        assert!(args.validate().unwrap_err().contains("--display all"));
        args.output = Some(PathBuf::from("reports/geo-tech"));
        assert!(args.validate().is_ok());
    }

    #[test]
    fn also_json_refuses_to_overwrite_the_output_file() {
        let parse = |extra: &[&str]| {
            let base = ["auditmysite", "https://example.com", "--also-json"];
            Args::parse_from(base.iter().chain(extra))
        };
        for format in ["sarif", "summary", "ai", "table", "pdf"] {
            let error = parse(&["-f", format, "-o", "out/report.json"])
                .validate()
                .unwrap_err();
            assert!(error.contains("--also-json"), "{format}: {error}");
        }
        assert!(parse(&["-o", "report.json"]).validate().is_ok());
        assert!(parse(&["-f", "sarif", "-o", "report.sarif"])
            .validate()
            .is_ok());
    }

    /// `spread` is the default; `--sample` is the short spelling of
    /// `--sample-strategy`, and `first` (alias `first-n`) keeps the old order.
    #[test]
    fn sample_strategy_defaults_to_spread_and_accepts_first() {
        let sitemap = [
            "auditmysite",
            "--sitemap",
            "https://example.com/sitemap.xml",
        ];
        let parse = |extra: &[&str]| {
            Args::try_parse_from(sitemap.iter().chain(extra))
                .expect("arguments parse")
                .sample_strategy
        };
        assert_eq!(parse(&[]), SampleStrategy::Spread);
        assert_eq!(parse(&["--sample", "first"]), SampleStrategy::FirstN);
        assert_eq!(
            parse(&["--sample-strategy", "first-n"]),
            SampleStrategy::FirstN
        );
        assert_eq!(parse(&["--sample", "spread"]), SampleStrategy::Spread);
        assert_eq!(
            parse(&["--sample-strategy", "stratified"]),
            SampleStrategy::Stratified
        );
        // Spread needs neither a budget nor a batch input: without a cap it
        // changes nothing.
        let args = Args::try_parse_from(["auditmysite", "https://example.com"]).unwrap();
        assert!(args.validate().is_ok());
    }

    #[test]
    fn stratified_sampling_needs_batch_input_and_budget() {
        let mut args = test_args(Some("https://example.com"));
        args.sample_strategy = SampleStrategy::Stratified;
        assert!(args.validate().unwrap_err().contains("batch input"));

        let mut args = test_args(None);
        args.sitemap = Some("https://example.com/sitemap.xml".to_string());
        args.sample_strategy = SampleStrategy::Stratified;
        assert!(args.validate().unwrap_err().contains("--max-pages"));
        args.max_pages = 20;
        assert!(args.validate().is_ok());
    }

    #[test]
    fn path_filters_need_a_batch_input() {
        let mut args = test_args(Some("https://example.com"));
        args.include_path = vec!["/blog/**".to_string()];
        assert!(args.validate().unwrap_err().contains("--include-path"));

        let mut args = test_args(Some("https://example.com"));
        args.crawl = true;
        args.exclude_path = vec!["/tag/**".to_string()];
        assert!(args.validate().is_ok());
    }

    #[test]
    fn path_patterns_must_be_anchored() {
        let mut args = test_args(None);
        args.sitemap = Some("https://example.com/sitemap.xml".to_string());
        args.include_path = vec!["blog/*".to_string()];
        let err = args.validate().unwrap_err();
        assert!(err.contains("'/blog/*'"), "{err}");

        args.include_path = vec!["**/feed".to_string(), "/blog/**".to_string()];
        assert!(args.validate().is_ok());
    }

    #[test]
    fn path_flags_are_repeatable() {
        let args = Args::parse_from([
            "auditmysite",
            "--sitemap",
            "https://example.com/sitemap.xml",
            "--include-path",
            "/a/**",
            "--include-path",
            "/b/**",
            "--exclude-path",
            "/a/tag/**",
        ]);
        assert_eq!(args.include_path, vec!["/a/**", "/b/**"]);
        assert_eq!(args.exclude_path, vec!["/a/tag/**"]);
    }

    #[test]
    fn perf_runs_needs_a_single_url_with_performance_and_stays_in_range() {
        let check = |argv: &[&str]| {
            let mut full = vec!["auditmysite"];
            full.extend_from_slice(argv);
            Args::try_parse_from(full).unwrap().validate()
        };
        assert!(check(&["https://example.com", "--full", "--perf-runs", "3"]).is_ok());
        assert!(check(&[
            "https://example.com",
            "--modules",
            "performance",
            "--perf-runs",
            "9"
        ])
        .is_ok());
        let e = check(&["https://example.com", "--full", "--perf-runs", "10"]).unwrap_err();
        assert!(e.contains("between 1 and 9"), "{e}");
        assert!(check(&["https://example.com", "--full", "--perf-runs", "0"]).is_err());
        let e = check(&[
            "https://example.com",
            "--modules",
            "seo",
            "--perf-runs",
            "3",
        ])
        .unwrap_err();
        assert!(e.contains("performance"), "{e}");
        let e = check(&["--url-file", "Cargo.toml", "--full", "--perf-runs", "3"]).unwrap_err();
        assert!(e.contains("single URL"), "{e}");
        // `--perf-runs 1` stays allowed in a batch.
        assert!(check(&["--url-file", "Cargo.toml", "--full", "--perf-runs", "1"]).is_ok());
    }

    /// Three runs for a single URL, one for a batch or without the
    /// performance module, and whatever `--perf-runs` says (#1231).
    #[test]
    fn perf_runs_default_follows_the_mode() {
        let runs = |argv: &[&str]| {
            let mut full = vec!["auditmysite"];
            full.extend_from_slice(argv);
            Args::try_parse_from(full).unwrap().effective_perf_runs()
        };
        assert_eq!(runs(&["https://example.com"]), 3);
        assert_eq!(runs(&["https://example.com", "--perf-runs", "1"]), 1);
        assert_eq!(runs(&["https://example.com", "--perf-runs", "5"]), 5);
        assert_eq!(runs(&["--sitemap", "https://example.com/sitemap.xml"]), 1);
        assert_eq!(runs(&["--url-file", "urls.txt"]), 1);
        assert_eq!(runs(&["https://example.com", "--modules", "seo"]), 1);
    }

    #[test]
    fn experimental_takes_a_comma_separated_list_of_known_names() {
        use crate::audit::ExperimentalIndicator as I;
        let args = Args::parse_from(["auditmysite", "https://example.com"]);
        assert!(args.experimental.is_empty(), "off by default");
        let args = Args::parse_from([
            "auditmysite",
            "https://example.com",
            "--full",
            "--experimental",
            "ux,ai-visibility,commerce",
        ]);
        assert_eq!(args.experimental, vec![I::Ux, I::AiVisibility, I::Commerce]);
        // Without the Cargo feature the names parse but `validate` refuses them.
        assert_eq!(args.validate().is_ok(), cfg!(feature = "experimental"));
        for old_name in ["ai_visibility", "all", "design-quality"] {
            assert!(
                Args::try_parse_from(["auditmysite", "https://e.com", "--experimental", old_name])
                    .is_err(),
                "{old_name}"
            );
        }
    }

    #[test]
    fn ssr_content_check_needs_the_content_visibility_indicator() {
        let mut argv = vec!["auditmysite", "https://example.com", "--check-ssr-content"];
        let e = Args::parse_from(&argv).validate().unwrap_err();
        assert!(e.contains("--experimental content-visibility"), "{e}");

        argv.extend(["--experimental", "content-visibility"]);
        #[cfg(feature = "experimental")]
        {
            assert!(Args::parse_from(&argv).validate().is_ok());

            // The module selection still decides whether SEO runs.
            argv.extend(["--modules", "performance"]);
            let e = Args::parse_from(&argv).validate().unwrap_err();
            assert!(e.contains("SEO"), "{e}");
        }
        #[cfg(not(feature = "experimental"))]
        {
            let e = Args::parse_from(&argv).validate().unwrap_err();
            assert!(e.contains("`experimental`"), "{e}");
        }
    }

    /// #1117: a build without the Cargo feature `experimental` has none of the
    /// six indicators; `--experimental` says so and names the feature.
    #[cfg(not(feature = "experimental"))]
    #[test]
    fn experimental_without_the_feature_names_the_feature() {
        let e = Args::parse_from(["auditmysite", "https://example.com", "--experimental", "ux"])
            .validate()
            .unwrap_err();
        assert!(e.contains("--experimental ux"), "{e}");
        assert!(e.contains("Cargo feature `experimental`"), "{e}");
        assert!(e.contains("--features experimental"), "{e}");
    }
}
