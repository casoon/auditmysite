//! Ground-truth corpus format for detection-accuracy fixtures (#553).
//!
//! Format:
//! - `tests/fixtures/detection_corpus/<case>.html` — a self-contained,
//!   real-world pattern (may and should combine 2-3 issues the way real
//!   pages do, not one isolated element).
//! - `tests/fixtures/detection_corpus/<case>.expected.json` — ground truth
//!   for that page: `{ "case": "...", "expectations": [{ "rule_id": "...",
//!   "selector": "...", "verdict": "violation" | "pass" | "needs_review" }] }`.
//!   `verdict` mirrors the tool's own three-way outcome, so the corpus can
//!   catch both false negatives and a false "confirmed violation" on a
//!   genuinely ambiguous case.
//! - `tests/fixtures/detection_corpus/structurally_deferred.json` — a flat
//!   list of `{ "rule_id": "...", "reason": "..." }` for rules that can't be
//!   exercised in a static HTML page at all (timing/session-based rules,
//!   rules needing real audio/video playback) — documented explicitly
//!   instead of silently missing from the completeness check (#554).
//!
//! The WCAG corpus of this host is the shared corpus of barrierlab (`a11y-corpus`, the
//! cases whose rule ids come from `a11y-rules`, #1286) plus what stays here: cases with
//! auditmysite's own rule ids or configuration, and, for a shared case, an overlay file
//! `<case>.expected.json` without a page that adds the host-specific expectations.
//! [`load_corpus_dir`] merges both for [`detection_corpus_dir`]; [`fixture_html`] and
//! [`case_html`] find the page in either place.
//!
//! The corpus directory starts empty; population is #556's job. Loaders
//! here tolerate a missing directory/file (empty result) rather than
//! erroring, so #554's completeness check can run meaningfully before any
//! fixture exists.

use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Violation,
    Pass,
    NeedsReview,
    /// Kein Befund welcher Art auch immer, auch kein Prüfhinweis und kein
    /// `UNTESTED`. Für Regeln, die nur `REVIEW` melden: Bei ihnen kann
    /// `pass` gar nicht scheitern, weil es nur Verstöße zählt.
    Absent,
    /// The page contains nothing the rule applies to: the rule must still
    /// run, and must report nothing. Distinct from `pass`, where applicable
    /// content exists and conforms (#783).
    NotApplicable,
    /// The page provokes a technical failure of the rule's method: the rule
    /// must be recorded as not run, and must neither pass nor report (#783).
    Errored,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Expectation {
    pub rule_id: String,
    #[serde(default)]
    pub selector: Option<String>,
    pub verdict: Verdict,
    /// Optional, `violation` only: the exact number of violations this rule
    /// (and selector, if given) must produce — one per offending element, so
    /// a rule reported twice for the same element shows up as a mismatch.
    #[serde(default)]
    pub occurrences: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExpectedCase {
    pub case: String,
    #[serde(default)]
    pub source_file: Option<PathBuf>,
    #[serde(default)]
    pub expectations: Vec<Expectation>,
    /// Security-domain corpus only (#558): HTTP response headers the
    /// fixture server should return for this case. Empty/absent for the
    /// HTML-based WCAG corpus, which has no equivalent concept.
    #[serde(default)]
    pub response_headers: std::collections::BTreeMap<String, String>,
    /// Optional: the expected `screen_reader.bfsg_compliance.verdict`
    /// (`"no_violations_found"` / `"violations_found"`), e.g. to pin that an audit
    /// exclusion also reaches the screen-reader layer (#703).
    #[serde(default)]
    pub screen_reader_bfsg_verdict: Option<String>,
    /// The page of a case that comes from the shared corpus.
    #[serde(skip)]
    pub shared_html: Option<&'static str>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeferredRule {
    pub rule_id: String,
    pub reason: String,
}

pub fn detection_corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("detection_corpus")
}

/// Same format, separate namespace for the non-WCAG detection corpus (#558):
/// `tests/fixtures/detection_corpus_nonwcag/<domain>/`, one subdirectory per
/// enumerable non-WCAG check family (`security`, `vulnerable_libs`,
/// `schema_rules`, ...). Kept apart from `detection_corpus_dir()` rather than
/// merged into one flat directory — `rule_id` values across domains aren't
/// from the same namespace (a security check id and a WCAG axe_id could
/// collide by coincidence) and the completeness check needs to diff each
/// domain against its own separate canonical inventory.
pub fn nonwcag_detection_corpus_dir(domain: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("detection_corpus_nonwcag")
        .join(domain)
}

/// Parse one `<case>.expected.json` file's contents.
pub fn parse_case(json: &str) -> Result<ExpectedCase, serde_json::Error> {
    serde_json::from_str(json)
}

/// Load every `*.expected.json` directly inside `dir`, tagging each with
/// the path it was loaded from. Returns an empty list if `dir` doesn't
/// exist yet — the corpus starts empty (#556 populates it incrementally).
pub fn load_corpus_dir(dir: &Path) -> Vec<ExpectedCase> {
    let local = load_local_dir(dir);
    if dir != detection_corpus_dir() {
        return local;
    }
    // The WCAG corpus: the shared cases, each with the host-specific
    // expectations of its overlay file, and the cases only this host has.
    let mut cases: Vec<ExpectedCase> = shared_cases();
    for overlay in local {
        match cases.iter_mut().find(|c| c.case == overlay.case) {
            Some(shared) => {
                shared.expectations.extend(overlay.expectations);
                shared.source_file = overlay.source_file;
                if overlay.screen_reader_bfsg_verdict.is_some() {
                    shared.screen_reader_bfsg_verdict = overlay.screen_reader_bfsg_verdict;
                }
                shared.response_headers.extend(overlay.response_headers);
            }
            None => cases.push(overlay),
        }
    }
    cases
}

fn load_local_dir(dir: &Path) -> Vec<ExpectedCase> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.ends_with(".expected.json"))
                .unwrap_or(false)
        })
        .map(|path| {
            let content = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
            let mut case = parse_case(&content)
                .unwrap_or_else(|e| panic!("invalid expected.json at {}: {e}", path.display()));
            case.source_file = Some(path);
            case
        })
        .collect()
}

/// The revision of barrierlab the shared corpus is pinned to (`Cargo.toml`).
pub const SHARED_CORPUS_REV: &str = "4ce809d208617ed1c3409babf62f0b63a90339d2";

/// The cases of the shared corpus (`a11y-corpus`), as this host reads them.
/// `requires` is not evaluated: this host serves every capability.
pub fn shared_cases() -> Vec<ExpectedCase> {
    a11y_corpus::cases()
        .into_iter()
        .map(|case| ExpectedCase {
            case: case.name,
            source_file: None,
            expectations: case
                .expectations
                .into_iter()
                .map(|e| Expectation {
                    rule_id: e.rule_id,
                    selector: e.selector,
                    verdict: match e.verdict {
                        a11y_corpus::Verdict::Violation => Verdict::Violation,
                        a11y_corpus::Verdict::Pass => Verdict::Pass,
                        a11y_corpus::Verdict::NeedsReview => Verdict::NeedsReview,
                        a11y_corpus::Verdict::Absent => Verdict::Absent,
                        a11y_corpus::Verdict::NotApplicable => Verdict::NotApplicable,
                        a11y_corpus::Verdict::Errored => Verdict::Errored,
                    },
                    occurrences: e.occurrences,
                })
                .collect(),
            response_headers: Default::default(),
            screen_reader_bfsg_verdict: None,
            shared_html: Some(case.html),
        })
        .collect()
}

/// The page of a case of the WCAG corpus: the shared one, else the file next
/// to the case's `expected.json`. `None` for a case without a page (the
/// security corpus is a set of response headers).
pub fn case_html(case: &ExpectedCase) -> Option<String> {
    if let Some(html) = case.shared_html {
        return Some(html.to_string());
    }
    let source = case.source_file.as_deref()?;
    let name = source.file_name()?.to_string_lossy();
    std::fs::read_to_string(source.with_file_name(name.replace(".expected.json", ".html"))).ok()
}

/// The page `<name>.html` of the WCAG corpus: a page that stays in this
/// repository, else the shared one.
pub fn fixture_html(name: &str) -> String {
    let local = detection_corpus_dir().join(format!("{name}.html"));
    if let Ok(html) = std::fs::read_to_string(&local) {
        return html;
    }
    a11y_corpus::cases()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no corpus page `{name}`, neither here nor in a11y-corpus"))
        .html
        .to_string()
}

/// Load `structurally_deferred.json` from `dir`, or an empty list if it
/// doesn't exist yet.
pub fn load_structurally_deferred(dir: &Path) -> Vec<DeferredRule> {
    let path = dir.join("structurally_deferred.json");
    let Ok(content) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str(&content).unwrap_or_else(|e| {
        panic!(
            "invalid structurally_deferred.json at {}: {e}",
            path.display()
        )
    })
}
