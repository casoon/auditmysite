//! Configuration file support
//!
//! Loads `auditmysite.toml` from the current directory or parent directories.

use clap::ValueEnum;
use serde::Deserialize;
use std::path::PathBuf;
use tracing::info;

use super::args::{Args, InteractiveMode, ModuleChoice, OutputFormat, WcagLevel};
use crate::error::{AuditError, Result};

/// The `[budgets]` section; it lives with the evaluation in `audit::budget`.
pub use crate::audit::budget::BudgetConfig;

const CONFIG_FILENAME: &str = "auditmysite.toml";

/// Configuration file structure
#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub audit: AuditConfig,
    #[serde(default)]
    pub output: OutputConfig,
    #[serde(default)]
    pub modules: ModulesConfig,
    #[serde(default)]
    pub rules: RulesConfig,
    #[serde(default)]
    pub thresholds: ThresholdsConfig,
    #[serde(default)]
    pub verdict: VerdictConfig,
    /// `[budgets]`; the documentation called it `[budget]` up to 2.5.2, so
    /// that name is read as well.
    #[serde(default, alias = "budget")]
    pub budgets: BudgetConfig,
    #[serde(default)]
    pub interactive: InteractiveConfig,
}

/// Accessibility-Journey-Layer configuration.
#[derive(Debug, Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct InteractiveConfig {
    /// `"off"`, `"basic"`, or `"full"`. CLI default is `"full"`.
    pub mode: Option<String>,
    /// Wall-clock budget for the interactive phase per URL (milliseconds).
    /// Phase 1 stores the value; enforcement is wired up from Phase 2.
    pub journey_budget_ms: Option<u64>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct AuditConfig {
    /// WCAG level: "a", "aa", or "aaa"
    pub level: Option<String>,
    /// Page load timeout in seconds
    pub timeout: Option<u64>,
    /// Number of concurrent browser tabs
    pub concurrency: Option<usize>,
    /// CSS selectors whose subtrees are excluded from the findings (#645),
    /// in addition to `--exclude-selector` and the built-in
    /// `[data-audit-exclude]`.
    #[serde(default)]
    pub exclude_selectors: Vec<String>,
    /// Whether the audited pages are meant to be indexed (#780), as
    /// `--expect-indexable`.
    pub expect_indexable: Option<bool>,
    /// Languages the browser sends and reports, as `--accept-language`
    /// (`"de-DE,de"`; the flag takes precedence).
    pub accept_language: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct OutputConfig {
    /// Default output format: "table", "json", or "pdf"
    pub format: Option<String>,
    /// Default output path
    pub path: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ModulesConfig {
    /// Performance analysis: `true` runs only the modules set to `true`,
    /// `false` leaves this one out of the default set
    pub performance: Option<bool>,
    /// Enable SEO analysis
    pub seo: Option<bool>,
    /// Enable security analysis
    pub security: Option<bool>,
    /// Enable mobile analysis
    pub mobile: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct RulesConfig {
    /// List of rule IDs to ignore
    pub ignore: Option<Vec<String>>,
    /// Disable specific rules by axe_id (e.g., ["heading-order", "landmark-one-main"])
    #[serde(default)]
    pub disabled: Vec<String>,
    /// If non-empty, only run these rules (by axe_id)
    #[serde(default)]
    pub enabled_only: Vec<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ThresholdsConfig {
    /// Minimum score to pass (exit code 0)
    pub min_score: Option<f64>,
}

/// CI verdict thresholds (`[verdict]` in auditmysite.toml).
#[derive(Debug, Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct VerdictConfig {
    /// Fail if any WCAG Level A/AA violations with High/Critical severity exist. Default: true.
    pub fail_on_legal_flags: Option<bool>,
    /// Fail if any blocking interaction issues (buttons/forms without accessible names) exist. Default: true.
    pub fail_on_blocking_issues: Option<bool>,
    /// Fail if the accessibility score drops below this value (0 = disabled). Default: disabled.
    pub fail_below_score: Option<u32>,
    /// Warn if the accessibility score drops below this value. Default: 70.
    pub warn_below_score: Option<u32>,
    /// Fail on technical blockers (noindex on a page meant to be indexed).
    /// Default: false — they warn.
    pub fail_on_technical_blockers: Option<bool>,
}

impl VerdictConfig {
    /// The decision profile this configuration resolves to (#781). Unset
    /// values take the contract defaults; a `fail_below_score` of 0 means
    /// disabled.
    pub fn profile(&self) -> crate::audit::verdict::DecisionProfile {
        crate::audit::verdict::DecisionProfile::resolve(
            self.fail_on_legal_flags,
            self.fail_on_blocking_issues,
            self.fail_on_technical_blockers,
            self.fail_below_score,
            self.warn_below_score,
        )
    }
}

impl Config {
    /// Load config from `auditmysite.toml`, searching up from the current directory.
    /// Returns `None` if no config file is found or the file cannot be used;
    /// [`Config::load_checked`] tells the two apart.
    pub fn load() -> Option<Self> {
        Self::load_checked().unwrap_or_else(|e| {
            tracing::warn!("{e}");
            None
        })
    }

    /// Load config from `auditmysite.toml`, searching up from the current directory.
    /// `Ok(None)` when there is no config file. A file that cannot be read,
    /// does not parse, names an unknown key or holds an invalid value is an
    /// error: it may carry the `[verdict]` thresholds of a CI gate, and a run
    /// without them would pass pages the gate is meant to stop.
    pub fn load_checked() -> Result<Option<Self>> {
        let Some(path) = find_config_file() else {
            return Ok(None);
        };
        info!("Loading config from: {}", path.display());
        std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|content| Self::parse(&content))
            .map(Some)
            .map_err(|e| AuditError::ConfigError(format!("cannot use {}: {e}", path.display())))
    }

    fn parse(content: &str) -> std::result::Result<Self, String> {
        let config: Self = toml::from_str(content).map_err(|e| e.to_string())?;
        for (key, value, allowed) in [
            (
                "[audit] level",
                &config.audit.level,
                &["a", "aa", "aaa"][..],
            ),
            (
                "[output] format",
                &config.output.format,
                &["json", "pdf", "table"][..],
            ),
            (
                "[interactive] mode",
                &config.interactive.mode,
                &["off", "basic", "full"][..],
            ),
        ] {
            if let Some(value) = value {
                if !allowed.contains(&value.to_lowercase().as_str()) {
                    return Err(format!(
                        "{key} is \"{value}\", expected one of: {}",
                        allowed.join(", ")
                    ));
                }
            }
        }
        Ok(config)
    }

    /// Apply config file defaults to CLI args.
    ///
    /// Without the `ArgMatches` a `--level` or `--interactive` given on the
    /// command line looks like clap's default and is replaced;
    /// [`Config::apply_to_parsed_args`] keeps it.
    pub fn apply_to_args(&self, args: &mut Args) {
        self.apply(args, false, false);
    }

    /// Like [`Config::apply_to_args`], but keeps an `--interactive` that the
    /// caller found on the command line.
    pub fn apply_to_args_with_sources(&self, args: &mut Args, interactive_from_cli: bool) {
        self.apply(args, false, interactive_from_cli);
    }

    /// Apply the config file to `args`, which were parsed from `matches`: an
    /// explicit flag wins over the file, the file over the default.
    ///
    /// Clap fills defaults before we see `Args`; `ArgMatches` tells whether
    /// a value came from the command line.
    pub fn apply_to_parsed_args(&self, args: &mut Args, matches: &clap::ArgMatches) {
        let from_cli =
            |id| matches.value_source(id) == Some(clap::parser::ValueSource::CommandLine);
        self.apply(args, from_cli("level"), from_cli("interactive"));
    }

    fn apply(&self, args: &mut Args, level_from_cli: bool, interactive_from_cli: bool) {
        if !level_from_cli {
            if let Some(ref level_str) = self.audit.level {
                match level_str.to_lowercase().as_str() {
                    "a" => args.level = WcagLevel::A,
                    "aa" => args.level = WcagLevel::AA,
                    "aaa" => args.level = WcagLevel::AAA,
                    _ => tracing::warn!("Invalid level in config: {}", level_str),
                }
            }
        }

        if let Some(timeout) = self.audit.timeout {
            if args.timeout.is_none() {
                args.timeout = Some(timeout);
            }
        }

        if let Some(concurrency) = self.audit.concurrency {
            if args.concurrency.is_none() {
                args.concurrency = Some(concurrency);
            }
        }

        if args.accept_language.is_none() {
            args.accept_language = self.audit.accept_language.clone();
        }

        // Output settings
        if let Some(ref fmt) = self.output.format {
            // `-o report.json` names a format as well.
            if args.format.is_none() && args.format_from_output().is_none() {
                match fmt.to_lowercase().as_str() {
                    "json" => args.format = Some(OutputFormat::Json),
                    "pdf" => args.format = Some(OutputFormat::Pdf),
                    "table" => args.format = Some(OutputFormat::Table),
                    _ => tracing::warn!("Invalid format in config: {}", fmt),
                }
            }
        }

        if let Some(ref path) = self.output.path {
            if args.output.is_none() {
                args.output = Some(PathBuf::from(path));
            }
        }

        // Accessibility-Journey-Layer
        if !interactive_from_cli {
            if let Some(ref mode_str) = self.interactive.mode {
                match mode_str.to_lowercase().as_str() {
                    "off" => args.interactive = InteractiveMode::Off,
                    "basic" => args.interactive = InteractiveMode::Basic,
                    "full" => args.interactive = InteractiveMode::Full,
                    other => tracing::warn!("Invalid interactive mode in config: {}", other),
                }
            }
        }

        // Module settings: `--full` and `--modules` state the whole set.
        if !args.full && args.modules.is_empty() {
            let keys = [
                (self.modules.performance, ModuleChoice::Performance),
                (self.modules.seo, ModuleChoice::Seo),
                (self.modules.security, ModuleChoice::Security),
                (self.modules.mobile, ModuleChoice::Mobile),
            ];
            let set_to = |value: bool| {
                keys.iter()
                    .filter(move |(enabled, _)| *enabled == Some(value))
                    .map(|(_, module)| *module)
            };
            args.modules = set_to(true).collect();
            // With `false` keys only, the rest of the default set stays on.
            if args.modules.is_empty() && set_to(false).next().is_some() {
                args.modules = ModuleChoice::value_variants()
                    .iter()
                    .copied()
                    .filter(|module| {
                        *module != ModuleChoice::A11y && !set_to(false).any(|off| off == *module)
                    })
                    .collect();
            }
        }
    }

    /// Returns the effective verdict config, merging the `[verdict]` section with the
    /// legacy `[thresholds].min_score` fallback for backwards compatibility.
    pub fn effective_verdict_config(&self) -> VerdictConfig {
        let mut v = self.verdict.clone();
        if v.fail_below_score.is_none() {
            if let Some(min) = self.thresholds.min_score {
                v.fail_below_score = Some(min as u32);
            }
        }
        v
    }
}

/// Search for config file starting from current dir, walking up to root.
fn find_config_file() -> Option<PathBuf> {
    let mut dir = std::env::current_dir().ok()?;
    loop {
        let candidate = dir.join(CONFIG_FILENAME);
        if candidate.is_file() {
            return Some(candidate);
        }
        if !dir.pop() {
            return None;
        }
    }
}

/// Get the minimum score threshold from config, if set.
pub fn get_min_score_threshold(config: &Option<Config>) -> Option<f64> {
    config.as_ref().and_then(|c| c.thresholds.min_score)
}

/// Get the list of ignored rules from config, if set.
pub fn get_ignored_rules(config: &Option<Config>) -> Vec<String> {
    config
        .as_ref()
        .and_then(|c| c.rules.ignore.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn test_parse_config() {
        let toml_str = r#"
[audit]
level = "aaa"
timeout = 60
concurrency = 5

[output]
format = "pdf"
path = "reports/"

[modules]
performance = true
seo = true
security = true
mobile = true

[rules]
ignore = ["1.4.3"]

[thresholds]
min_score = 70

# [budgets]
# max_lcp_ms = 2500
# max_fcp_ms = 1800
# max_cls = 0.1
# max_tbt_ms = 200
# max_js_kb = 400
# max_css_kb = 100
# max_total_kb = 1500
# max_blocking_scripts = 0
# max_third_party_kb = 200
# max_request_count = 80
"#;

        let config: Config = toml::from_str(toml_str).unwrap();
        assert_eq!(config.audit.level.as_deref(), Some("aaa"));
        assert_eq!(config.audit.timeout, Some(60));
        assert_eq!(config.audit.concurrency, Some(5));
        assert_eq!(config.output.format.as_deref(), Some("pdf"));
        assert_eq!(config.output.path.as_deref(), Some("reports/"));
        assert!(config.modules.performance.unwrap());
        assert_eq!(config.rules.ignore.as_ref().unwrap().len(), 1);
        assert_eq!(config.thresholds.min_score, Some(70.0));
        // VerdictConfig defaults
        assert!(config.verdict.fail_on_legal_flags.is_none());
    }

    #[test]
    fn test_interactive_config_overrides_cli_default() {
        let config: Config = toml::from_str(
            r#"
[interactive]
mode = "off"
"#,
        )
        .unwrap();
        let mut args = Args::parse_from(["auditmysite", "https://example.com"]);

        config.apply_to_args_with_sources(&mut args, false);

        assert_eq!(args.interactive, InteractiveMode::Off);
    }

    /// `[audit] accept_language` fills the browser languages, `--accept-language`
    /// beats it (#1110).
    #[test]
    fn accept_language_config_is_a_default_the_flag_beats() {
        let config: Config = toml::from_str("[audit]\naccept_language = \"de-DE,de\"\n").unwrap();
        let mut from_file = Args::parse_from(["auditmysite", "https://example.com"]);
        config.apply_to_args(&mut from_file);
        assert_eq!(from_file.effective_accept_language(), "de-DE,de");

        let mut flagged = Args::parse_from([
            "auditmysite",
            "https://example.com",
            "--accept-language",
            "fr-FR,fr",
        ]);
        config.apply_to_args(&mut flagged);
        assert_eq!(flagged.effective_accept_language(), "fr-FR,fr");
    }

    #[test]
    fn test_explicit_interactive_cli_beats_config() {
        let config: Config = toml::from_str(
            r#"
[interactive]
mode = "off"
"#,
        )
        .unwrap();
        let mut args = Args::parse_from([
            "auditmysite",
            "https://example.com",
            "--interactive",
            "full",
        ]);

        config.apply_to_args_with_sources(&mut args, true);

        assert_eq!(args.interactive, InteractiveMode::Full);
    }

    /// The arguments of a command line after `toml` was applied.
    fn applied(toml: &str, flags: &[&str]) -> Args {
        use clap::{CommandFactory, FromArgMatches};
        let argv = ["auditmysite", "https://example.com"].iter().chain(flags);
        let matches = Args::command().try_get_matches_from(argv).unwrap();
        let mut args = Args::from_arg_matches(&matches).unwrap();
        Config::parse(toml)
            .unwrap()
            .apply_to_parsed_args(&mut args, &matches);
        args
    }

    /// For every key with a flag: the flag wins over the file, also when it
    /// states the default, and the file wins over the default.
    #[test]
    fn an_explicit_flag_beats_the_file_and_the_file_the_default() {
        let level = "[audit]\nlevel = \"a\"\n";
        assert_eq!(applied(level, &[]).level, WcagLevel::A);
        assert_eq!(applied(level, &["--level", "aa"]).level, WcagLevel::AA);
        assert_eq!(applied(level, &["-l", "aaa"]).level, WcagLevel::AAA);

        let interactive = "[interactive]\nmode = \"off\"\n";
        assert_eq!(applied(interactive, &[]).interactive, InteractiveMode::Off);
        let args = applied(interactive, &["--interactive", "full"]);
        assert_eq!(args.interactive, InteractiveMode::Full);

        let limits = "[audit]\ntimeout = 60\nconcurrency = 5\n";
        let args = applied(limits, &[]);
        assert_eq!((args.timeout, args.concurrency), (Some(60), Some(5)));
        let args = applied(limits, &["-t", "30", "-c", "3"]);
        assert_eq!((args.timeout, args.concurrency), (Some(30), Some(3)));

        let path = "[output]\npath = \"file.json\"\n";
        assert_eq!(applied(path, &[]).output, Some("file.json".into()));
        assert_eq!(
            applied(path, &["-o", "flag.pdf"]).output,
            Some("flag.pdf".into())
        );
    }

    /// `-o report.json` asks for JSON; a `format` in the file must not write
    /// a PDF into it.
    #[test]
    fn the_output_extension_beats_the_format_of_the_file() {
        let toml = "[output]\nformat = \"pdf\"\n";
        let format = |flags: &[&str]| applied(toml, flags).effective_format();
        assert_eq!(format(&[]), OutputFormat::Pdf);
        assert_eq!(format(&["-f", "table"]), OutputFormat::Table);
        assert_eq!(format(&["-o", "report.json"]), OutputFormat::Json);
        assert_eq!(format(&["-o", "report.sarif"]), OutputFormat::Sarif);
        // An extension that names no format leaves the choice to the file.
        assert_eq!(format(&["-o", "report.out"]), OutputFormat::Pdf);
        // Both in the file: `format` decides, as `-f` next to `-o` does.
        let both = "[output]\nformat = \"json\"\npath = \"report.pdf\"\n";
        assert_eq!(applied(both, &[]).effective_format(), OutputFormat::Json);
    }

    #[test]
    fn the_file_switches_modules_off_and_a_module_flag_wins() {
        use ModuleChoice::*;
        let off = "[modules]\nperformance = false\n";
        let args = applied(off, &[]);
        assert!(!args.module_enabled(Performance));
        for module in [Seo, Security, Mobile, HtmlConform, Stack] {
            assert!(args.module_enabled(module), "{module:?}");
        }
        assert!(applied(off, &["--full"]).module_enabled(Performance));
        assert!(applied(off, &["--modules", "performance"]).module_enabled(Performance));

        // `true` selects, as before; it adds nothing to an explicit list.
        let on = "[modules]\nseo = true\nmobile = false\n";
        assert_eq!(applied(on, &[]).modules, [Seo]);
        assert_eq!(applied(on, &["--modules", "a11y"]).modules, [A11y]);
        assert!(applied("[modules]\n", &[]).modules.is_empty());
    }

    /// A gate threshold of the wrong type, a misspelt key or section and an
    /// invalid value are errors, not a run without the gate.
    #[test]
    fn an_unusable_config_is_an_error() {
        for (toml, names) in [
            ("[verdict]\nfail_below_score = \"90\"\n", "fail_below_score"),
            ("[verdict]\nfail_below_scroe = 90\n", "fail_below_scroe"),
            ("[verdicts]\nfail_below_score = 90\n", "verdicts"),
            ("[budgets]\nmax_lcp = 2500\n", "max_lcp"),
            ("[audit]\nlevel = \"aaaa\"\n", "[audit] level"),
            ("[output]\nformat = \"html\"\n", "[output] format"),
            ("[interactive]\nmode = \"on\"\n", "[interactive] mode"),
        ] {
            let error = Config::parse(toml).expect_err(toml);
            assert!(error.contains(names), "{toml}: {error}");
        }
    }

    /// The section is `[budgets]`; `[budget]`, as the docs called it, works too.
    #[test]
    fn both_budget_section_names_are_read() {
        for section in ["budgets", "budget"] {
            let config = Config::parse(&format!("[{section}]\nmax_lcp_ms = 2500.0\n")).unwrap();
            assert_eq!(config.budgets.max_lcp_ms, Some(2500.0), "{section}");
        }
    }

    #[test]
    fn test_empty_config() {
        let config: Config = toml::from_str("").unwrap();
        assert!(config.audit.level.is_none());
        assert!(config.modules.performance.is_none());
    }

    #[test]
    fn test_partial_config() {
        let toml_str = r#"
[modules]
seo = true
"#;
        let config: Config = toml::from_str(toml_str).unwrap();
        assert!(config.modules.seo.unwrap());
        assert!(config.modules.performance.is_none());
    }

    /// A `[verdict]` threshold reaches the decision profile.
    #[test]
    fn verdict_config_threshold_reaches_the_decision_profile() {
        assert_eq!(
            VerdictConfig {
                fail_below_score: Some(60),
                ..Default::default()
            }
            .profile()
            .fail_below_score,
            Some(60)
        );
    }
}
