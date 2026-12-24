# auditmysite

> Accessibility audits for real rendered pages, built for CI and modern frontend stacks

[![CI](https://github.com/casoon/auditmysite/actions/workflows/ci.yml/badge.svg)](https://github.com/casoon/auditmysite/actions/workflows/ci.yml)
[![Release](https://github.com/casoon/auditmysite/actions/workflows/release.yml/badge.svg)](https://github.com/casoon/auditmysite/actions/workflows/release.yml)
[![Rust](https://img.shields.io/badge/rust-1.98.1-orange.svg)](rust-toolchain.toml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

## Overview

`auditmysite` is a Rust CLI that audits accessibility against fully rendered pages in Chrome. Instead of scanning raw HTML only, it uses Chrome DevTools Protocol (CDP) and the browser's native Accessibility Tree, so it can evaluate dynamic DOM, computed styles, and JavaScript-heavy applications more realistically.

It is designed for teams that want stable JSON for automation and a single binary that can be dropped into CI. The Rust process itself stays around 44 MB; Chrome takes most of the memory of a run, and with the WCAG rules only (`--modules a11y`) a page takes about as long as with pa11y ([measured comparison](docs/reference/comparison.md#speed-and-memory)).

## Why use it

- Real browser signals instead of static guesses
- Works for single pages, sitemaps, URL lists, and same-domain crawl discovery
- Outputs as terminal table, JSON, PDF, SARIF, AI-optimized task list, or compact summary JSON for dashboards
- JSON output is schema-backed and tested for release stability
- Ships as a Rust binary instead of a Node-based toolchain

## Why this approach

Most accessibility CLIs either depend on static parsing or require a heavier runtime stack around browser automation. `auditmysite` is opinionated in a different direction:

- Chrome-native accessibility data first
- CLI-first workflow for local use and CI
- Small operational surface: install a binary, point it at a URL, get a report
- Optional modules for performance, SEO, security, and mobile without changing tools

## Quick Example

```bash
auditmysite https://example.com
```

By default, a single URL audit runs the full analysis set and prints a table in the terminal. It writes no file and asks no question; the exit code carries the verdict. Reports are English unless you pass `--lang de`.

To keep a report, name the file:

```bash
auditmysite https://example.com -o report.json          # JSON (format follows the extension)
auditmysite https://example.com -f pdf -o report.pdf    # PDF
```

For CI or machine-readable output:

```bash
auditmysite https://example.com -f json -o report.json --quiet
```
## Install

### Installer (macOS, Linux, Windows)

macOS or Linux (arm64 and x86_64):

```bash
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/casoon/auditmysite/releases/latest/download/auditmysite-installer.sh | sh
```

Windows (x64 and arm64), in PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/casoon/auditmysite/releases/latest/download/auditmysite-installer.ps1 | iex"
```

Both installers verify the SHA-256 checksum and put `auditmysite` into `~/.local/bin` (Windows: `%USERPROFILE%\.local\bin`), adding that directory to `PATH` if it is missing. Set `AUDITMYSITE_UNMANAGED_INSTALL=<dir>` to install into another directory without touching `PATH`. To pin a release, replace `latest/download` with `download/vX.Y.Z`. The Linux binaries are static musl builds, so the distribution does not matter.

**Upgrading:** run the same command again. The older `install.sh` link still works; it hands over to the installer above and replaces an existing binary where it already lives:

```bash
curl -fsSL https://raw.githubusercontent.com/casoon/auditmysite/main/install.sh | bash
```

> **Note:** If you previously installed via `cargo install auditmysite` or into another directory, remove that binary first so only one `auditmysite` is on your `PATH`.

Verify the installation:

```bash
auditmysite --version
auditmysite --help
auditmysite https://example.com
```

That default command prints the result as a table and writes nothing.

### cargo install (crates.io)

```bash
cargo install auditmysite
```

Builds and installs the binary from source. Tested with the pinned toolchain (see [Toolchain](docs/getting-started/build-from-source.md#toolchain)); older compilers are not supported.

The crate is also published as a library, for [auditmysite Studio](https://github.com/casoon/auditmysite_studio). Only the CLI and the JSON report are stable: the Rust API can change in any release, so to use audit results from another program, run the CLI and read the JSON ([stability policy](docs/reference/api.md#stability-policy)).

Prebuilt binaries, building from source and the optional Cargo features: [Build from source](docs/getting-started/build-from-source.md).

### Docker (GHCR)

```bash
docker run --rm ghcr.io/casoon/auditmysite https://example.com -f json --quiet
```

The `linux/amd64` and `linux/arm64` image holds the released binary and Debian's Chromium, runs as a non-root user and starts with `--no-sandbox` (the container is the isolation boundary). Tags are `X.Y.Z` (for example `2.3.0`) and `latest`. To keep a report, mount a directory as the working directory:

```bash
docker run --rm -v "$PWD:/work" ghcr.io/casoon/auditmysite https://example.com -f json -o report.json
```

### Verify your download

Official binaries and the container image come only from the GitHub releases and the GHCR package of `casoon/auditmysite`, built there by the release workflow, never on a developer machine. The same workflow publishes the crate to crates.io through Trusted Publishing. To verify a download by hand, check the hash and the signed build provenance:

```bash
shasum -a 256 -c auditmysite-<target>.tar.gz.sha256
gh attestation verify auditmysite-<target>.tar.gz --repo casoon/auditmysite
```

Every release also lists all hashes in one `sha256.sum` file (`sha256sum -c --ignore-missing sha256.sum`; up to v2.4 the file is `SHA256SUMS` and the archives carry the version in their name). The installers carry the same build provenance. For the container image:

```bash
gh attestation verify oci://ghcr.io/casoon/auditmysite:<version> --repo casoon/auditmysite
```

## Requirements

- Chrome, Chromium, or a managed browser install (`auditmysite browser install`). auditmysite downloads nothing without your consent: an interactive terminal on macOS ARM64 or Linux is asked once whether to install a managed Chrome for Testing; non-interactive and CI runs exit with an error unless you opt in with `auditmysite browser ensure --yes`. Windows uses Microsoft Edge only.
- macOS, Linux, or Windows for released binaries; Rust as pinned in `rust-toolchain.toml` for local builds.

Details, managed browsers and the macOS note on keyboard journeys: [Requirements](docs/getting-started/requirements.md).

## Quick Start

The fastest way to validate your setup:

```bash
auditmysite https://example.com
```

That prints the result as a table in the terminal and writes no file. To keep a report:

```bash
auditmysite https://example.com -f json -o report.json
auditmysite https://example.com -f pdf -o report.pdf
```

### Single page

```bash
# default: full audit, table in the terminal, nothing written
auditmysite https://example.com

# JSON (the format follows the extension of -o)
auditmysite https://example.com -o report.json

# PDF with explicit path
auditmysite https://example.com -f pdf -o report.pdf

# stricter WCAG level
auditmysite https://example.com -l AAA
```

Common options:

- `--url-file <FILE>`: audit a list of URLs; `--sitemap <URL>`: audit a sitemap; `--crawl` discovers same-domain pages
- `--browser-path <PATH>`: use a specific Chrome or Chromium binary
- `-f json|table|pdf|sarif`, `-o <FILE>`: output format and target; `--lang en|de`: report language (default: `en`)
- `--modules <list>`: run only the listed modules next to the accessibility checks (`performance`, `seo`, `security`, `mobile`, `html-conform`, `stack`; `a11y` alone for the WCAG rules only). Without it every module runs. `--level A|AA|AAA`: WCAG level

Sitemap, crawl and URL-file runs, per-page reports and browser selection: [Batch audits](docs/guides/batch-audits.md). All options: [CLI and output contract](docs/reference/cli-and-output.md).

## Runtime per page

A default run is the full analysis set (desktop and mobile accessibility, throttled performance passes, SEO, security, interactive journeys). Measured on eight reference sites (full Chrome, macOS, Apple M4 Pro, one run each):

| Mode | Flags | Seconds per page (median, range) |
|---|---|---|
| Default | none | 28.0 (14.8 – 54.1) |
| Without journeys | `--interactive off` | 17.8 (11.5 – 32.9) |
| WCAG rules only | `--interactive off --modules a11y` | 7.0 (2.5 – 8.9) |

In batch runs pages share one browser and run in parallel: six URLs took 99 s with `-c 1`, 47 s with `-c 3` and 34 s with `-c 6`. `--max-pages` caps the page count and is the main lever on total time. How `--concurrency`, `--timeout`, `--max-pages` and the module flags interact, the full batch table and the measuring conditions: [CLI and output contract](docs/reference/cli-and-output.md#runtime-per-page).

The figures above are one run per live site with every module of the run. Against pa11y and Lighthouse on the same six pages and the same Chrome (median of five runs, peak memory of the whole process tree, `scripts/bench-compare.py`), the WCAG-only run took 2.4 s per page against 1.8 s for pa11y and 9.8 s for Lighthouse's accessibility category, at a peak of 972 MB against 829 MB and 1160 MB; Chrome is most of it in every tool. Method, per-page numbers and the finding overlap: [Compared to typical setups](docs/reference/comparison.md#speed-and-memory).

## SARIF output

`-f sarif` writes SARIF 2.1.0 for single pages and batches: one result per finding occurrence, one rule per rule ID, `level` from the severity, a stable `partialFingerprints` entry per result, and a pseudo-path derived from the page URL as the location (there is no source file and no line number). Checks that did not run are listed as invocation notifications, never as results.

```bash
auditmysite https://example.com -f sarif -o auditmysite.sarif --quiet --report-mode
```

Add `--report-mode` so the exit code does not fail the step before an upload step runs, and `--also-json` to get `auditmysite.json` from the same audit. The location strategy, the fingerprint derivation and a GitHub Actions example: [SARIF output](docs/reference/cli-and-output.md#sarif-output).

## GitHub Action

The repository root is a composite action. It downloads the release binary for the runner (checked against the archive's `.sha256` file, for releases v2.0.3 to v2.4 against their `SHA256SUMS`; optionally also against the signed build provenance, see `verify-attestation`), makes sure a browser is available, audits the page and exposes `report.json` and `report.sarif` as outputs.

```yaml
name: Accessibility
on:
  workflow_dispatch:
jobs:
  audit:
    runs-on: ubuntu-latest
    permissions:
      contents: read
      security-events: write
    steps:
      - name: Audit
        id: audit
        uses: casoon/auditmysite@v2.5.2 # pin to a commit SHA for a fixed action version
        with:
          url: https://staging.example.com
          args: --full
      - name: Upload SARIF
        uses: github/codeql-action/upload-sarif@33d7b85da1a04171e211befe2c739303b9a4c066 # v4.39.3
        with:
          sarif_file: ${{ steps.audit.outputs.report-sarif }}
          category: auditmysite
```

Note: SARIF results carry a stable `partialFingerprints` entry, but their location is a pseudo-path derived from the page URL without a `region` (no source file, no line number), so Code Scanning shows them only in a limited way; the JSON report is complete.

| Input | Meaning |
|---|---|
| `url`, `sitemap`, `url-file` | What to audit; give exactly one |
| `args` | Extra CLI arguments for the audit run, split on whitespace (no quoting), for example `--full --max-pages 20`; do not pass `-f` or `-o` |
| `version` | Release tag to install; empty uses the tag of `casoon/auditmysite@vX.Y.Z`, otherwise the latest release |
| `verify-attestation` | `true` also runs `gh attestation verify` on the downloaded archive and fails without valid build provenance (default `false`: releases up to v2.0.2 have none, and `true` fails there with a clear message) |
| `browser` | `ensure` (default: installs a managed Chrome for Testing only if the runner has no browser), `install` (always), `none` |
| `output-dir` | Where the reports go (default `auditmysite-report`) |

Outputs: `report-json`, `report-sarif` (absolute paths) and `version`. The action runs with `--report-mode`, so a failing verdict does not fail the step; gate on the JSON report yourself if needed. It audits once and writes both reports from that run (`-f sarif --also-json`); if the installed release is too old for that, the action warns and runs a second audit for `report.json`. Release binaries exist for Linux, macOS on Apple Silicon and Windows (Windows runs use Microsoft Edge; the Windows path is untested).

## How the site-quality score (optional modules) is weighted

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/score-weights.dark.svg">
  <img src="docs/img/score-weights.svg" alt="Bar chart of the module weights in the site-quality score: Accessibility 40, Performance 20, SEO 15, Security 10, Mobile 10, HTML Conformance 5 percent." width="640">
</picture>

The site-quality score is a secondary, combined figure over the modules that ran (`site_quality_score` in the JSON); the accessibility score stays the headline. Only the weighted modules enter it. Best Practices is shown next to it with weight 0; the experimental indicators (UX, Journey, …) are not in the default build: they need `--features experimental` at build time and `--experimental` at run time. The charts in `docs/img/` are generated from the `.json` files next to them with [chartlet](https://github.com/casoon/chartlet) (`chartlet render <spec>.json --format svg --strict`, add `--theme dark` for the dark variant).

## What it checks

- **WCAG 2.2 Level A and AA** rules on the rendered page, with rule IDs that stay stable across releases. The accessibility score is the headline number: the grade and the score threshold of the verdict follow it.
- **Optional web-quality modules**, each with its own score: Performance, SEO, Security, Mobile, HTML conformance. They run by default and `--modules` narrows them (`a11y` alone for the WCAG rules only); they feed the site-quality score (optional modules), which is secondary and never the score threshold of the verdict.
- **Experimental indicators** (UX, Journey, AI visibility, content visibility, source quality, commerce): not compiled into the default build (Cargo feature `experimental`: `cargo install auditmysite --features experimental`); with it, `--experimental <name>[,<name>]` switches them on, and the default build refuses the flag with a message naming the feature. Unvalidated, weight 0, in the JSON `experimental` block and the terminal table, never in the PDF. Tech stack is detection only.
- **Accessibility journeys:** tab walk, skip link, modals, menus, SPA navigation, form errors; clicks that can change state are an opt-in (`--allow-state-changes`).
- **Display modes, structured data, risk assessment, rule configuration and exclusions.**

The full list with every module and option: [Feature scope](docs/reference/features.md).

### ACT rules

Which internal rules implement which [W3C ACT rules](https://act-rules.github.io/rules/), and at what level, is in [ACT coverage](docs/ACT_COVERAGE.md) (machine-readable: [`act-mapping.json`](docs/act-mapping.json)). Only a full mapping of an active ACT rule produces an ACT verdict; heuristic and best-practice checks never do. The implementation request is open at [w3c/wcag-act-rules#482](https://github.com/w3c/wcag-act-rules/issues/482), and the EARL report from the ACT test cases is published at [casoon.github.io/barrierlab/act/earl-auditmysite.json](https://casoon.github.io/barrierlab/act/earl-auditmysite.json). auditmysite is not on the W3C list of ACT implementations; the request is waiting for the W3C.

## Architecture

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/audit-pipeline.dark.svg">
  <img src="docs/img/audit-pipeline.svg" alt="Flow chart: the CLI starts the browser manager, which drives Chrome over CDP; the accessibility tree feeds the WCAG engine and the analysis modules, and both write the report as table, JSON or PDF." width="560">
</picture>

Key layers:
- `browser/`: browser detection, resolution, consent-based transactional install (`browser install` / `browser ensure --yes` / interactive prompt — never silent), lifecycle, pooling
- `audit/`: pipeline, normalization, scoring, batch processing
- `wcag/`: rule engine and violations
- `output/`: CLI, JSON, PDF, AI, summary format
- `seo/`, `security/`, `performance/`, `mobile/`, `ux/`, `page_flow/`: optional analysis modules
- `tech_stack/`: detection module; `ux/`, `page_flow/` (indicator `journey`), `source_quality/`, `ai_visibility/`, `content_visibility/`, `commerce/`: experimental indicators (`--experimental`, behind the Cargo feature `experimental`)

Parts of the checks live in [barrierlab](https://github.com/casoon/barrierlab) and come in as published crates (`a11y-rules`, `a11y-dom`, `a11y-report`, `accname`, `a11y-perception`, `web-checks`, `html-conform`); fixes there are released first and then taken over here by raising the version. Details and the boundary: [Shared libraries from barrierlab](docs/concepts/barrierlab.md). Current implementation: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Documentation

| Topic | Where |
|---|---|
| First audit, CI use, dashboards, technician runs | [Typical workflows](docs/guides/workflows.md), [Quickstart](docs/getting-started/quickstart.md) |
| Batch audits, browser selection | [Batch audits](docs/guides/batch-audits.md), [Browser setup](docs/guides/browser-setup.md) |
| Options and output formats | [CLI and output contract](docs/reference/cli-and-output.md), [Output contract](docs/OUTPUT_CONTRACT.md) |
| Report types and levels | [Report modes](docs/guides/report-modes.md), [Reports](docs/guides/reports.mdx) |
| What is checked | [Feature scope](docs/reference/features.md) |
| How it differs from axe-core and Pa11y | [Compared to typical setups](docs/reference/comparison.md) |
| Upgrading from 1.x | [Migrating to 2.0](docs/guides/migration-2.0.md) |
| Upgrading from 2.0 | [Migrating from 2.0 to 2.1](docs/guides/migration-2.1.md) |
| Upgrading from 2.1 | [Migrating from 2.1 to 2.2](docs/guides/migration-2.2.md) |
| Upgrading from 2.2 | [Migrating from 2.2 to 2.3](docs/guides/migration-2.3.md) |
| Heuristic signals and calibration | [Calibration](docs/calibration.md) |
| Building, tests, release checks, library API | [Development](docs/guides/development.md), [API reference](docs/reference/api.md) |
| Browser dependency | [Chrome dependency](docs/chrome-dependency.md) |

## Troubleshooting

- Browser not found: run `auditmysite browser detect` or install a managed browser with `auditmysite browser install`
- "Access to '…' was blocked": the site answered HTTP 401/403/407/429 or served a bot challenge (Cloudflare, Fastly, Akamai, DataDome, Imperva, HUMAN). That page is not the site's content, so the URL is not scored; in a batch it is listed under `errors`. Ask the site owner to allow the auditing machine
- Running in Docker or as root: use `--no-sandbox` (the [container image](#docker-ghcr) sets it)
- Need raw output for scripts: prefer `-f json -o report.json`
- Unsure about the full CLI surface: run `auditmysite --help`

## Contributing

Bug reports, false positives and new rules are welcome. Setup, the rule workflow
and the pull request checklist are in [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md);
please read the [Code of Conduct](CODE_OF_CONDUCT.md) first.

## License

`auditmysite` is licensed under the MIT License. Use it freely, including
commercially.

The shared rule engine, document model, accessible name computation, report
model and HTML conformance checker live in
[barrierlab](https://github.com/casoon/barrierlab) (see
[Shared libraries from barrierlab](docs/concepts/barrierlab.md)) and are
shared with [astro-post-audit](https://github.com/casoon/astro-post-audit) and
[liveaudit](https://github.com/casoon/liveaudit) — the same rule IDs across
build time, CI and the live page.

MIT applies from version 1.5.0 onward. Earlier releases remain under the
license that applied at the time: up to 0.25.x AGPL-3.0-or-later, 0.26.0
through 1.4.0 Business Source License 1.1. See [NOTICE](NOTICE).

## Credits

- Browser automation via [chromiumoxide](https://github.com/mattsse/chromiumoxide)
- PDF reports via [renderreport](https://github.com/casoon/renderreport)
- WCAG 2.2 reference material from [W3C](https://www.w3.org/TR/WCAG22/)

Built and maintained by [Jörn Seidel](https://www.casoon.de/joern-seidel/) ([CASOON](https://www.casoon.de/)). The project is discussed in an article on Insights (in German): [Webseiten-Check: Manuell vs. automatisiert – wo der Unterschied liegt](https://insights.casoon.de/artikel/webseiten-check-manuell-vs-automatisiert/).
