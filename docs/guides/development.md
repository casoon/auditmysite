---
title: "Development"
description: "Setup, pre-commit checks, debugging report content, release checks and the library API."
order: 11
---

## Setup

```bash
git clone https://github.com/casoon/auditmysite.git
cd auditmysite
cargo test
cargo build --release
./target/release/auditmysite https://example.com
```

## Pre-commit checks

This repository uses Git hooks with a fast local `pre-commit` gate and a full `pre-push` gate.

`pre-commit` runs:

- `nosecrets` on staged changes
- `rustfmt --check` on the staged `.rs` files
- `cargo clippy --lib --bins --all-features -- -D warnings`

`pre-push` runs:

- a guard that refuses the push while a local `[patch]` to `../barrierlab` is
  active in `.cargo/config.toml`, or `Cargo.lock` lists barrierlab crates without
  a crates.io source (not skippable via `SKIP_RUST_CHECKS`)
- `scripts/check-version-match.sh` for pushed `v*` tags
- `cargo clippy --all-targets --all-features -- -D warnings`
- `cargo test`

A push that only touches documentation (the path list of Quick CI in
`scripts/quick-ci-scope.sh`: `README.md`, `CHANGELOG.md`, `docs/`, `site/`) skips the last
two; the version check and the guards above still run. A new branch is compared with
`origin/main`.

Enable the repo hook path:

```bash
git config core.hooksPath .githooks
```

Install `nosecrets` as a real binary first:

```bash
npm install -g @casoon/nosecrets
# or
cargo install nosecrets-cli
```

Skip the Rust checks only when you intentionally need to bypass them:

```bash
SKIP_RUST_CHECKS=1 git commit -m "..."
```

The hook expects `nosecrets` to be available in `PATH`.

## Test tiers

| Tier | Command | Needs | Covers |
|---|---|---|---|
| Fast | `cargo test` | nothing | unit tests, schemas, mocked integration, CLI contract without a browser (`tests/cli_contract.rs`, `tests/report_lint_tests.rs`) |
| Browser | `cargo test --test <name> -- --ignored` | Chrome | `#[ignore = "needs Chrome"]` suites on local fixtures: integration, detection corpus, browser pool, capture, privacy first visit |
| Live | `cargo test --test reference_sites_test -- --ignored` | Chrome and network | manually rated live sites, run before a release (see `CLAUDE.md`, Release) |

The fast tier is what `quick-ci.yml` runs; the browser tier runs in full QA (`ci.yml`) and,
path-filtered, on pull requests (see [Repository CI](#repository-ci)). A new
test that needs Chrome carries `#[ignore = "needs Chrome"]`, a new test that also needs the
network says so in the reason, so the tiers stay separable by `--ignored` alone.

## Maintainer binary `auditmysite-dev`

Research and QA tooling is kept out of the `auditmysite` a user installs (#912). It lives in a
second binary, `auditmysite-dev`, behind the `dev-tools` cargo feature. `required-features` keeps
it out of `cargo install auditmysite`, which builds with the default features only.

```bash
cargo run --features dev-tools --bin auditmysite-dev -- --help
# or, once built
cargo build --features dev-tools          # → target/debug/auditmysite-dev
```

`auditmysite-dev` accepts everything `auditmysite` does and adds:

| Command / flag | Purpose |
| --- | --- |
| `report-lint <report.json> [--fail-on …] [--typst-source <file.typ>]` | Deterministic consistency checks on a JSON report, see [Reports](../reports/#report-lint) |
| `accname-diff <url>…` | Own accessible-name computation against Chrome's, see [accname differential](https://github.com/casoon/auditmysite/blob/main/docs/accname-differential.md) |
| `plan [url]` | Mode, scope, modules and output paths of an audit, without running it |
| `replay <snapshot\|dir\|url>` | Evaluate a stored snapshot again, without browser or network |
| `--debug-typ` | With `--format pdf`, also write the Typst source as a `.typ` sidecar |
| `--export-snapshot <path>` | Export AXTree snapshots and journey traces as YAML |

`report-lint` in CI: the command logic is a library function (`auditmysite::cli::report_lint`),
and `tests/report_lint_tests.rs` runs it on every PR inside the plain `cargo test` jobs, so no job
has to build the dev binary. To run it from a workflow or a script, build with the feature:
`cargo run --locked --features dev-tools --bin auditmysite-dev -- report-lint report.json`.

### Debugging report content (`--debug-typ`)

PDF reports are rendered through the `renderreport`/Typst engine. To review report
**completeness and wording** without opening the binary PDF, use `--debug-typ` together with
`--format pdf`. It writes the intermediate Typst source as a `.typ` sidecar next to the PDF, for
both single and batch reports:

```bash
# Single report → reports/example-audit.pdf + reports/example-audit.typ
cargo run --features dev-tools --bin auditmysite-dev -- https://example.com --full \
  --format pdf --output reports/example-audit.pdf --debug-typ

# Batch report → reports/example-batch.pdf + reports/example-batch.typ
cargo run --features dev-tools --bin auditmysite-dev -- \
  --sitemap https://example.com/sitemap.xml --full \
  --format pdf --output reports/example-batch.pdf --debug-typ
```

The `.typ` file is plain text and diff-friendly — useful for checking which audits
land in the report and reviewing the exact wording of every section.

## Repository CI

`quick-ci.yml` runs on pull requests targeting `main` and pushes to `main`.
Its single Ubuntu job, **Quick checks**, checks formatting, rustdoc with all features
(`-D warnings`), Clippy for all targets without optional features, the normal tests without optional features, and lint
plus unit tests for the embedded JavaScript (see below).
That test run includes mocked integration and security unit tests once; ignored
browser tests and feature-gated PDF tests stay in full QA. Test threads remain
serialized until parallel safety is demonstrated. The cache is shared between
Clippy and tests and keyed by OS, pinned toolchain and lockfile.

Prose and site changes still produce a successful check. Only `README.md`,
`CHANGELOG.md`, `LICENSE`, `docs/index.md`, `docs/{getting-started,guides,concepts,reference,img}/`
and `site/` skip Rust compilation. Root-level documentation contracts, schemas,
calibration data, Rust sources, fixtures and workflow changes run Rust checks.
The scope tests cover PR merge bases, multi-commit pushes and renames; unavailable
base history runs the checks. Superseded quick runs are cancelled.

`ci.yml` is the full QA workflow: production-feature tests (PDF) and all-feature rustdoc, PDF smoke,
browser integration, three WCAG corpus shards, dependency audit, unused-dependency
checks, and mocked tests. Detector mutations (sixteen
shards) and docs.rs sandbox parity run on `v*` tags and on `workflow_dispatch`
(any ref, #894), so a release candidate can be exercised before it is tagged. The
docs.rs job remains advisory (`continue-on-error`), as before; the mutation check
is a blocking gate. On a tag the job `Detector mutation coverage` first looks for a
successful dispatch of `ci.yml` whose mutation shards all passed and whose commit
differs from the tagged one only in `CHANGELOG.md`, `README.md` or `CLAUDE.md`
(`scripts/check-mutation-coverage.py`); then the shards are skipped in the tag run and
that dispatch is the gate. Otherwise, or on any error, they run in the tag run as before.
`release.yml` usually skips the whole call first (see [Which gates run when](#which-gates-run-when)).
All jobs have time limits and the QA token has read-only contents access. Full runs use distinct concurrency groups
per run and attempt, so dispatches and release calls cannot cancel or replace
one another.

#### Path-filtered browser and PDF suites on pull requests (#942)

One thin workflow calls `ci.yml` through `workflow_call` with its `suites` input,
so the steps exist once and Quick checks does not get slower:

| Workflow | Runs on PRs touching | Jobs of `ci.yml` |
|---|---|---|
| `pr-browser-qa.yml` | `src/wcag/**`, `src/a11y_journey/**`, `src/output/pdf/**`, `tests/fixtures/rule_contracts/**` | Browser Integration Tests (E2E), Detection corpus (WCAG) 1/3 to 3/3, PDF Smoke Tests |

It also runs when the workflow itself, `ci.yml` or `.github/actions/**`
changes. A PR that matches no path does not start it, so docs-only PRs
cost nothing extra and the always-present check stays **Quick checks**. These
checks are separate from it: if protection is ever enabled, do not make them
required, since a skipped workflow never reports. `suites` defaults to `all`,
which is what `release.yml` and a manual dispatch get, so tags and dispatches run
the same jobs as before. The rule-contract gate (`tests/rule_contract_gate.rs`)
needs no Chrome and already runs inside the `cargo test` of Quick checks; a change
under `rule_contracts/` additionally runs the corpus its contracts refer to.
Detector mutations and docs.rs parity stay tag/dispatch only; native
macOS/Windows smoke and audit stay in full runs only. A new push to the PR cancels the running
filtered jobs.

To validate a release candidate without publishing, select **CI → Run workflow**
and the candidate ref, or:

```bash
gh workflow run ci.yml --ref <candidate-branch-or-tag>
```

The selected ref must contain this workflow. A dispatch runs every job, including
docs.rs sandbox parity and the sixteen mutation shards (PR #956); a branch dispatch
needs no tag. Only a pushed `v*` tag starts `release.yml`. It requires both
version/milestone validation and a green full QA before any binary packaging: its own
call of `ci.yml` on the tagged commit, or the proof that a dispatch already passed it on
the same code (below).

`release.yml` is generated by [dist](https://opensource.axo.dev/cargo-dist/) from
`dist-workspace.toml` and never edited by hand: change the configuration and run
`dist generate` (its plan job fails when the file drifts). The parts of the release that
are this project's own live in workflows it calls: `release-gates.yml` (version and
milestone check, QA proof, full QA) before any build, `publish-crate.yml` (crates.io,
behind the `crates-io` environment) and `publish-image.yml` (GHCR) after the GitHub
release exists. `.github/build-setup.yml` makes every build job refuse an outdated
`Cargo.lock`, because dist builds without `--locked`.

Line coverage is no job of the full QA. It is a measurement, not a gate, and nothing
reads it (the Codecov upload fails without a `CODECOV_TOKEN` secret), while at 46
minutes it was the longest job of the 2.3.0 dispatch. It has its own workflow, started
by hand:

```bash
gh workflow run coverage.yml --ref <branch>
```

#### Which gates run when

| Run | Jobs | Wall time |
|---|---|---|
| Pre-tag dispatch `gh workflow run ci.yml --ref <candidate>` | every `ci.yml` job: check/test, all-features, PDF smoke, E2E, detection corpus 1–3/3, native smokes, audit, unused deps, mocked, docs.rs parity, mutation shards 1–16/16 | E2E (22–33 min) sets it; the shards take about 22–28 |
| Tag run, dispatch is proof | `verify-version`, `qa-proof` (finds the dispatch), `quality-gates` **skipped**, then build, release, publish, image | gate about 1 min, then the builds (Windows about 24 min) |
| Tag run, no proof | `verify-version`, `qa-proof` (`covered=false`), `quality-gates` = every `ci.yml` job except mutation shards already proven by an older green dispatch (`mutation-coverage`) | as before |

`qa-proof` (`scripts/check-mutation-coverage.py --full`) accepts a dispatch only when
all of these hold: the run of `ci.yml` was a `workflow_dispatch` and succeeded; every
job in it concluded `success` (the tag-only `Detector mutation coverage` aside), so a
docs.rs failure under `continue-on-error` is no proof; all mutation shards ran once; it
started within the last 72 hours (dependency advisories and the runner's Chrome move on);
and its commit differs from the tag only in `CHANGELOG.md`, `README.md` or `CLAUDE.md`.
Since `ci.yml` and `release.yml` are not among those files, the dispatch ran the same
jobs the tag would. Any error means no proof and the full call runs. `build` requires a
green `quality-gates`, or its skip together with `covered == 'true'`; the jobs after it
require their direct predecessor green. `scripts/v2-readiness.json` retains exactly U01–U26; additional
open milestone issues and #792 also block 2.x, including prereleases. API errors
fail closed. No prerelease publishing policy is added by this CI split.

### Required checks and runtime evidence

At the 2026-11-02 migration, `main` has no branch protection or rulesets, so there
are no required checks to migrate. If an administrator enables protection, require
**Quick checks**, rather than the old full-QA job names on PRs. Full QA is mandatory
through the release dependency graph. Existing open PRs use their current workflow
until updated with this change.

Ordinary Rust changes run one Ubuntu job instead of 12 active full-QA jobs
(including the three WCAG shards); prose changes run only checkout and the cheap
scope/readiness regressions. Runner-minute savings require comparable completed
runs and depend on cache warmth; job-count reduction is not a measured speedup.
The 2026-11-02 baseline run
[41402930877](https://github.com/casoon/auditmysite/actions/runs/41402930877)
used 8,355 aggregate job-seconds (about 139.3 runner-minutes, or 145 after
rounding each job up to a minute). This is an observed baseline, not a forecast
for the new job.

Full browser QA currently runs on Linux x86_64. Native macOS ARM64, Linux ARM64
and Windows x86_64/Edge runtime gates remain required 2.0 work in #856; the Linux
ARM64 release build does not satisfy them. Browser selection, bootstrap,
UA and isolation work remains in #854, #855 and #787. This split changes CI
execution, not browser behavior.

## Embedded JavaScript (`src/**/js/*.js`)

Scripts that run in the audited page live next to the Rust that sends them, in a
`js/` directory beside the module file, and are loaded with `include_str!`:

```rust
const DETECT_JS: &str = include_str!("js/detect.js"); // src/tech_stack/js/detect.js
```

- **Where:** `src/<module>/js/<name>.js`, relative to the `.rs` file that includes
  it (`src/wcag/rules/display_modes.rs` uses `src/wcag/rules/js/`). Name the file after
  what the script does, not after the Rust constant.
- **Shape:** the file is exactly what Chrome receives: an expression or IIFE for
  `Runtime.evaluate`, a bare `function (...) { ... }` for `callFunctionOn`, or a
  body with top-level `return` that Rust wraps in `(function () { ... })()` after
  the shared helpers (`src/accessibility/js/helpers_*.js`).
- **Values from Rust:** never `format!` (the file would need `{{ }}`). Write a
  placeholder `__NAME__` where the value goes and fill it with
  `include_str!(..).replace("__NAME__", &value)`, ideally in a small
  `*_script(..)` function with a unit test that the placeholder is gone and the
  value is where it belongs. Existing markers `/*CSS_SELECTOR*/` and
  `/*MAX_FINDINGS*/` work the same way. Values that come from the audited site
  (selectors, URLs) go in as JSON (`serde_json::to_string`).
- **Left inline** on purpose: one-line expressions (`document.readyState`,
  `window.scrollTo(0,0)`, ...) and scripts the Rust code assembles from
  parts at run time.

### Lint and unit tests

```bash
scripts/check-js.sh
```

It installs the pinned tools from `scripts/js/package-lock.json` on first use
(ESLint 10, `@eslint/js`, `globals`), lints every `src/**/js/*.js` with
`scripts/js/eslint.config.mjs`, then runs `node --test` on `scripts/js/test/`:

- `placeholders.test.mjs` checks that the `__NAME__` placeholders in the scripts and
  the ones the Rust code replaces are the same set,
- `scripts.test.mjs` runs the scripts that need no layout engine against stubs
  (`performance` entries, the exclusion scripts, the shared cap helpers).

Without Node (20.19+, 22.13+ or 24+) the script prints `check-js: SKIPPED` and exits 0 locally;
with `CI` set it fails instead. Quick checks runs it as a step of its existing job
(Node 22 via the already pinned `actions/setup-node`), about two seconds including
the install. It is not part of the pre-commit hook.

ESLint is configured with `recommended`; findings in the first extraction that would need
a behaviour change are switched off per file in the config, with the reason.

## Release checks

Run the local release gate with:

```bash
./scripts/release-check.sh
```

It validates:
- `cargo test`
- ignored browser integration tests
- builds with and without PDF
- current `--help` output
- JSON contract tests
- installer/release artifact consistency
- stale docs references

### Release freeze

Once the release branch exists, only blockers go into it: a bug that makes the release
wrong or a failing gate. Everything else waits for the tag. Every merge after the first
dispatch means merging `main` in, a push through the pre-push hook and a new full dispatch
(about 40 minutes), and a release PR that is prepared too early goes stale (2.4.0 was
prepared on 4 December and replaced by 2.5.0 on 16 December, #1360). The barrierlab
versions are fixed before the branch is cut: a fix that needs a barrierlab release lands
and is released there first, then the bump goes in as the last change before the branch.

### Order before a release tag

1. `./scripts/release-check.sh` (above).
2. The reference runs: `cargo test --test reference_sites_test -- --ignored` and
   `python3 scripts/privacy-reference.py live` (details in `CLAUDE.md`, release step 0).
   `scripts/release-smoke.sh --dispatch` starts the dispatch of step 4 first, then runs
   these two and the commands of the human smoke (step 3) into `reports/release-smoke/`
   while GitHub works; it reads nothing, the reports are still read by a person.
   A page outside its band is audited a second time: back in the band it is listed as
   unstable with the rule ids that differ between the runs (add `-- --nocapture` to see that
   list when nothing failed), outside in both runs it is a deviation (#1110).
3. The [human release smoke](#human-release-smoke) below.
4. **Dispatch the full QA on the release candidate** and wait for it to finish green:

   ```bash
   gh workflow run ci.yml --ref <release-candidate-branch>
   gh run list --workflow ci.yml --branch <release-candidate-branch> --limit 1   # run id
   gh run watch <run-id>
   ```

   The dispatch runs the tag-only jobs too (docs.rs sandbox parity, sixteen detector
   mutation shards). With eight shards they set the wall time (34 to 46 minutes per shard in
   2.3.0, longer than the E2E job); sixteen bring them to about 22 to 28 minutes, so the E2E
   job (22 to 33) sets it. A mutation or docs.rs failure found here costs a branch push; found
   on the tag it costs a re-tag (2.0.0 and 2.0.1 both needed one).
5. Push the tag `vX.Y.Z` within 72 hours of the dispatch. `release.yml` skips its full QA
   call when step 4 passed every job on the same code (only `CHANGELOG.md`, `README.md` and
   `CLAUDE.md` may differ); the job `Full QA proof (pre-tag dispatch)` says which case applied
   and links the dispatch. Any other change after the dispatch, an older dispatch or a job
   there that was not green means the full QA runs on the tag commit, as before.
6. Check the job `docs.rs Build (sandbox parity)`, on the dispatch that `Full QA proof` links
   or, when the gates ran, on the tag run; only then approve the job
   `Publish to crates.io` (environment `crates-io`). It publishes through crates.io Trusted
   Publishing with a short-lived OIDC token; no registry token is stored, and a local
   `cargo publish` is rejected.

### Human release smoke

The release gate measures contracts, schemas and detector strength, but nobody had read a
real report before tagging: 2.0.0 shipped with every clean run `partial`, a 5-URL batch with
0 of 5 passed, a grade label contradicting its score, and English in the German PDF (#895,
#896, #898). Read one real report
before every tag (#924). Tick the four boxes in the release PR
(`.github/PULL_REQUEST_TEMPLATE.md`, section "For a release PR").

Build the candidate and write everything to `reports/` (gitignored):

```bash
cargo build --release   # ./target/release/auditmysite (or under $CARGO_TARGET_DIR, if set)

# Two real sites: one German, one English. Both PDFs per site, German and English.
./target/release/auditmysite https://<german-site> --full -f pdf --lang de -o reports/smoke-de-site-de.pdf
./target/release/auditmysite https://<german-site> --full -f pdf --lang en -o reports/smoke-de-site-en.pdf
./target/release/auditmysite https://<english-site> --full -f pdf --lang de -o reports/smoke-en-site-de.pdf
./target/release/auditmysite https://<english-site> --full -f pdf --lang en -o reports/smoke-en-site-en.pdf

# One batch of five URLs (one per line in the file)
./target/release/auditmysite --url-file reports/smoke-urls.txt --full -f pdf --lang en -o reports/smoke-batch.pdf

# The terminal table, for wording and thresholds
./target/release/auditmysite https://<german-site> --lang de
./target/release/auditmysite https://<english-site>
```

`--lang` defaults to `en`; `-o x.pdf` alone would also select the PDF. To read wording as
text instead of opening the binary PDF, build the maintainer binary and add `--debug-typ`
(see "Debugging report content" above).

Check:

1. **Two sites, four PDFs.** Read each PDF. Look for wording in the wrong language (the
   English PDF of a German site and the German PDF of an English site are the cases that
   broke), and compare every score with the card or table that shows it (a grade or label
   next to a score that contradicts it, as in #896).
2. **One 5-URL batch.** All five URLs are audited and none is reported as failed or
   `partial` unless that page really fails to load or measure.
3. **Terminal table.** Wording is in the requested language and the labels and thresholds
   match the PDF of the same run.
4. Anything wrong is a release blocker or a filed issue before the tag, not a note for
   after it.

No script enforces this; the checkboxes in the release PR are the record.

### Decisions on the release pipeline

- **The detector mutation check stays a blocking gate of the tag run.** There is no weekly
  run on `main` (#783 asked for a binding gate; a weekly run would let a release ship without
  it). The cost is paid before the tag, by the pre-tag dispatch above; the tag run accepts that
  dispatch as the gate when the code is the same and runs the shards itself otherwise (the
  gate is never skipped without a green run on the same code). The decision is written in the
  comment above the `mutation-check` job in `ci.yml`.
- **The tag run does not repeat a proven full QA.** A green dispatch of every `ci.yml` job on
  the same code within 72 hours is the gate of the tag; without it the tag run calls `ci.yml`
  as before. The 2.2.0 tag run spent 25 minutes in a gate that the dispatch had already passed.
- **Coverage is not part of the full QA.** It gates nothing and was the longest job of the
  dispatch (46 minutes in 2.3.0); it runs from `coverage.yml` on demand.
- **The E2E job (`Browser Integration Tests (E2E)`) is not split** like the detection corpus.
  The last 11 successful runs took 22 to 33 minutes against its 45-minute limit, and a split
  would not shorten a tag or dispatch run on its own. Since the mutation check has sixteen
  shards the E2E job is the longest one of the dispatch, so revisit the split if it passes
  about 38 minutes (#894). The shards grow with the mutations (about 2.5 minutes per sixteen
  more); raise their count when they pass the E2E job again.

## Library / Development

Only the CLI and the JSON report are stable; the Rust API of the crate carries no stability promise
([policy](../../reference/api/#stability-policy)). For library development or local work from the
repository:

```bash
cargo build
cargo test
```

If you want the current local repository state as an installed binary while developing:

```bash
cargo install --path . --force
```

Contributions are welcome. At minimum before opening a PR:

```bash
cargo test
./scripts/release-check.sh
```
