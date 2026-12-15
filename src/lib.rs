//! AuditMySite - WCAG 2.2 AA accessibility checker
//!
//! **Stability:** only the CLI and the JSON report (its schemas) are stable. The Rust API of this
//! crate carries no stability promise: any `pub` item, curated or not, and every `#[doc(hidden)]`
//! one, may change in any release, and the changelog notes it under **Library:** at best. The
//! crate is published as a library because auditmysite Studio drives the pipeline from Rust; the
//! entry points Studio uses are listed in `docs/reference/api.md`, and modules are narrowed to
//! `pub(crate)` one by one (#940). To consume audit results from another program, use the CLI and
//! the JSON report.
//!
//! An accessibility auditing tool written in Rust.
//! Uses Chrome DevTools Protocol (CDP) to extract the Accessibility Tree
//! and analyze it for WCAG violations.
//!
//! ## Features
//!
//! - **Fast**: Rust performance with async processing
//! - **Accurate**: Uses browser's native Accessibility Tree
//! - **Focused**: automates a documented subset of the 55 WCAG 2.2 A/AA
//!   criteria (see `docs/PARITY_CONTRACT.jsonc`), plus a few AAA criteria;
//!   AAA coverage is not comprehensive
//! - **Flexible**: CLI, library, and API interfaces
//!
//! ## Quick Start
//!
//! ```no_run
//! use auditmysite::browser::BrowserManager;
//! use auditmysite::audit::{run_single_audit, ModuleSet, PipelineConfig};
//! use auditmysite::model::WcagLevel;
//!
//! #[tokio::main]
//! async fn main() -> anyhow::Result<()> {
//!     // Create browser manager (auto-detects Chrome)
//!     let browser = BrowserManager::new().await?;
//!
//!     // Configure the audit. `PipelineConfig::default()` is the default CLI
//!     // run (WCAG AA, every module); this narrows it to the accessibility
//!     // checks. Fields without a `with_*` setter are assigned directly.
//!     let mut config = PipelineConfig::default()
//!         .with_wcag_level(WcagLevel::AA)
//!         .with_modules(ModuleSet::none());
//!     config.timeout_secs = 30;
//!
//!     // Run audit
//!     let report = run_single_audit("https://example.com", &browser, &config).await?;
//!
//!     // Print results
//!     println!("Score: {}", report.accessibility.score);
//!     println!("Passed: {}", report.passed());
//!     println!("Violations: {}", report.violation_count());
//!
//!     // Close browser
//!     browser.close().await?;
//!
//!     Ok(())
//! }
//! ```
//!
//! ## Public surface
//!
//! None of this is a stability promise (see above). The entry points are in [`audit`] (pipeline,
//! batch, report types, normalised report), [`browser`] (browser management), [`output`] (JSON,
//! SARIF, PDF and table writers), [`error`] and [`model`] (shared value types); [`studio`] is the
//! contract with auditmysite_studio. The other `pub` modules are public only for the binaries and
//! the tests and are being narrowed; the table of which modules are entry points, which are hidden
//! and which are already `pub(crate)` is in `docs/reference/api.md`. See `docs/ARCHITECTURE.md`
//! for the full module structure.
//!
//! ## WCAG coverage
//!
//! Which WCAG 2.2 A/AA criteria are automated and which need manual review is
//! frozen in the
//! [parity contract](https://github.com/casoon/auditmysite/blob/main/docs/PARITY_CONTRACT.md).

#![warn(unreachable_pub)]
// docs.rs builds without `--cap-lints warn` since rust-lang/docs.rs#3555, so a
// rustdoc lint fails the docs.rs build instead of shipping broken pages (#588).
#![deny(rustdoc::all)]

#[doc(hidden)]
pub mod a11y_journey;
#[doc(hidden)]
pub mod accessibility;
#[cfg(feature = "experimental")]
#[doc(hidden)]
pub use audit::ai_visibility;
#[doc(hidden)]
pub mod annotations;
pub(crate) mod assessment;
pub mod audit;
#[doc(hidden)]
pub mod best_practices;
pub mod browser;
pub mod cli;
#[cfg(feature = "experimental")]
pub(crate) mod commerce;
pub(crate) mod compare;
#[cfg(feature = "experimental")]
#[doc(hidden)]
pub use audit::content_visibility;
pub(crate) mod contracts;
pub(crate) mod display;
pub mod error;
pub(crate) mod html_conform;
pub(crate) mod i18n;
#[doc(hidden)]
pub mod interaction;
pub(crate) mod lint;
#[cfg(feature = "mcp")]
#[doc(hidden)]
pub mod mcp;
pub(crate) mod mobile;
pub mod model;
pub mod output;
#[doc(hidden)]
pub mod page_flow;
#[doc(hidden)]
pub mod patterns;
#[doc(hidden)]
pub mod performance;
#[doc(hidden)]
pub mod privacy;
pub(crate) mod profile;
#[doc(hidden)]
pub mod registry;
#[doc(hidden)]
pub mod screen_reader;
#[doc(hidden)]
pub mod security;
#[doc(hidden)]
pub mod seo;
#[cfg(feature = "experimental")]
#[doc(hidden)]
pub mod source_quality;
pub mod studio;
#[doc(hidden)]
pub mod taxonomy;
pub(crate) mod tech_stack;
pub(crate) mod util;
#[cfg(feature = "experimental")]
#[doc(hidden)]
pub mod ux;
pub(crate) mod visual;
#[doc(hidden)]
pub mod wcag;

// Re-export commonly used types
pub use accessibility::{AXNode, AXTree};
#[cfg(feature = "experimental")]
pub use ai_visibility::{analyze_ai_visibility, AiVisibilityAnalysis};
pub use assessment::{
    signal_from_check, AssessmentLevel, ContentArea, ContentEvidence, ContentSignal,
    EvidenceConfidence, EvidenceSource,
};
pub use audit::{
    analyze_crawl_links, audit_page, crawl_site, parse_sitemap, read_url_file,
    run_concurrent_batch, AuditReport, BatchConfig, BatchReport, BrokenLink, BrokenLinkSeverity,
    CrawlDiagnostics, CrawlNode, CrawlResult, PerformanceResults, PipelineConfig, RedirectChain,
    Verdict, VerdictResult,
};
pub use browser::{
    detect_all_browsers, resolve_browser, BrowserInstaller, BrowserKind, BrowserManager,
    BrowserMode, BrowserOptions, BrowserPool, BrowserResolveOptions, BrowserSource,
    DetectedBrowser, InstallTarget, PoolConfig, ResolvedBrowser,
};
pub use cli::{Args, BrowserAction, Command, OutputFormat, WcagLevel};
#[cfg(feature = "experimental")]
pub use content_visibility::{analyze_content_visibility, ContentVisibilityAnalysis};
pub use display::{AuditedDisplayMode, DisplayMode, DisplayModesInfo, VisualisationCount};
pub use error::{AuditError, Result};
pub use html_conform::{message::SchemaDetail, HtmlConformAnalysis, HtmlConformFinding};
pub use i18n::I18n;
pub use mobile::{analyze_mobile_friendliness, MobileFriendliness};
pub use output::format_json_normalized;
pub use page_flow::PageIntent;
#[cfg(feature = "experimental")]
pub use page_flow::{analyze_journey, analyze_journey_with_dom_check, JourneyAnalysis};
pub use performance::{
    calculate_performance_score, extract_web_vitals, PerformanceScore, WebVitals,
};
pub use screen_reader::{
    announce, announce_localized, linearize, linearize_with_ignored, navigation_views,
    IgnoredReadingNode, NavigationViews, ReadingItem,
};
pub use security::{analyze_security, SecurityAnalysis};
pub use seo::{analyze_seo, SeoAnalysis};
#[cfg(feature = "experimental")]
pub use source_quality::{analyze_source_quality, SourceQualityAnalysis};
pub use tech_stack::{Confidence as TechConfidence, DetectedTech, TechCategory, TechStackAnalysis};
#[cfg(feature = "experimental")]
pub use ux::{analyze_ux, UxAnalysis};
pub use wcag::{Severity, Violation, WcagResults};
