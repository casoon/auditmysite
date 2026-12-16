# AuditMySite - Project Instructions

## Project Overview
WCAG 2.2 AA accessibility checker written in Rust. Audits web pages using Chrome DevTools Protocol (CDP) and the browser's native Accessibility Tree. Supports single URL, sitemap batch, and URL file batch modes.

## Tracking
GitHub issues are the only tracker for this repository: open work, bugs and decisions live in issues. There is no local plan folder; do not create one or point to plan files in code, docs or comments (use the issue number).

## Architecture
- **Language:** Rust (async with tokio)
- **Browser:** Chrome/Chromium via `chromiumoxide` (CDP)
- **CLI:** `clap` with derive macros
- **PDF:** `renderreport` (Typst-based, `pdf` feature, on by default) — source repo at `../renderreport`, consumed as a pinned crates.io version
- **Config:** Optional `auditmysite.toml` files

## Boundary to barrierlab (MANDATORY — agreed 2026-09-26)
Shared libraries live in the monorepo `../barrierlab` and come in as crates.io versions.
Before every change, clarify which side the code belongs to:
- **Source is barrierlab — never patch, copy or work around it here:** the `SHARED_RULES`
  (`src/wcag/shared.rs` → `a11y-rules`), `accname`, `a11y-dom`, `a11y-report`, tree/snapshot/diff/
  linearization/announcement structure (`a11y-perception`), bot classification in robots.txt
  (`web-checks`), `html-conform`. Workflow: change in barrierlab → release → bump the version here.
- **Already upstream (`web-checks`) — never patch, copy or work around it here:** structured-data
  parsing and rule tables (`src/seo/schema_rules.rs` re-exports them), meta lengths, OpenGraph/
  Twitter presence and value checks, robots grammar, third-party providers. Only wording, severity
  and the browser collection stay here. Classification of every `src/seo` function:
  `docs/reference/seo-web-checks-classification.md` (#1120).
- **Move candidates — migrate first, then develop further:** the render-blocking predicate
  (synchronous `<head>` script; written in `performance`, `seo/page_health` and astro-post-audit).
  Until the move, only bug fixes here; document the duplication with astro-post-audit case by case.
  Hreflang validity and JSON-LD validity in `seo/page_health` already come from `web-checks` (#1120).
- **WCAG rules move to barrierlab (decision 2026-09-30, takes precedence over feature work here):**
  all browser-free rules in `src/wcag/rules` go to `a11y-rules`; auditmysite then consumes them via
  `SHARED_RULES`. Order and packages are in the umbrella issue casoon/barrierlab#13 — first
  B0 (#690, delete duplicates), then per package barrierlab port → release → adoption here
  (#691–#697, each "blocked by" the barrierlab side). Until the move, only bug fixes on these
  rules, and every fix goes into the barrierlab issue of its package as a test case. Rules
  involving style/geometry follow after the rendering layer (barrierlab#21 → #698).
- **Stays here:** WCAG rules that need a running browser (interaction, frames, paste, focus
  measurement), the manual check hints, journeys, CDP capture, scoring/taxonomy, PDF, CLI,
  report texts (incl. `screen_reader/announcer.rs`).
- **Two text sources, one rule each (#1119):** `locales/{de,en}/rules.ftl` holds the auditmysite
  report texts (title, impacts, explanations of a rule); `Meta.help`/`help_de` of `a11y-rules` is
  the short rule hint for barrierlab's own surfaces and is not read here. The feature `de` of
  `a11y-rules` stays on nonetheless: it also compiles the German *finding* messages, which
  `wcag::shared::run_shared_rules` collects for the PDF (`localized_texts`); without it a German
  report would show English finding texts. Criterion and level of a shared rule come from
  `a11y_rules::primary_wcag_of` / `wcag_level_of` (`wcag::shared::criterion_of`, `level_of`); no
  criterion or level of a shared rule is written here, and `SHARED_RULES` keeps id, name and
  `help_url` only. A rule without a primary criterion is a best practice and is reported without
  one; `tests/rule_metadata_source.rs` fails when the taxonomy drifts from `a11y-rules`
  (`docs/reference/shared-rule-criteria.md`).
- **Development loop:** for simultaneous work on both sides, use `[patch.crates-io]` with
  `path = "../barrierlab/crates/<crate>"` in `.cargo/config.toml` (gitignored). Never commit
  while the patch is active — `Cargo.lock` included; commit only against the published version.
- The journey rework is finished; the open blind comparison against real screen readers is tracked
  in the barrierlab repository.

## Key CLI Modes
- Single: `auditmysite <URL>` (default: table on stdout, English, no file written, no prompt; `-o report.json` / `-f pdf -o report.pdf` write a report)
- Sitemap: `auditmysite --sitemap <SITEMAP_URL>` (batch from XML sitemap)
- Findings baseline: `--write-baseline <FILE>` records the finding ids of a run, `--baseline <FILE>` makes findings with a recorded id `known` (no effect on verdict/exit code, per URL in a batch; scores and findings unchanged; digest in `decision.profile.baseline_digest`; malformed or other-scheme file exits 3; #930). Finding ids derive from the rule id alone: `FINDING_ID_SCHEME` in `src/audit/baseline.rs` must be raised with any change of that derivation, a rule rename is a changelog entry (docs/OUTPUT_CONTRACT.md "Finding id stability")
- Compare: `auditmysite compare <OLD.json> <NEW.json> [--format table|json|pdf] [-o FILE]` (offline, #1235): score movement, findings resolved/new/unchanged by stable finding id (same `FINDING_ID_SCHEME` check as the baseline, exit 3), verdict change; exit 0, or 2 when the new run has new findings or lost score. Logic in `src/compare/` (imports neither `cli` nor `output`), text view in `output::compare`, schema `docs/json-compare.schema.json`
- Profile: `auditmysite profile <URL> [--sitemap URL] [--sample N] [--format table|json|pdf] [-o FILE]` (#1291): describes a site, no score/verdict/findings. Size from the sitemap alone (`web_checks::site_structure`), tooling/content/media from a browser sample spread across the path sections (`web_checks::tech`). Logic in `src/profile/` (imports neither `cli` nor `output`), text view in `output::profile`, schema `docs/json-profile.schema.json`
- URL file: `auditmysite --url-file <FILE>` (batch from text file)
- Full audit: `--full` (every module — the default; see Modules below)
- Browser: `auditmysite browser {detect|install|ensure|remove|path}`, `auditmysite doctor`
- Maintainer tooling lives in the separate binary `auditmysite-dev` (feature `dev-tools`, not installed by `cargo install`, #912): `cargo run --features dev-tools --bin auditmysite-dev -- <command>`. It accepts everything `auditmysite` does plus `plan`, `replay`, `report-lint`, `accname-diff`, `--debug-typ` and `--export-snapshot`; none of these exist in `auditmysite` itself.
- Report lint (dev binary): `auditmysite-dev report-lint <JSON_FILE> [--fail-on low|medium|high|critical]` (#507, deterministic checks, no network/Chrome; default fail-on: high; exit code 3 if breached)
- accname differential (dev binary): `auditmysite-dev accname-diff <URL>... [--url-file FILE] [--output FILE] [--max-samples N]` (more than one URL → corpus aggregate; `text_transform` as its own class via computed style; own `accname::name_rendered` with `display`/`visibility` from DOMSnapshot against Chrome's native AX tree; measures, does not judge — exit code always 0; see `docs/accname-differential.md`)
- Privacy: `--privacy-check` (opt-in, not part of `--full`): first-visit findings in `detail.modules.privacy` (#871; technical findings with confidence class, no verdict; see `docs/privacy-findings.md`)
- Experimental indicators: `--experimental <name>[,<name>]` (`ux`, `journey`, `ai-visibility`, `content-visibility`, `source-quality`, `commerce`; #916): unvalidated heuristics, off by default and in no `--full` run; JSON `pages[].experimental`, terminal table, never the PDF. The audit assembly moves their results into `AuditReport.experimental`
- Modules: `--modules a11y,performance,seo,security,mobile,html-conform,stack` (default: all; `--full` is the explicit spelling of the default; the old per-module flags such as `--performance`, `--seo`, `--stack` are gone)
- Report language: `--lang {en|de}` (default `en`; applies to PDF and table text, JSON stays English)
- Output formats: `--format {json|table|pdf|ai|summary|sarif}`; without `-f` the format follows the extension of `-o`, without `-o` and `-f` a table is printed and nothing is written (`-f json` etc. print to stdout; `-f pdf` alone writes `./<domain>-<date>-single-report.pdf` (`-quick`, `-executive`, `-technical` for other levels))

## Report Intent
- **Single URL audit** is intentionally detailed and page-specific.
- Use it when one concrete page should be reviewed deeply, with findings, explanations, module detail, and implementation guidance for that page.
- **Sitemap / batch audit** is intentionally aggregated and domain-wide.
- Use it when multiple URLs should be compared, averaged, and prioritized across the site.
- Batch reports must focus on cross-page information such as:
  - average scores
  - strongest / weakest URLs
  - recurring issues
  - URL ranking and compact URL matrices
  - distribution patterns across the scanned set
- Batch reports must **not** devolve into a stack of single-page reports. Per-URL detail should stay compressed unless a dedicated technical appendix is explicitly intended.

## Reports Directory
- **All manually generated test reports MUST be saved to `reports/`**
- Use `--output reports/<filename>` when running audits
- The `reports/` directory is gitignored (except `reports/README.md`)
- Naming convention: `<domain>-audit.<format>` (e.g., `casoon-audit.pdf`)
- Batch reports: `<domain>-batch-audit.<format>`

## Build & Test
```bash
cargo build --release          # Build optimized binary
cargo check                    # Fast compile check
cargo check --all-features     # MANDATORY before every push — what CI checks
cargo test                     # Run all tests
cargo test --lib               # Unit tests only
scripts/check-js.sh            # Lint + unit tests of the embedded JS (src/<module>/js/*.js); needs Node, skips locally without it
UPDATE_RULE_DOCS=1 cargo test --test rule_docs   # Regenerate site/src/data/rules/ (per-rule pages, help_url target, #929); a plain run fails on drift
cargo test --test taxonomy_catalogue   # Every emitted rule id has a taxonomy entry in src/taxonomy/rules.rs and vice versa (#918)
cargo test --test cli_surface_tests    # `auditmysite --help` lists no maintainer tooling (#912); add --features dev-tools for the dev-binary cases
```

**Run `cargo check --all-features` before every push.** Quick CI runs Clippy and the tests without
optional features, plus `cargo doc --all-features` with `-D warnings` and `scripts/check-js.sh`;
the full QA checks all features and Clippy before releases or manually.
The hooks are versioned under `.githooks/` (`git config core.hooksPath .githooks`);
`pre-push` blocks, among other things, an active barrierlab `[patch]`.

Common pitfall: new fields in `NormalizedReport` break struct initializers in
`src/audit/normalized/mod.rs` and `src/audit/summary.rs`. Always check both.
`PipelineConfig` is `#[non_exhaustive]` and built from `PipelineConfig::default()` (the default
CLI run) plus `with_*` setters or field assignment (#933), so a new field no longer breaks Studio
or the doc example in `src/lib.rs`: give it its value in `Default` and let `from_args_and_config`
set it from the arguments; the test `default_is_the_default_cli_run` fails if the two disagree
(both live in `src/cli/from_args.rs`, #934).

## Workflows (`.github/workflows/`)
- The repo is public: Quick CI runs on PRs and pushes to `main`; full QA runs via `workflow_call`
  before release builds on the tag SHA, or manually via `workflow_dispatch`, without publishing.
  Load the skill `ci-budget` before making changes; procedure and status check in `docs/guides/development.md`.
- Never install tools unpinned (no `cargo install … --git` without `--rev`, no tool without a
  version); pin actions by commit SHA with the tag as a comment. `release.yml` is generated by dist
  from `dist-workspace.toml` and never edited by hand (`dist generate`); the project's own release
  steps live in `release-gates.yml`, `publish-crate.yml` and `publish-image.yml`.
- Every new job gets `timeout-minutes`.
- Decisions (#894, #783): the detector mutation check stays a blocking gate of the tag run, there
  is no weekly run on `main`; the E2E job is not split and is revisited if it passes ~38 min (it
  runs 22–33 min against its 45 min limit). The tag run skips its full QA call only on proof of a
  green dispatch of every job on the same code; coverage is no QA job but `coverage.yml`, by hand.
  Details in `docs/guides/development.md` ("Which gates run when").

## Release & `cargo publish` (MANDATORY — #588)
A version published on crates.io can **never** be replaced, only yanked. And docs.rs builds each
version exactly once: what arrives broken there stays broken permanently. Therefore, in this order:

0. **Before the tag: reference run.** `cargo test --test reference_sites_test -- --ignored` audits
   the manually rated live sites from `tests/fixtures/reference_sites.json` and reports every one
   that leaves its band. It does not block automatically: live sites change, so first re-rate the
   site, then suspect the tool — but clarify every deviation before the tag.
   Plus the privacy reference run (#873): `python3 scripts/privacy-reference.py live` measures
   precision/recall of the findings against the hand-labeled pages in
   `tests/fixtures/privacy/reference_pages.json` (never adjust the labels to the tool; method in
   `docs/privacy-findings.md`). **Bands move along:** a PR that deliberately shifts the value of a
   reference site (false alarm fixed, rule moved, weighting changed) updates its band in
   `reference_sites.json` in the same PR, with the reason in `notes`. Otherwise only the run before
   the tag reports the long-fixed case as a deviation (1.8.0: bundesregierung.de and berlin.de,
   fixes of 04/05 Oct).
0b. **Human release smoke (#924).** Read one real report before the tag: one German and one
   English real site (`--full -f pdf`, both PDFs read in DE and EN: wording in the wrong language,
   scores against cards), one 5-URL batch (all five audited, none unexpectedly partial) and the
   terminal table for wording and thresholds. Procedure, commands and the release-PR checkboxes:
   "Human release smoke" in `docs/guides/development.md`.
1. **Dispatch the full QA on the release candidate and wait for green before pushing the tag:**
   `gh workflow run ci.yml --ref <candidate>` (since PR #956 a branch dispatch also runs the
   docs.rs sandbox build and the sixteen detector-mutation shards, #894). The E2E job (22–33 min)
   sets its wall time, the shards take about 22–28; a failure found here costs a branch push, on
   the tag a re-tag.
2. **Set and push the tag `vX.Y.Z` within 72 hours.** This starts `release.yml`: version check,
   the full QA proof, binaries, GitHub release. When step 1 passed every job on the same code
   (only CHANGELOG/README/CLAUDE.md differ), the job `Full QA proof (pre-tag dispatch)` links it
   and the tag run skips its full CI call; otherwise the full CI runs on the tag as before.
3. **Read the job `docs.rs Build (sandbox parity)`** on the dispatch that the proof links, or on
   the tag run when its full CI ran. It runs on tags and on
   `workflow_dispatch` (step 1 is the first run) and builds the
   docs in the real docs.rs sandbox image — its nightly, its memory and time limits, and on what
   `cargo package` would publish. Nothing else in CI answers this: the docs step in
   `check-all-features` builds on the runner, with stable and without a memory cap.
4. **Only then approve the job `Publish to crates.io`** (environment `crates-io`, required
   reviewer). It runs `cargo publish --locked` through crates.io Trusted Publishing; the crate
   accepts no other upload, so a local `cargo publish` is rejected.

The job is `continue-on-error` as long as the action is in beta — so it does not block, it
**informs**. If it is red, do not approve the publish job; clarify the cause first.

For scale: 1.5.1 needed 4.75 GB of 6.4 GB available RAM there. At that time docs.rs built with
`all-features = true`, which pulled in `ai-transparency` and raised the dependency graph from 454
to 565 crates. Since #915 the feature (c2pa, hickory-resolver) and the `[package.metadata.docs.rs]`
block are gone: docs.rs builds the default features, and `Cargo.lock` lists 615 packages instead
of 762. The sandbox memory use of the smaller graph has not been re-measured; the 1.5.1 margin
to the ceiling was real, but not large.

Locally before the tag, if `cargo-docs-rs` is installed: `cargo docs-rs` builds the way docs.rs
does (default features, no `[package.metadata.docs.rs]` override), but without sandbox and
without limits.

## Testing Against Live Sites
```bash
# Language: reports are English unless `--lang de` is given (default `en`).

# 1. Single page audit (all modules) — deep analysis of one specific page
./target/release/auditmysite https://example.com --full --format pdf --output reports/example-audit.pdf

# 2. Sample batch audit — the first 20 pages of the sitemap (first_n)
# The statement holds only for this successfully audited selection, not for the website:
# first_n is chosen by order, not by page type/template/language.
# Usable for a first assessment of template-wide problems; spread and
# worst cases are in summary.score_spread, the selection in summary.selection_profile.
./target/release/auditmysite --sitemap https://example.com/sitemap.xml --full --format pdf --output reports/example-sample-audit.pdf --max-pages 20

# 3. Full sitemap batch audit — all pages, domain-wide
./target/release/auditmysite --sitemap https://example.com/sitemap.xml --full --format pdf --output reports/example-batch-audit.pdf

# Quick CLI check (the default run: table on stdout, nothing written)
./target/release/auditmysite https://example.com
```

## Report Format Rules
- **Always use PDF format** (`--format pdf`, or `-o <name>.pdf`) when generating test reports
- There is no HTML export any more (formats: json, table, pdf, ai, summary, sarif)
- To review report wording as text, use `--debug-typ` — it exists only in the `auditmysite-dev` binary
- PDF reports use the `renderreport` Typst engine with full module detail sections

## Localization architecture (#406 — MANDATORY for new report-visible texts)
**JSON is canonically English, only the PDF is multilingual.** Rule:
- The **analysis/derive layer bakes canonical English** into the stored structs
  (`AuditReport`/`NormalizedReport` → JSON). Never bake the run language into analysis results
  — the JSON must stay English independent of language.
- The **PDF presentation layer derives localized texts at runtime** (`i18n.locale()`), via pure
  functions/`build_*_presentation`/`render_*`.
- **Pattern for message-baked structs:** the struct carries a canonical `kind` enum (+ raw values
  in a `#[serde(skip)]`/`skip_serializing_if` field); a pure `pub fn *_text(kind, .., en)` is the
  ONLY text source — the analysis calls it with `en=true`, the PDF builder with the run language.
  Examples: `source_quality`, `content_visibility`, `ai_visibility`, `journey`, `ux`,
  `seo/issues` (`collect_seo_issues`), `screen_reader`.
- **Rule texts live in Fluent, one message per rule id (#935):** `locales/{de,en}/rules.ftl`
  holds `rule-<id>` (`/` written as `-`) for every taxonomy rule: the value is the one title of the
  rule (finding, `fix_guidance[]`, PDF, table), `.user-impact` and `.technical-impact` are the
  catalogue texts. A rule that has an explanation entry under its own id carries its five
  explanation texts on the same message (`.description`, `.explanation-user-impact`,
  `.typical-cause`, `.recommendation`, `.technical-note`); a new explanation keyed by a rule id
  is never a separate `explanation-` message. Entries keyed by a WCAG criterion number or an axe
  id stay `explanation-<key>` messages. Which entry a rule id uses is the explicit table
  `RULE_ENTRIES` in `src/output/explanations.rs`; a rule without a row has no explanation, nothing
  is derived from its WCAG reference. Rust holds only keys, role, effort and code examples.
- **Detection language ≠ message language:** language-dependent DETECTION (e.g. stopword matching
  for generic link texts) follows the **page language**, not the output language. Pass both
  separately (see `screen_reader::analyze_reading_sequence(detect_locale, message_en)`).
- Guard test per localized module: EN output contains no German umlauts/ß.

## Architecture Documentation
Whenever a new module is added, renamed, or removed, update `docs/ARCHITECTURE.md` in the same commit. Also update the `Current State` version when bumping the version.

## Code Conventions
- Use `thiserror` for error types, `anyhow` for propagation
- WCAG rules go in `src/wcag/rules/` as individual files, register in `mod.rs`
- **Every active rule ID needs a contract** in `tests/fixtures/rule_contracts/` (format: README there) with positive, negative, N/A and error cases in the corpus, a variant matrix and targeted mutations; otherwise `cargo test --test rule_contract_gate` is red (#783). Write expectations from the standard, never from the run; `scripts/mutation-check.py --rule <id>` checks test strength. A mutation `target` is any file of this repo that carries the detection, including the embedded script (`src/<module>/js/*.js`) or data file (`advisories.json`), not only a `.rs` file.
- **One rule catalogue (#918):** the engine id a rule puts on its `Violation` is the key of its taxonomy entry in `src/taxonomy/rules.rs`; there is no second id and no fallback score. `cargo test --test taxonomy_catalogue` fails for a rule id without an entry and for an entry no rule reports.
- **Scripts that run in the audited page** live in `src/<module>/js/<name>.js` and are loaded with `include_str!` (values from Rust as `__NAME__` placeholders, never `format!`); `scripts/check-js.sh` lints and tests them. Rules and shape: "Embedded JavaScript" in `docs/guides/development.md`.
- Output formatters go in `src/output/`, support both single and batch reports
- Keep async operations in audit pipeline and browser modules
- Use `tracing` for structured logging (INFO, WARN, ERROR)
- **Dependency direction (target state, applies to new code from now on):** analysis modules
  (`seo`, `security`, `performance`, `ux`, …) and `wcag` import neither `cli` nor `output`;
  new shared types (level, status, report models) do not belong in `cli/args.rs` or in the
  orchestration `audit/pipeline`. Shared value types (`WcagLevel`, `InteractiveMode`,
  `ReportLevel`, `AnnexKind`, `ColorPolicy`) live in `src/model/`, which imports nothing else from the crate;
  `cli` only re-exports them (#934). `cli` is the entry layer: nothing outside `src/cli/` and
  `src/main.rs` names `crate::cli`; what a lower layer needs from the arguments it takes as its
  own type (`PipelineConfig`, `BatchConfig`, `output::terminal::TerminalOptions`), built in
  `src/cli/from_args.rs`. Do not add more backward edges — the rework proceeds step by step,
  not on the side in feature PRs. `cargo test --test architecture_test` enforces both: the
  `cli` rule and the `audit`/`output` rule are strict: no analysis module imports them (WP6, zero
  baseline). A module that needs the whole `AuditReport` lives under `audit/`.

## Current State (v2.4.0)
`CHANGELOG.md` follows Keep a Changelog (skill `keep-a-changelog`): every user-facing change gets
a short entry under `## [Unreleased]` in the same commit, `**Area:**` first, English; at a release
`[Unreleased]` becomes `## [x.y.z] - YYYY-MM-DD`. The detailed development log up to 2026-10-24
(finding, fix, verification) is `docs/reference/development-history.md`. Update the version
number above whenever `Cargo.toml`'s version bumps; no change history in this file.
