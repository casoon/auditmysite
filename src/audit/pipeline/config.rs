//! [`PipelineConfig`]: what one audit run checks, its defaults and setters.

use super::super::catalog::AuditCatalog;
use super::super::module::Viewport;
use crate::audit::{Module, ModuleSet};
use crate::model::WcagLevel;

/// Measurement runs per throttle profile of a single-URL audit (#1231).
pub(crate) const DEFAULT_PERF_RUNS: u32 = 3;

/// Audit pipeline configuration.
///
/// [`PipelineConfig::default`] is the default CLI run. Start from it and
/// change what differs, with the `with_*` setters or by assigning a field:
///
/// ```
/// use auditmysite::audit::{Module, ModuleSet, PipelineConfig};
/// use auditmysite::cli::WcagLevel;
///
/// let mut config = PipelineConfig::default()
///     .with_wcag_level(WcagLevel::AAA)
///     .with_modules(ModuleSet::none().with(Module::Seo));
/// config.timeout_secs = 60;
/// ```
///
/// Non-exhaustive: a new option is a new field, so code outside this crate
/// cannot write the struct literal (nor `PipelineConfig { .., ..base }`).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PipelineConfig {
    /// WCAG conformance level to check
    pub wcag_level: WcagLevel,
    /// Page load timeout in seconds
    pub timeout_secs: u64,
    /// Bounded late-render stabilization budget after navigation.
    pub stability_budget_ms: u64,
    /// Whether to be verbose
    pub verbose: bool,
    /// Modules that run next to the accessibility checks (#933).
    /// [`ModuleSet::full`] is `--full`; [`Module::Privacy`] is the opt-in
    /// `--privacy-check` and not part of it. The privacy check runs once per
    /// URL (`run_extra_page_checks`), in single and batch mode alike.
    pub modules: ModuleSet,
    /// Set by [`PipelineConfig::for_viewport`] when the run asked for the
    /// security module that the per-pass config drops: the library check of
    /// best practices is a security check and must still run (#1276).
    pub(crate) security_requested: bool,
    /// Measurement runs per throttle profile (`--perf-runs`, at least 1;
    /// `DEFAULT_PERF_RUNS` by default). The reported vitals are the per-metric
    /// medians; the spread and the stability verdict are stored beside them.
    pub perf_runs: u32,
    /// Run the opt-in isolated third-party script impact measurement
    /// (#531): reload the page once per top third-party origin with that
    /// origin's requests blocked via CDP, and diff TBT against the baseline.
    /// Requires [`Module::Performance`] in `modules` (a TBT baseline and the
    /// third-party attribution must exist) — costly even relative to other
    /// `--full` checks, one extra full page reload per isolated origin
    /// (capped at `performance::MAX_ISOLATED_ORIGINS`). Runs in single and
    /// batch mode alike (`run_extra_page_checks`, #788).
    pub check_isolate_third_party_impact: bool,
    /// Run the opt-in SSR/hydration content-gap check (#534): reload the
    /// page once with JavaScript execution disabled via CDP
    /// `Emulation.setScriptExecutionDisabled` and compare visible content
    /// length against the normal, JavaScript-enabled load. Requires
    /// [`Module::Seo`] in `modules` and the experimental content-visibility
    /// indicator to run — the resulting finding is attached to it, and it is
    /// only derived when SEO checking is active. Costly like the other opt-in extra-reload passes: one
    /// extra full page reload. Runs in single and batch mode alike.
    pub check_ssr_content: bool,
    /// Experimental indicators asked for with `--experimental` (#916). None is
    /// part of a full audit; the ones they are derived from run with them
    /// (see [`PipelineConfig::runs_indicator`]).
    pub experimental: Vec<crate::audit::ExperimentalIndicator>,
    /// `[rules] disabled`/`enabled_only` from `auditmysite.toml`, by axe_id.
    /// Consulted by `check_all_with_config` for tree-based rules, by
    /// `wcag::shared::retain_allowed` for the shared rules (own id or a legacy
    /// id from `LEGACY_RULE_IDS`) and, inline,
    /// by reflow (`css-overflow-hidden`, matching the user-visible finding id
    /// rather than the `"reflow"` logging-only label — #560), and HTML
    /// content-model conformance (`html-content-model`, #579). Table-driven
    /// `PAGE_RULES` entries are not yet covered (their `rule_id` is
    /// logging-only; a single check_fn can emit more than one real axe_id).
    pub rule_filter: crate::wcag::RuleFilterConfig,
    /// Persist audit artifacts under ~/.auditmysite/cache
    pub persist_artifacts: bool,
    /// Capture desktop + mobile screenshots for PDF cover page
    pub capture_screenshots: bool,
    /// Capture cropped element-evidence screenshots for confirmed WCAG
    /// violations (single-URL PDF only — see evidence-grade findings plan).
    pub capture_element_evidence: bool,
    /// Attempt to dismiss cookie consent banners before auditing
    pub dismiss_consent: bool,
    /// User-supplied exclusion selectors (`--exclude-selector` plus
    /// `[audit] exclude_selectors`, #645). The built-in
    /// `[data-audit-exclude]` is always applied on top — see
    /// `exclusion::effective_selectors`.
    pub exclude_selectors: Vec<String>,
    /// Accessibility-Journey-Layer mode (off/basic/full).
    pub interactive: crate::model::InteractiveMode,
    /// Whether journeys that can submit a form or change a cart may run
    /// (`--allow-state-changes`); part of the measurement profile.
    pub allow_state_changes: bool,
    /// Wall-clock budget for the interactive phase per URL (milliseconds).
    pub journey_budget_ms: u64,
    /// Session policy of the browser the pages run in; part of the
    /// measurement profile (#787).
    pub session: crate::browser::SessionPolicy,
    /// Languages the browser sends as `Accept-Language` and reports as
    /// `navigator.languages` (`--accept-language`, #1110): a plain list of
    /// language tags. Part of the cache signature: a result measured in
    /// another language is another measurement. The profile records the
    /// value of the browser that took the measurement.
    pub accept_language: String,
    /// User agent the browser sends instead of its own (`--request-mode bot`).
    /// Like `disable_images` an option of the browser (`BrowserOptions`) the
    /// pages are measured in, stated here for the cache signature: a server may
    /// answer another client with another page.
    pub user_agent: Option<String>,
    /// Whether the browser runs without images (`--disable-images`).
    pub disable_images: bool,
    /// Declared browser state every page starts from (#787). Its values are
    /// never reported; the profile carries digest and counts.
    pub storage_state: Option<crate::browser::StorageState>,
    /// Name of that state, stored in the measurement profile.
    pub state_id: Option<String>,
    /// Report locale ("de" / "en") — used for i18n stopword loading.
    pub lang: String,
    /// Display mode of the data-display convention to audit in (#653).
    /// `None` audits the site default, the behaviour before `--display`.
    pub display_mode: Option<crate::display::DisplayMode>,
    /// Indexability the audited pages are meant to have (#780): declared
    /// (`--expect-indexable`, `[audit] expect_indexable`) or implied by a
    /// sitemap run. Decides whether `noindex` is a blocker.
    pub indexability: crate::audit::finding_contract::IndexabilityExpectation,
    /// Verdict profile of the run (#781), stored with every report so all
    /// outputs derive the same decision.
    pub decision_profile: crate::audit::verdict::DecisionProfile,
}

impl Default for PipelineConfig {
    /// The default CLI run (`auditmysite <URL>` without a config file): WCAG
    /// AA, every module of [`ModuleSet::full`], no privacy check, no
    /// experimental indicators, the full interactive phase, English.
    ///
    /// The CLI builds its configuration on top of this value
    /// ([`PipelineConfig::from_args_and_config`]); the test
    /// `default_is_the_default_cli_run` holds the two together.
    fn default() -> Self {
        Self {
            wcag_level: WcagLevel::AA,
            timeout_secs: 30,
            stability_budget_ms: 1500,
            verbose: false,
            modules: ModuleSet::full(),
            security_requested: false,
            perf_runs: DEFAULT_PERF_RUNS,
            check_isolate_third_party_impact: false,
            check_ssr_content: false,
            experimental: Vec::new(),
            rule_filter: crate::wcag::RuleFilterConfig::default(),
            persist_artifacts: true,
            capture_screenshots: false,
            capture_element_evidence: false,
            dismiss_consent: false,
            exclude_selectors: Vec::new(),
            interactive: crate::model::InteractiveMode::Full,
            allow_state_changes: false,
            journey_budget_ms: crate::a11y_journey::DEFAULT_BUDGET_MS,
            session: crate::browser::SessionPolicy::Isolated,
            accept_language: crate::browser::DEFAULT_ACCEPT_LANGUAGE.to_string(),
            user_agent: None,
            disable_images: false,
            storage_state: None,
            state_id: None,
            lang: "en".to_string(),
            display_mode: None,
            indexability: Default::default(),
            decision_profile: Default::default(),
        }
    }
}

/// Setters for what a run audits: the conformance level, the modules, the
/// experimental indicators and the interactive phase. Every other option is
/// assigned as a field.
impl PipelineConfig {
    /// Check this WCAG conformance level.
    #[must_use]
    pub fn with_wcag_level(mut self, wcag_level: WcagLevel) -> Self {
        self.wcag_level = wcag_level;
        self
    }

    /// Run these modules next to the accessibility checks.
    #[must_use]
    pub fn with_modules(mut self, modules: ModuleSet) -> Self {
        self.modules = modules;
        self
    }

    /// Run these experimental indicators (and the ones they are derived
    /// from, see [`PipelineConfig::runs_indicator`]).
    #[must_use]
    pub fn with_experimental(
        mut self,
        experimental: Vec<crate::audit::ExperimentalIndicator>,
    ) -> Self {
        self.experimental = experimental;
        self
    }

    /// Run the Accessibility-Journey-Layer in this mode.
    #[must_use]
    pub fn with_interactive(mut self, interactive: crate::model::InteractiveMode) -> Self {
        self.interactive = interactive;
        self
    }
}

impl PipelineConfig {
    /// Whether the run is a full audit: every module of [`ModuleSet::full`]
    /// runs. Stored as `full_audit` in the report.
    pub fn is_full_audit(&self) -> bool {
        self.modules.contains_all(ModuleSet::full())
    }

    /// Whether an experimental indicator runs: it was asked for, or an asked
    /// for indicator is derived from it.
    pub fn runs_indicator(&self, indicator: crate::audit::ExperimentalIndicator) -> bool {
        crate::audit::ExperimentalIndicator::closure(&self.experimental).contains(&indicator)
    }

    /// [`PipelineConfig::runs_indicator`] by module id (`ux`, `journey`,
    /// `ai_visibility`, `content_visibility`, `source_quality`, `commerce`),
    /// for the module catalog, which does not name the indicator enum.
    pub fn runs_experimental_module(&self, module_id: &str) -> bool {
        crate::audit::ExperimentalIndicator::closure(&self.experimental)
            .iter()
            .any(|indicator| indicator.id() == module_id)
    }

    pub fn active_module_labels(&self) -> Vec<&'static str> {
        let mut labels = vec!["Accessibility"];
        if !matches!(self.interactive, crate::model::InteractiveMode::Off) {
            labels.push("Accessibility Journey");
        }
        let catalog = AuditCatalog::standard();
        if let Ok(mut ordered) = catalog.topo_sorted() {
            ordered.retain(|m| m.is_enabled(self));
            for module in &ordered {
                labels.push(module.label());
            }
        }
        labels
    }

    /// Deterministic fingerprint of the audit-relevant configuration.
    ///
    /// Captures every option that changes the audit's findings, scores, or which
    /// modules run, so a cached result can be rejected when the current run
    /// requests a different scope. Excludes options that do not affect content
    /// (timeout, verbosity, persistence, screenshot capture).
    pub fn audit_signature(&self) -> String {
        // `fmt` is bumped whenever the cached `AuditReport` struct shape changes.
        // `AuditReport` has no `deny_unknown_fields`, so an old-shape cache would
        // otherwise deserialize *successfully* (unknown keys ignored, new fields
        // defaulted) and silently drop data within the same tool version. Bumped
        // Bumped to 2 for the ExperienceSection move, 3 for AccessibilitySection,
        // 4 for DiscoverabilitySection, 5 for the new commerce module field,
        // 6 for the commerce trust-pages restructure, 7 for commerce page_kind,
        // 8 for commerce conversion signals, 9 for structured-data rule and
        // page-fit assessments, 10 for the report quality model, 11 for
        // page-stability provenance, 12 for the design_quality module field,
        // 13 for the ai_transparency module field, 14 for rule_filter (#560
        // — disabled/enabled_only now actually change which findings run),
        // 15 for the network_dns module field (#545), 16 for the isolated
        // third-party impact field (#531), 17 for the SSR/hydration
        // content-gap check field (#534), 18 for the html_conform module field,
        // 19 for the exclusions block in the execution record (#645).
        // 20 for the display-mode scope and detection fields (#653).
        // 21 for the frame coverage in the execution record (#715).
        // 22 for the run context and the SEO indexability check (#780).
        // 28 for the privacy module field (#871).
        // 29 for the removal of the design_quality, ai_transparency and
        // network_dns module fields (#915).
        // 30 for the removal of the dark_mode module field (#917).
        // 31 for the engine rule id as the finding `rule_id` (#918).
        // 32 for the experimental indicators moving into `experimental` (#916).
        // 33 for `help_url` as the rule page and the new `understanding_url` (#929).
        // 34 for `viewport_scores.{desktop,mobile}.overall` becoming `site_quality` (#909).
        // 35 for the accessibility breakdown losing its per-area `score` and `detail.accessibility_subcategory_scores` (#902).
        // 36 for `accept_language` in the measurement profile and the signature (#1110).
        // 37 for the finding origin and provider (#1109).
        const CACHE_FMT: u8 = 37;
        let mut disabled = self.rule_filter.disabled_rules.clone();
        disabled.sort();
        let mut enabled_only = self.rule_filter.enabled_only_rules.clone();
        enabled_only.sort();
        format!(
            "v={};fmt={};level={};perf={};seo={};sec={};mobile={};html_conform={};privacy={};isolate_tp_impact={};perf_runs={};ssr_content={};stack={};experimental={};consent={};interactive={:?};state_changes={};journey_budget_ms={};session={};accept_language={};user_agent={};images={};stability_budget_ms={};state_id={};state={};lang={};disabled={};enabled_only={};exclude={};display={};indexable={:?}",
            env!("CARGO_PKG_VERSION"),
            CACHE_FMT,
            self.wcag_level,
            self.modules.contains(Module::Performance) as u8,
            self.modules.contains(Module::Seo) as u8,
            self.modules.contains(Module::Security) as u8,
            self.modules.contains(Module::Mobile) as u8,
            self.modules.contains(Module::HtmlConform) as u8,
            self.modules.contains(Module::Privacy) as u8,
            self.check_isolate_third_party_impact as u8,
            self.perf_runs,
            self.check_ssr_content as u8,
            self.modules.contains(Module::Stack) as u8,
            crate::audit::ExperimentalIndicator::closure(&self.experimental)
                .iter()
                .map(|i| i.flag_name())
                .collect::<Vec<_>>()
                .join(","),
            self.dismiss_consent as u8,
            self.interactive,
            self.allow_state_changes as u8,
            self.journey_budget_ms,
            self.session.as_str(),
            self.accept_language,
            self.user_agent.as_deref().unwrap_or(""),
            !self.disable_images as u8,
            self.stability_budget_ms,
            self.state_id.as_deref().unwrap_or(""),
            self.storage_state.as_ref().map_or("", |s| s.digest.as_str()),
            self.lang,
            disabled.join(","),
            enabled_only.join(","),
            crate::audit::exclusion::effective_selectors(&self.exclude_selectors).join("\u{1f}"),
            self.display_mode.map_or("site_default", |m| m.as_str()),
            self.indexability,
        )
    }
}

impl PipelineConfig {
    /// Return a viewport-specific copy with the correct module on/off pattern.
    ///
    /// Desktop: SEO, security, mobile, privacy and stack detection are off (run on mobile pass).
    /// Mobile:  Security and privacy are off.  All other user flags are respected.
    ///          The privacy capture runs once per page in the extra checks.
    pub fn for_viewport(&self, viewport: Viewport) -> Self {
        match viewport {
            Viewport::Desktop => Self {
                modules: self
                    .modules
                    .without(Module::Seo)
                    .without(Module::Security)
                    .without(Module::Mobile)
                    .without(Module::HtmlConform)
                    .without(Module::Privacy)
                    .without(Module::Stack),
                security_requested: self.security_requested
                    || self.modules.contains(Module::Security),
                perf_runs: 1,
                ..self.clone()
            },
            Viewport::Mobile => Self {
                modules: self
                    .modules
                    .without(Module::Security)
                    .without(Module::Privacy),
                security_requested: self.security_requested
                    || self.modules.contains(Module::Security),
                ..self.clone()
            },
        }
    }
}
