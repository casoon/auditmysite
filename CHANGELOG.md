# Changelog

All notable changes to auditmysite are listed here. auditmysite follows
[Semantic Versioning](https://semver.org/). The detailed development log with findings, fixes
and verification for each change is in the
[development history](https://casoon.github.io/auditmysite/docs/reference/development-history/).

## [Unreleased]

### Added

- **Baseline:** under `--baseline`, the report shows how far known findings grew (a second image without alt text on a page where the rule is known): `more_occurrences` with `grown_rules` and `new_patterns` in `pages[].baseline` and the batch `baseline`, and one more sentence in the baseline line of table and PDF. The baseline file now records `occurrences` and `patterns` per finding (same contract, finding ids and digest unchanged); older files are still read and show no counts. Report only, no gate (#1373, [details](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/)).

- **WCAG:** `motion/long-animation` (2.2.2, review hint) reports a CSS animation that ends by itself but runs for more than five seconds, on a page without a control to pause, stop or hide it. Before, only endless animations were reported (#1345).

### Changed

- **Findings:** a defect several checks report (missing `alt` or `lang`, nameless link or field, viewport, headings) is one finding to act on, with one priority and legal relevance. Its card in the PDF names every rule; in the JSON the others name it in `findings[].merged_into` and leave `summary.top_actions`. Ids, scores and legal flags are unchanged (#1437, [details](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/)).
- **CLI:** `--also-json` writes the JSON report next to `-o` for every format but `json` (SARIF, summary, AI, table), not only PDF; it warns when there is no `-o` and refuses an `-o` ending in `.json`. The GitHub Action audits once instead of twice (#1378).
- **Dependencies:** barrierlab crates of 2026-12-27 (`a11y-*` 0.32, `html-conform` 0.10.1, `style-cascade` 0.5.1, `web-checks` 0.14). HTML conformance reports one finding per defect, so its score can rise by a few points; dimmed text under `aria-hidden="true"` is `contrast/text-undetermined` instead of a failure, and text over a gradient is also measured at the darkest point between two stops (#1391). Content MathML such as `<plus/>` is no longer reported as an unexpected element, and a no-break space directly inside `<ul>`, `<dl>` or `<select>` is reported as unexpected text (#1418).
- **SARIF:** the log is written by the shared builder of `a11y-report`: rules are sorted by id, so `ruleIndex` values change, and `$schema` names the published OASIS schema. Results, levels and fingerprints are unchanged (#1409).
- **Site:** the start page shows a recording of the current release against barrierlab.eu, including the contrast finding on its deliberate barrier and the verdict as printed today, instead of v1.7.0, and the quickstart leads with the accessibility-only run `--modules a11y`, keeping the default run described as the full analysis (#1377).
- **Site:** the technician-mode demo is recorded from the current release against barrierlab.eu and shows `--per-page-reports` with its `index.json` and `findings.jsonl`, instead of an older release on casoon.de (#1387).

### Removed

- **CLI:** `auditmysite compare <OLD.json> <NEW.json>` is removed, with its table and PDF view and the `auditmysite.compare/1` schema (`docs/json-compare.schema.json`). It reported findings of modules that did not run in the newer report as resolved and computed an overall delta across different module sets. Each audit records the state of its own run; two reports are compared by the reader (#1372).

### Fixed

- **Performance:** a JS or CSS file is reported as unminified by its source (comments, indentation, line breaks) and with exactly these bytes as the saving. Before, a compression ratio of 4:1 was enough, which minified CSS under Brotli reaches; a file whose source the browser does not hand out is not judged (#1435).
- **Performance:** the CO2e estimate follows the Sustainable Web Design Model v4 with its ratings (148 g instead of 358 g per GB), so the grams per view drop by more than half; the JSON names version and source (#1435).
- **Report:** the sentence about blocked AI search crawlers names the crawlers that are blocked, storage keys that belong to no known tracker no longer count as tracking signals, and the summary and the note on report confidence name only indicator modules that ran (#1435).
- **SEO:** structured data of an FAQ agrees with the page when its questions and answers are among the disclosures, in any order; other `<details>` on the page no longer make it a mismatch. A `name` may match the heading or the document title (#1435).
- **SEO:** the hint to replace GIFs with a video counts animated GIFs only (#1435).
- **Accessibility:** the suggested fix for an image without `alt` is `alt=""` when the image is too small to show anything (a side of at most 10 px, or a one-pixel spacer), instead of `alt="Image description"`. An image that is the only content of a link or button still gets a description (#1435).
- **Accessibility:** a finding of a keyboard or interaction test names the element it operated: selector and accessible name in the JSON (`interactive_findings[].values`), and in the PDF one entry per defect with the list of its elements. Before, eleven triggers with the same defect read as eleven equal entries without a location (#1436).
- **Report:** a screenshot of an element that is not visible at the time of the capture is left out instead of printed as an empty picture (#1436).
- **Batch:** departments and sub-organizations in JSON-LD that share a phone number or address are no longer reported as one entity with conflicting names, and a conflict names each value once (#1399).
- **Batch:** `--crawl` follows a start page that redirects to another host, gives up on a page after 15 seconds, and `-m` counts only pages that pass the path filters.
- **Batch:** `--url-file` reads the first URL after a byte order mark and ends with an error naming the line for anything that is not an http(s) URL. Before, such lines were skipped silently.
- **Batch:** a run without the SEO module no longer reports missing H1s, missing canonicals or orphan pages.
- **Batch:** the sitemap diagnosis reads `noindex` from the robots and googlebot meta tags, not from any mention of the word on the page, and the check for noindex pages in the sitemap follows a sitemap index.
- **Cache:** `--reuse-cache` no longer returns a result measured with another request mode, image setting or stability budget, and keeps budget findings.
- **Batch:** sitemaps are read by an XML parser: `&amp;` in a URL is decoded, namespace prefixes are accepted, and malformed or truncated XML is an error instead of a partial URL list (#1408).
- **Batch:** the sitemap/robots.txt conflict check matches `User-agent: *` rules the same way instead of as plain prefixes, so `Allow: /$` and wildcard or `$` rules no longer produce wrong or missed conflicts.
- **Contrast:** text over a gradient is judged by the part of the gradient it lies on instead of by all its colours; only text that crosses from a passing to a failing part stays `contrast/text-undetermined`. A gradient clipped to the text (`background-clip: text`) is no longer taken for the surface behind it: opaque text is measured against what lies behind, and transparent text with the colours of the gradient (#1420).
- **Contrast:** where the background of a text is sampled from pixels, the text itself is no longer part of the sample; short labels over an image or a positioned box were measured against their own glyphs (#1406).
- **HTML conformance:** a note on something the checker did not evaluate (the hashes of a CSP in a `<meta>` element) costs no point and is exported as `review` instead of `fail` (#1396).
- **HTML conformance:** `role="list"` on `<ul>`/`<ol>` is no longer reported by `assertion.roles.unnecessary-list`, which also hit lists with `list-style: none`, where the role keeps the list for VoiceOver. `lists/role-redundant` still reports it on lists with markers (#1407).
- **Journeys:** the focus indicator is judged by what the focus changes compared with the unfocused page, so a ring on `::before`/`::after`, on an ancestor (`:has(:focus-visible)`), on a child or as a colour change is recognised (#1392). For a transparent radio button or checkbox the visible label has to show the focus: with a ring there it is no longer a hidden focusable, without one the missing indicator is reported (#1401). Each control is listed once.
- **Journeys:** `heading_level_skip` reads the headings in document order; a heading nested deeper than a later one was put after it, which produced a skip that is not on the page (#1393).
- **Journeys:** native `<details>` is judged by its content, not by the marker of its `<summary>`: `disclosure_state_without_content` no longer fires when the marker is hidden and does fire on a `<details>` without content (#1402).
- **Journeys:** a button that opens a modal dialog is no longer reported as `disclosure_content_without_state`; the dialog takes the button out of the accessibility tree, and the trace says so (#1411).
- **Journeys:** a non-modal dialog is reported as a focus trap only when neither Tab, Shift+Tab nor Escape leads out of it.
- **Journeys:** tab lists with `aria-orientation="vertical"` are tested with ArrowDown instead of ArrowRight.
- **Journeys:** forms stopped by the browser's own validation message are no longer reported as failing silently.
- **Mobile:** `small_targets` measures what reacts to a tap: a link stretched over its card by `::before`/`::after` counts with that area (#1405), a radio button or checkbox with its label (#1413), and a control inside a visually hidden or collapsed container is not counted (#1398).
- **Performance:** unused JavaScript counts functions that never ran; it was almost always reported as 0 %.
- **Performance:** page weight, transfer sizes and the CO2 estimate come from a cold load instead of the browser cache, which could report 0 bytes and grade A+. Every page of a batch loads cold too, so its performance score can drop.
- **Performance:** images and fonts loaded by a stylesheet no longer count as CSS, and files with a query string (`style.css?ver=1`) are sorted by their real type.
- **Scores:** `viewport_scores.mobile.site_quality` of a single-page audit reflects a critical finding, as the desktop value already did.
- **Report:** the methodology limitations text no longer claims a fixed "30–40%" of issues found automatically; it names the criteria evaluated in the run out of those supported (#1375).
- **Rules:** `display/text-not-visible` no longer reports a figure that is hidden together with its section, such as a closed `<details>` or an inactive tab panel (#1410).
- **Rules:** `display/toggle-missing` and `display/init-missing` no longer take a `figure[data-viz]` alone, as chart libraries write it, for the display-mode convention: the first needs a moving or interactive visualization or `html[data-display]`, the second a `[data-display-toggle]` (#1412).
- **Rules:** a finding about a stylesheet (focus outline, reduced motion, orientation, line height) names the sheet it comes from: the URL of a linked sheet or the number of the `<style>` element. It no longer gives a line and column that exist in no file (#1419).
- **Rules:** `focus/outline-removed` accepts a focus ring that a container draws under `:focus-within` (#1404).
- **Screen reader:** the missing banner, navigation and contentinfo hints are bound to content observed in the captured accessibility tree (content before the first landmark, links before the main content, text after the last non-main landmark) and worded as an analysis of that tree. A one-section page with `<main>` and no links no longer gets three landmark hints; the collapsed-menu hint (#504) is unchanged (#1376).
- **Screen reader:** the letter "X" is a meaningless name only on a button, no longer as a link in an A–Z index (#1414).
- **Screen reader:** the "long section" hint counts an image with its inner texts as one entry and treats a data table as an orientation point (#1416).
- **Security:** a policy in `<meta http-equiv="Content-Security-Policy">` is judged together with the response header, so directives set there are no longer reported as missing and a page with only a meta policy no longer counts as having none; `frame-ancestors`, `sandbox` and `report-uri` in it are ignored, as in browsers. The policies are in `headers.content_security_policy_meta`. A header that says nothing about scripts or styles no longer hides `'unsafe-inline'` in another policy (#1395).
- **SEO:** `font-display` and preload findings count only `@font-face` rules whose font file the page loaded, not unused families or `unicode-range` subsets (#1394, #1415).
- **SEO:** the cache check of the HTML document accepts `no-cache` or a short lifetime when the response has an `ETag` or `Last-Modified`; `no-store` is still reported (#1400).
- **SEO:** SVG images are no longer reported as oversized (#1403).
- **SEO:** when the audited URL redirects to another host (`example.com` to `www.example.com`), the page's own files count as first party, its links are checked, and the www and canonical checks raise no false alarm.
- **SEO:** internal links that refuse the link checker (login, bot protection, rate limit) are no longer reported as broken.
- **SEO:** search forms such as "Hotel suchen" are no longer reported as sending sensitive data via GET; field keywords match whole words only.
- **Security:** public source maps are reported only for the site's own files and only when the URL delivers a source map, not for CDN libraries or the fallback page of a single-page app.
- **Best practices:** pages that log circular objects or BigInt values no longer break during the audit.
- **SEO:** "robots.txt restricts search-engine crawlers" appears only when a search engine may not fetch the homepage, the audited page or pages of the site in general (checked with a path no rule names, so `Disallow: /` with `Allow: /$` is reported on the homepage too; content blocked by listed path prefixes is not caught). Googlebot and Bingbot without a group of their own are judged by the `User-agent: *` rules; when those block the audited page, only that finding is reported. Before, any `Disallow` in a Googlebot/Bingbot group counted, so a CMS that disallows only system paths (`/.cm4all/`, `*meta_robots-noindex`) got a false high-severity error. Rules are matched per RFC 9309 (`*`, `$`, path with query, the longest match wins, `Allow` wins a tie), and the message names only the blocked crawlers (`blocked_search_engines`) (#1386).
- **SEO:** the AI-crawler and web-archive policies (training, AI search, user-triggered fetch, archive), their bot lists, the policy label and the "Fully blocked" status count a group only when the rules in effect for it disallow `/` (RFC 9309). A `Disallow` of system paths no longer reads as a restriction, `Allow: /` lifts `Disallow: /`, and `Disallow: /*` counts as blocked (#1386). In the PDF crawler table a group whose `Disallow` rules are all lifted by an `Allow` of the same pattern (`Allow: /` over `Disallow: /`), or that has only an empty `Disallow:`, reads "Allowed" instead of "Partially blocked". **Breaking** for library users, narrowly: the last field of `RobotsPresentation::bot_rows` is a `RobotsRowStatus` instead of a `bool`.
- **SEO:** robots.txt rules follow web-checks 0.13.1: a pattern ending in `$` matches when a later occurrence reaches the end of the path (`/*.php$` blocks `/a.php.php`), and "the longest rule wins" counts the whole rule including `*` and `$` (RFC 9309, Google's robotstxt parser), so `Disallow: /*` beats `Allow: /` (casoon/barrierlab#371).
- **CLI:** an `auditmysite.toml` that does not parse, names an unknown key or holds an invalid value ends the run with exit code 3. Before, the whole file was ignored with a log line, so a typo in `[verdict]` switched a CI gate off. `[budget]`, the name in the docs, is accepted for `[budgets]`.
- **CLI:** a selection without URLs (empty sitemap or URL file, nothing left after `--include-path`/`--exclude-path`) exits with 3 instead of 1, and no longer with 0 under `--report-mode`.
- **CLI:** `--timeout` of 10 seconds or less no longer fails every page as a timeout.
- **CLI:** `-f json`, `ai`, `summary` and `sarif` print only the report to stdout for a single URL; status, budget and sidecar lines go to stderr.
- **CLI:** `--per-page-reports` no longer overwrites pages whose paths give the same file name (`/web-design`, `/web/design`) and no longer stops at a very long path; such pages get a short hash in the name.
- **CLI:** `--remote-debugging-port` ends with exit code 3 instead of being ignored; use `--browser-path` or `--storage-state`.
- **Config:** an explicit flag wins over `auditmysite.toml` (`--level`, `--modules`, the format named by `-o report.json`), and `performance = false` and the other `[modules]` switches turn a module off.
- **Audit:** a page answered with an error status (HTTP 4xx such as 404 or 410, or 5xx) fails its audit instead of being scored; the error page of a site that was down, or of a URL that no longer exists, could score 100 and pass (#1434).
- **CLI:** a reader that closes the pipe early (`auditmysite <URL> -f json | head`) no longer ends the run with a panic (#1434).
- **Audit:** a rule reporting one high and several milder occurrences no longer ends the audit with a `semantic_score_cap` contract error.
- **Accessibility:** the reflow check (1.4.10) no longer reports closed off-canvas menus, slides inside a clipping carousel, or pages with `overflow-x: hidden` as horizontal scrolling. On a page that cannot scroll sideways it reports visible text the edge cuts off.
- **Report:** a privacy check without a finding reads "No indicator" instead of "Nothing found", which read as "no links found" for the check of the privacy policy and imprint links (#872).
- **Report:** next steps follow the rule of the finding instead of words in its text; an invalid role no longer leads to "Mark page structure with landmarks".
- **AI format:** a task whose rule has a recommendation carries it in `fix`, which was empty for most rules.
- **Table:** severity groups and "more finding(s)" count findings, and "Top issue rules" shows the real number of occurrences per rule.
- **Accessibility:** findings of the shared rules carry a code suggestion again, and an image still waiting for its lazy-load script is a review instead of a violation.
- **Baseline:** screen-reader findings recorded in the baseline no longer fail the run through the legal flag.

## [2.5.2] - 2026-12-20

### Changed

- **Pages:** the project site uses the current shared theme (0.30.4).

### Fixed

- **Performance:** the throttled mobile passes no longer lose their metrics. A tab behind another one is hidden and paints nothing, so the pass had no FCP or LCP and the headline silently fell back to the unthrottled `lab_headless` run (landtag-mv.de: 85 instead of 38 under the mobile throttle). The tab is brought to the front first, the throttled navigation gets at least 60 s, and a goto timeout no longer reads the document of the pass before it (#1367, [details](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/)).

## [2.5.1] - 2026-12-19

### Added

- **Performance:** `vitals.lcp_element` names the element the Largest Contentful Paint was measured on (`node` with id or first class, image `url` if any, painted `size`, `time_ms`), so a late cookie banner or hero shows up as the cause of a poor LCP. With `--perf-runs` it comes from the run the other metrics are based on.

### Changed

- **Pages:** the project site uses the current shared theme (0.30.2).

### Fixed

- **Performance:** the vitals are read only after the page's `load` event (at most 45 s), no longer when the navigation returns. A short `-t` ended the navigation at `interactive`, so content painted until `load` (a late cookie banner) was missed and the LCP and score depended on the timeout (land.nrw: LCP 2.4 s and score 76 with `-t 20`, 11.2 s and 52 with the default).
- **Performance:** the scroll pass scrolls at a human pace (a fifth of the viewport every 250 ms, about 600 to 800 px/s) instead of about 4200 px/s, so lazy content is loaded before it reaches the viewport and no longer inflates the scored CLS (land.nrw: 1.0 at the old pace, 0.29 at 600 px/s). The budget grows from 5 to 45 s so that a long page is scrolled to the bottom; a run of a long page takes correspondingly longer. An endless feed stops at the budget, and `vitals.scroll_pass.scrolled_px` and `budget_exhausted` say how far (#1362).

## [2.5.0] - 2026-12-16

### Added

- **Performance:** a scroll pass after load scrolls the page through once and measures layout shift and long animation frames meanwhile. The scored CLS is now the larger of the load value and the scroll value, so pages that shift only on scroll (lazy content, late inserts) lose points they did not before; the performance score of such pages drops. `vitals.scroll_pass` carries both values, the step/depth data and the long frames (detail only, not scored); `performance.cls` is collector method version 3, `performance.scroll_pass` records whether the pass ran. Adds about 2–6 s per measured load for scrollable pages (the `lh-mobile` throttled pass and the unthrottled viewport passes; the other throttled profiles keep the load CLS).
- **CLI:** `auditmysite mcp` serves audits to coding agents over the Model Context Protocol (stdio) (#1283). Tools: `run_audit`, `get_audit_status`, `get_summary`, `get_pages`, `get_findings`; findings and pages are paginated and filterable, each audit runs as its own process and leaves its JSON report in a results directory. Behind the new Cargo feature `mcp`, off by default (`cargo install auditmysite --features mcp`); a default build only answers with the feature name.
- **CLI:** `auditmysite profile <URL>` describes a site instead of auditing it, without score or verdict (#1291): size, sections, languages and `lastmod` from the sitemap alone; tooling, blog signals, JSON-LD types and media share from a browser sample spread across the sections (`--sample N`, default 20). Table, JSON or PDF; details: [output contract](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/).
- **Batch:** `--performance-sample <n>` measures performance on at most `n` pages per URL template and audits the rest without the performance module (#1276). Opt-in; the default still measures every page. A page left out records the performance module as `skipped` with `reason_code` `performance_sampled` and has no performance score, and the batch average covers the measured pages only. On casoon.de (103 URLs) the run took 1541 s instead of 1978 s.
- **WCAG:** new browser rule `motion/reduced-motion-running` (best practice, anchored to 2.2.2): with `prefers-reduced-motion: reduce` emulated after load, endless animations that still run on a rendered element (`document.getAnimations()`, iteration count infinite, including elements a script created that the page's reduce rule misses) are a low review hint per animation name, unless the page offers a visible pause or stop control. The stylesheet rule `motion/reduced-motion-ignored` is unchanged; a page that reads the preference only once at start-up is measured as it started.
- **Visual audit:** every audit runs barrierlab's `visual-audit` once per viewport on the pass screenshot and the layout boxes of the `DOMSnapshot` (text overlap, horizontal overflow, clipped containers, fixed layers over content, blank viewport, broken image boxes). The result is `detail.modules.visual` in the JSON report (`passes[]` with the `a11y-report` model); a rule that could not run (no screenshot, no boxes) or finds nothing to check stands there as `not_run` with its reason, never as a pass. Fixed layers over content use the paint order of the page: one script call per pass hit-tests five points of each text or interactive element (`document.elementFromPoint`), so a layer that lies beneath the content is no cover; without it the rule is `not_run`. Cells and the table itself of a data table (any `<table>` not marked `presentation`/`none`) and `svg`, `canvas`, `video`, `iframe`, `object`, `embed` and `map` count as two-dimensional content: horizontal overflow there is a review hint, not a failure. The findings are review hints and do not change score, grade or verdict.

### Changed

- **Install:** each release ships an installer for macOS and Linux (`auditmysite-installer.sh`) and one for Windows (`auditmysite-installer.ps1`); both check the SHA-256 and install into `~/.local/bin`. `install.sh` hands over to the first and still replaces an existing binary in place. Details: [Installation](https://casoon.github.io/auditmysite/docs/getting-started/installation/).
- **Release:** binaries for macOS Intel and Windows arm64 are added; Linux binaries are static musl builds instead of gnu. Archives are named `auditmysite-<target>.tar.gz` (Windows `.zip`) without the version, and the combined checksum file is `sha256.sum`. The GitHub Action and the container image install both the new and the older names.
- **Browser:** the default User-Agent ends with `auditmysite/<version>` after the Chrome part, so a site owner can keep audit runs out of their analytics by matching the User-Agent (as with `Chrome-Lighthouse`). `--request-mode bot` keeps its own User-Agent.
- **Dependencies:** a11y-rules, a11y-dom, a11y-report and accname 0.31.12, style-cascade 0.4.5. `aria/required-children-missing` no longer fails for loose text next to a required owned element, `inert/dialog-inert` reports only an open `<dialog open>` under `inert` (a `role="dialog"` under `inert` is the resting state of an overlay), and a text still animating when measured is reported as not judged for contrast. A link whose only name is an icon-font glyph (a private-use character, such as Font Awesome's `U+F002`) is reported as unnamed by `links/name-missing`, `buttons/name-missing` and the other name rules unless it has a readable `title` attribute (basf.com's social links), and `label-in-name` no longer counts text the browser reports as visually hidden (`.sr-only`, `.visually-hidden`) as a visible label.
- **Mobile:** a page without a viewport meta tag scores in the Critical band (at most 39, grade F) instead of 80, "Good": phones render it at the 980 px desktop fallback and zoom it out, so it has no mobile layout. The other Mobile issues still order such pages below 39. The finding reads "No mobile layout: the viewport meta tag is missing, …", and `content_sizing.fits_viewport` is `false` without the tag (the content fits only by shrinking).
- **Structured data:** web-checks 0.13.0: an `ItemList` entry may carry its URL in the embedded `item` (`item.url`), and `bestRating`/`worstRating` are no longer recommended for a `ratingValue` from 1 to 5. A `{"@id": …}` reference to a node of the same page reads as that node, so a `mainEntity` that points at a `Person` in the same `@graph` no longer reports a missing `mainEntity.name`.
- **Structured data:** web-checks 0.12.0: the rule set gains profiles for image metadata, paywalled content, discussion forum, Q&A page, course list, employer aggregate rating and review snippet (ruleset `2026-12-11`), and the vocabulary check knows `DiscussionForumPosting` and `EmployerAggregateRating`. `FAQPage` is reported as retired (Google dropped FAQ rich results in May 2026): the check stays, the report marks it as informational. Review hints on organizations and local businesses add a note that self-serving reviews get no star result.
- **Library:** no analysis module imports `cli`, `output` or `audit` any more (zero upward imports, enforced by `architecture_test`). Library paths moved: the EN 301 549 roll-up (`derive_annex`, `derive_batch_rollup`, `out_of_standard_finding_count`, `ClauseStatus`, `ClauseRollup`, `BatchClauseRollup`, `ClauseFindingRef`) is `audit::annex::en301549` (the clause table stays in `wcag::en301549`), `wcag::bik_guide` is `audit::annex::bik_guide`, `IndexabilityExpectation` lives in a leaf module (still re-exported by `audit::finding_contract`), and `seo::{extract_page_topics, derive_domain_topics, derive_topic_overlap_pairs}` are crate-internal in `output::builder`. `ai_visibility` and `content_visibility` keep their crate-root paths. JSON and report output are unchanged.
- **Library:** one SEO issue collector (Refs #939): `seo::collect_seo_issues(&SeoAnalysis, en)` returns the technical and the page-health issues (`seo::SeoIssues`) and replaces `seo::collect_technical_issues` and `seo::collect_issues`. `analyze_technical_seo` and `analyze_page_health` no longer fill `issues`; the SEO analysis does. JSON, finding ids, texts and scores are unchanged.
- **JSON:** structured-data and HTML validation issues are `SeoIssue`s too, so every SEO issue list has one shape (Refs #939). `seo.structured_data.schema_issues[]` keeps `issue_type`, `message` and `schema_type`; its `severity` is now `high`, `medium` or `low` (was `error`, `required`, `recommended`). `seo.page_health.html_issues[]` holds `issue_type` (was `kind`), `message` (was `detail`), `severity`, `count` and `samples`; `check` is gone (the label follows from `issue_type`). In the library `SchemaIssue`, `SchemaIssueSeverity` and `HtmlValidationIssue` are gone. Finding ids, texts and scores are unchanged.
- **Library:** `seo::HeadingStructure::issues` holds `seo::SeoIssue`; `HeadingIssue`, `HeadingValues`, `LongHeading`, `heading_issue_text` and `long_heading_text` are gone (same JSON, Refs #939). `HeadingStructure::localized_issues(title, description, en)` gives the issues in a run language, derived again from the headings, so a report read back from JSON gets them in German too.
- **SEO:** hreflang is collected and judged in one place (#939). The finding `seo.page_health.hreflang_invalid` is now `seo.technical.hreflang_invalid`, next to `hreflang_no_x_default` and `hreflang_no_self_reference`; a findings baseline lists it as new once. The JSON fields `seo.page_health.hreflang_count` and `hreflang_invalid_count` are gone, `seo.technical.hreflang_invalid_count` is new. Scores do not change: the finding is still charged with the page-health findings.
- **Pages:** the project site uses the current shared theme (0.27.0), and its header links the public accessibility rankings at [rankinglab.casoon.dev](https://rankinglab.casoon.dev/), built with auditmysite. The start page has a German version at [/de/](https://casoon.github.io/auditmysite/de/), linked both ways by a language switch in the header and `hreflang`; the documentation stays English.
- **Pages:** the footer links the matching CASOON service page.
- **Tests:** the detection corpus now comes from the shared conformance corpus of barrierlab (`a11y-corpus`, a dev-dependency pinned by revision) instead of a local copy (#1286). 231 cases moved to barrierlab; `tests/fixtures/detection_corpus/` keeps the five host-specific cases and, for 75 shared cases, an overlay with the 118 expectations that use auditmysite's own rule ids. The merged corpus has the same 236 cases and 2,646 expectations as before. The generated rule pages link their example pages to barrierlab, and `scripts/axe-divergence.py` and `scripts/bench-compare.py` read the pages from a barrierlab checkout next to this repository (or `BARRIERLAB_CORPUS`).
- **Accessibility:** the WCAG criterion and level of a shared rule now come from `a11y-rules` 0.31.5 instead of auditmysite's own table (Refs #1119). Eight best-practice rules that a11y-rules declares without a primary criterion (`landmarks/not-top-level`, `landmarks/banner-duplicate`, `landmarks/contentinfo-duplicate`, `landmarks/content-outside`, `aria/role-redundant`, `lists/role-redundant`, `patterns/tooltip-unreferenced`, `frames/cross-origin`) are reported without one: `wcag_criterion` is empty (was 1.3.1, 4.1.2 or 1.4.13), their taxonomy entries carry no criterion, and they run at every conformance level. They are review findings, so scores do not change. As `patterns/tooltip-unreferenced` no longer shows 1.4.13 as automated, the automated A/AA criteria count is 29 (was 30) and 1.4.13 is listed for manual review. Cached results are misses, as the rule set changed.
- **Contrast:** the backdrop sampler measures up to 150 elements per pass (was 60) and down to 30000 px of page depth (was 15000), so fewer texts end as `contrast/text-undetermined` (#1207). On casoon.de the finding count falls from 240 to 22 and on dm.de from 98 to 25; `contrast/text-insufficient` is unchanged on seven reference sites and the run takes about one second longer.
- **Contrast:** the backdrop behind text is sampled in Rust (`visual_audit::sample_backdrop` on the decoded screenshot) instead of by a script in the page. Luminances are no longer rounded to four decimals, and a 1 px edge is left out of each box; the check itself is unchanged.
- **Contributors:** the release tag run skips its full QA call when a pre-tag dispatch of `ci.yml` passed every job, docs.rs sandbox parity included, within 72 hours on the same code (only `CHANGELOG.md`, `README.md` and `CLAUDE.md` may differ); without that proof it runs as before. The detector mutation check runs in sixteen shards instead of eight, and line coverage moved out of the full QA into `coverage.yml`, started by hand. Details: [development guide](https://casoon.github.io/auditmysite/docs/guides/development/#which-gates-run-when).
- **HTTP probes:** `reqwest` 0.13. The header, robots, sitemap and link probes verify TLS certificates against the operating system's trust store, as Chrome does, instead of a bundled root list, and TLS runs on `aws-lc-rs` instead of `ring`.
- **Performance:** `--isolate-third-party-impact` blocks exactly the origin's host (URLPattern `*://<host>:*/*`, the form `Network.setBlockedURLs` takes since `chromiumoxide` 0.9) instead of every URL that contains the host name, such as a first-party URL with it in the query string. `blocked_url_pattern` in the JSON report carries the new pattern.

### Fixed

- **WCAG:** SVG text with a filled SVG shape behind it is no longer measured against the CSS box around the `svg` (`contrast/text-insufficient`). Light text on a dark `<rect>` inside a light card was compared with the card colour (1.03:1 on casoon.de); its contrast is now undetermined, a `contrast/text-undetermined` review hint like other backdrops the styles cannot name. SVG text with no filled shape behind it is measured as before.
- **SEO:** the host variant (with or without `www`) is asked a second time after one failed attempt, so a single dropped connection or timeout no longer produces the finding that the variant does not answer.
- **Accessibility journey:** the tab walk starts at the start of the document and ends when focus comes back to its first element (#1316). Before, it started wherever earlier audit steps had left the focus starting point: on geographia.eu it began in the footer and counted the browser's wrap-around to the skip link as a backward jump; on small pages the first Tab left the page and the walk stopped at once (`focus_stuck`), so no tab-order check ran. A return to the first element from the last element of the tab sequence (checked with Shift+Tab) ends the walk as `tab_sequence_wrapped` and is no jump; a return from any other element is still reported. The backward-jump finding names the element before each jump (`#b → html > body > a`).
- **Accessibility journey:** element paths in the tab walk are no longer cut after six levels. Links of identical teaser cards nested deeper than that got the same path, so a later card link was mistaken for the first and reported as a backward jump (two false backward jumps on gov.ie).
- **Accessibility:** a text still animating when the audit measures (a finite animation that outlasts the settle budget, on the text or an ancestor) is no longer judged on that frame: it is reported as `contrast/text-undetermined` ("still animating, contrast not judged") instead of a contrast pass or failure (a11y-rules 0.31.10). A text that pulsed to opacity 0.6 for 6 s failed enhanced contrast on one run and passed on the next.
- **Screen reader:** the parts Chrome builds into a native control (the picker button and the day, month and year fields of a date or time input, the colour well, the controls of `<video>` and `<audio>`) are no longer judged as page content (#1315). Chrome names some of them twice ("Show local date and time picker Show local date and time picker"), so a plain labelled `<input type="datetime-local">` was reported for a repeated accessible name it cannot change. The parts stay in the reading sequence.
- **Mobile:** on a page without a viewport meta tag the detail values no longer contradict the Critical score: font sizes and target sizes are measured as they reach the phone screen (layout width 980 px shrunk to the device width), and `content_sizing.has_horizontal_scroll` is `true`. Before, tele-media-gmbh.de still read "no horizontal scrolling", "100 % legible text" and 16 px base font next to a Mobile score of 39.
- **Best practices:** console errors now include what the browser logs itself — CSP violations, failed resource loads, attribute parse errors, storage-access denials — taken from the CDP `Log` domain; the collector only saw `console.error` calls and uncaught exceptions before, so pages such as dm.de showed 0 errors and a perfect console score. Entries carry a `[source]` prefix and the resource URL.
- **Journey:** `a11y_journey.heading_level_skip` reads the headings in document order instead of sorting them by node id as a string (`"10"` before `"2"`), which produced H1→H3 steps that are not on the page (#1309). Each skip now names the heading it lands on.
- **Journey:** `a11y_journey.link_text_duplicate` groups links by name and destination and reports only names that lead to at least two different targets; the same name three times to one page (logo, breadcrumb, navigation) is no longer a finding (#1307).
- **SEO:** the LCP image checks (`lcp_image_lazy_loaded`, `lcp_image_without_preload`, `lcp_image_without_fetchpriority`) take the element of the measured largest-contentful-paint entry instead of the largest `<img>` in the viewport; a text or CSS-background LCP has no LCP image, and a small lazy icon or a below-the-fold `<img>` with the same URL is no longer reported (#1308, #1318).
- **Accessibility:** SVG text (`<text>`, `<tspan>`, `<textPath>`) is measured with its `fill` instead of the inherited CSS `color`, which SVG text ignores. White labels on a dark `<svg>` background were reported as `contrast/text-insufficient` at 1.1:1 because the page's dark text colour was compared with the SVG background; a `fill` of `none` or a gradient leaves the text colour undetermined (#1305).
- **Accessibility:** text in a `position: sticky` header that overlaps a sticky dark section no longer gets measured against the page background (`contrast/text-insufficient` at 1.04:1 on geographia.eu). A sticky box now counts as positioned for the overlap check, so the backdrop is sampled from the rendered page instead (#1304).
- **SEO:** a `<meta>` tag is found whatever the case of its `name`, as HTML treats it: `<meta name="Description">` no longer reports "Missing meta description". The same holds for `viewport`, `robots`, `twitter:*`, `theme-color`, `color-scheme` and `generator`.
- **SEO:** page health reads `loading="Lazy"`, `fetchpriority="High"`, `rel="Preload"` (also as one of several tokens), `.SVG` image files and `JavaScript:` links whatever their case: they no longer count as images without lazy loading, an LCP image without `fetchpriority`, fonts without preload or images without `srcset`, and a `JavaScript:` link counts as not crawlable. The site profile recognises `NOINDEX` in the robots meta tag.
- **Mobile:** the viewport content is read whatever its case and with spaces around `=` (`Width = Device-Width`, `user-scalable=NO`), and an element with `role="Button"` counts as a touch target.
- **Performance:** a `<script type="Module">` no longer counts as render-blocking.
- **Accessibility:** the browser probes match a `role` in any case, as Chrome does (`role="Dialog"`): dialogs and consent layers, landmarks, buttons, menus and the two-dimensional content of the overflow check.
- **Accessibility journey:** a link with `target="_BLANK"` is left out of the in-page navigation walk like one with `_blank`.
- **SEO:** `missing_compression` no longer fires on a compressed page whose document comes from the browser cache (e.g. with `Cache-Control: max-age=86400`) (#1323). The header probe lost `Content-Encoding` to reqwest's own gzip decoding and relied on the browser's transfer size alone; it now decodes nothing and asks for `gzip, br, zstd` itself.
- **SEO:** the other host variant (www or apex) is probed once instead of twice (#939). A variant that served content without redirecting raised both `seo.technical.www_no_redirect` and `seo.page_health.www_not_consolidated`; the page-health finding, its probe and the JSON field `seo.page_health.www_consolidation` (and its side-check id) are gone. `www_no_redirect` now follows redirects that stay on the variant's own host, relative ones included, asks again with `GET` when `HEAD` is refused, and also reports a variant that answers with an error status or redirects to a third host, naming the status. The PDF's www row shows the variant and its status.
- **Accessibility:** `html-content-model` counts only content-model violations among a structural container's own children (Refs #579). A defect further down, such as a `<source>` without `srcset` in a `<picture>` inside an `<li>`, was counted as a violation of the `<ul>`; deutschebahn.com lost 16 accessibility points to 840 such `<source>` elements in a gallery. `html_conform` still reports them.
- **Accessibility:** a link whose name comes from a `<figure>` inside it, such as `<a href="/"><figure><img alt="Home"></figure></a>`, is no longer reported as `links/name-missing`. Chrome's accessibility tree leaves such a link without a name; the captured tree now carries the name accname 1.2 computes from the rendered content, so the rules, the screen-reader view and cached snapshots read it. Only this case is replaced, and a figure without text or alt still fails. kth.se rose from 47 to 100 accessibility points and its screen-reader verdict no longer lists a control without name; auto-birne.de rose from 42 to 80.
- **Batch:** crawl depth and inbound links match a page under the URL it was requested at and the URL it redirected to. A sitemap of `http://` URLs that redirect to `https://` listed every page, the homepage included, as unreachable from the homepage.
- **Security:** the header probe sends a `User-Agent` (`auditmysite-probe/1.0`, as the other probes do). Without one, WAFs answered 403 or 404 although the browser got the page (otto.de, postbank.de, microsoft.com, hamburg.de, among others), and the security module went unmeasured.
- **Best practices:** a run with the security module but without performance (`--modules security,...`) no longer reports `best_practices` as failed with `requested_module_has_no_run_record` and no longer lowers the audit quality to partial; the library check runs in both viewport passes.
- **HTML conformance:** `html-conform` 0.9.2 (with `a11y-report` 0.31.6): `input[list]` pointing at an existing `datalist` and `headers` naming an existing `th` are no longer reported as `assertion.elements.input-list-ref` and `assertion.tables.headers-ref-th` (#1306, casoon/barrierlab#324). New: `assertion.elements.input-list-type` reports `list` on an input type that does not allow it, such as `checkbox`.
- **Accessibility:** the shared rules come from `a11y-rules` 0.31.8 (was 0.31.5). `inert/dialog-inert` reports only an open `<dialog open>` that is `inert`; a closed `<dialog>` or `role="dialog"` with `inert` is an overlay at rest and passes, and the review finding for `role="dialog"` is gone. `landmarks/content-outside` ignores content in an `inert` subtree. `aria/required-children-missing` accepts the submenu next to a menu item in a `menubar` or `menu` and no longer treats loose text as an empty container. "Start" is no longer a generic link name for `links/generic-name` and `links/purpose-link-only`. `motion/reduced-motion-ignored` accepts a `prefers-reduced-motion: reduce` guard that reaches the moving element through another of its classes.

### Security

- **Dependencies:** `serde_json` 1.0.157 fixes RUSTSEC-2026-0649, RUSTSEC-2026-0650 and RUSTSEC-2026-0659. Every dependency is at its latest release, including `chromiumoxide` 0.9, `reqwest` 0.13 and `runemark` 1.0.

## [2.3.0] - 2026-11-28

### Breaking

- **Release:** 2.3.0 carries breaking changes inside the 2.x line, as 2.1.0 and 2.2.0 did: six experimental modules leave the default library build, the Rust API is declared unstable, two rules are reported under another criterion, two SEO findings are gone, and the JSON gains members. No rule is renamed and the finding id derivation is unchanged (`FINDING_ID_SCHEME` stays 1), so a 2.2 findings baseline is still accepted; the two SEO findings `seo.meta.canonical` and `seo.meta.lang` no longer exist, which a baseline reads as fixed. Every break is listed here and in one table, old to new, in the [2.2 to 2.3 migration guide](https://casoon.github.io/auditmysite/docs/guides/migration-23/).
- **Accessibility:** `frames/name-missing` and `images/server-side-map` are now reported under the criterion of the shared rule: 4.1.2 (was 2.4.1) and 2.1.1 (was 1.1.1), both level A (Refs #1119). Rule ids and finding ids are unchanged; the server-side image map finding is titled "Keyboard (Server-side Image Map)" and links to the Keyboard page. Cached results are misses, as the rule set changed.
- **Build:** the six unvalidated `--experimental` indicators (ux, journey, ai-visibility, content-visibility, source-quality, commerce) and the add-to-cart and quantity-stepper journeys sit behind the new Cargo feature `experimental`, off by default, so a default build does not compile them (Refs #1117). The CLI re-enables them with `cargo install auditmysite --features experimental`, a library consumer with `auditmysite = { version = "2.3", features = ["experimental"] }`; behaviour with the feature on is unchanged. Without it `--experimental <name>` stops with a message naming the feature, and a library build lacks the `ux`, `page_flow` analysis, `ai_visibility`, `content_visibility`, `source_quality` and `commerce` modules and their crate-root re-exports (`analyze_ux`, `analyze_journey`, `analyze_journey_with_dom_check`, `analyze_ai_visibility`, `analyze_content_visibility`, `analyze_source_quality`, `UxAnalysis`, `JourneyAnalysis` and the matching result types), the `AuditReport` fields `ux`, `journey`, `commerce` and `experimental` with `with_ux` and `with_journey`, the `ai_visibility`, `content_visibility` and `source_quality` fields of the discoverability section, and `ExperimentalIndicators`; `pages[].experimental` stays an optional JSON member, and the JSON of a default CLI run does not change.
- **JSON:** `schema_version` stays `2.2`. `execution.frames.audited[].gap` (`dom_unsettled`, #1180) is a new member of an object the 2.2.0 schemas close (`additionalProperties: false`), so a consumer that validates a 2.3.0 report with an unsettled frame against the 2.2.0 schemas rejects it; the audit quality of such a report is `partial` with the reason `unsettled_frames:N`. Validate against the schemas in `docs/` of 2.3.0. `findings[].observed_roles` (#1170) is additive in an open object. `findings[].contract.outcome` takes two new values, `policy` (a deliberate operator setting such as AI or archive crawlers blocked in robots.txt) and `hint` (an optional optimization), which the closed enum of the 2.2.0 schema rejects (#1269); neither deducts from a score, and the findings of a recommended schema.org property move from `fail` to `hint`.
- **Library:** the Rust API of the crate carries no stability promise; only the CLI and the JSON report (its schemas) are stable. The curated entry points in the API reference are maintained but can change in a minor release, announced here under **Library:** (#940).
- **npm:** the `npx auditmysite` wrapper package (`packages/npm`) and its publish workflow are gone; it was never published to npm, so no registry consumer is affected. auditmysite ships as the release binaries, the container image and `cargo install auditmysite` (Refs #928).
- **SEO:** a missing canonical link and a missing `lang` attribute are reported once (Refs #939). The `seo.meta_issues[]` entries with `field` `canonical` and `lang` are gone from the JSON, as are the findings `seo.meta.canonical` and `seo.meta.lang` (they were references without score cost; a `--baseline` that lists them reads them as fixed); `seo.technical.issues[]` keeps `no_canonical` and `no_lang`, where the SEO score charges them, and `document/lang-missing` stays the accessibility finding. Scores are unchanged.

### Added

- **CLI:** `auditmysite compare <OLD.json> <NEW.json>` compares two audit reports offline (#1235): score movement per module, findings resolved, new and unchanged by their stable ids, and the verdict change, as table, JSON or a short PDF (`--format`, `-o`, `--lang`). Exit code 2 when the new run is worse, 3 for malformed input or another finding id scheme. Batch reports are compared per URL present in both. The JSON schema is `docs/json-compare.schema.json`.
- **Report:** `--report-level quick` writes a three-page quick report (cover, check status, verdict, the three top findings, next step) (#1233). `executive` stays the management report (five to six pages). Files for `quick`, `executive` and `technical` carry the level in their name (`...-single-report-quick.pdf`); the standard report keeps its name.
- **Report:** `--also-report-level <LEVEL>[,<LEVEL>]` renders further PDF levels of a single-page report from the same audit run (Refs #1260), e.g. `-f pdf --report-level executive --also-report-level quick,technical`. No second audit and no second lab measurement runs, so every level shows the same scores; separate runs differ by measurement noise (e.g. 71 and 70 performance points). With `-o report.pdf` the extra files are `report-<level>.pdf`, otherwise they use the default name of their level; `--per-page-reports` writes them per page. A batch overview ignores the option with a warning.
- **Report:** the first summary page has a check-status block (#1229): the automated finding score, confirmed violations, heuristic warnings, points to confirm manually and the criteria with automated approaches, with the line that full WCAG conformance is not demonstrated by an automated run.
- **Performance:** `--perf-runs` defaults to 3 for a single URL (1 for batches) and the headline vitals are the median of the runs (#1231). The JSON gains `performance.runs`, `performance.stability` (`stable`, `unstable`, `single_run`) and a `spread` (min, median, max) per metric; a run counts as unstable when the LCP varies by more than 25 %. A single-URL audit makes nine throttled page loads instead of three.
- **SEO:** headings are read three ways (visible text, accessible name, raw extracted text) and four findings say where they differ (#1272): heading text only in `aria-label` while the visible text is `aria-hidden` (`heading_aria_label_only`), visible text that differs from the accessible name, a heading split into single-character elements, and an H1 that shares no term with the title or meta description.
- **SEO:** structured data is checked against the schema.org vocabulary (unknown type or property, a property on the wrong type, a value of the wrong type), geo coordinates against the address country and postal code region for DE, AT and CH, and `sameAs` for external authority or business profiles; an organization without `@id` gets a hint (#1271). Vocabulary and geo errors deduct from the SEO score. LocalBusiness subtypes such as `Dentist` or `LegalService` count as local businesses, and the batch report finds name conflicts of organizations without `@id` by shared telephone, address or URL and lists the organization entities.
- **SEO:** robots.txt is evaluated for the audited URL, including partial blocks, and `/llms.txt` is fetched and checked (#1270). A block that stops search engines is a finding; blocked AI training, AI search, user-triggered AI fetch and archive crawlers are reported as operator policies (`outcome: policy`), a missing or empty `/llms.txt` as a hint. The PDF lists the policies in their own panel without score deduction (#1269), and the batch report shows the domain's crawler access once.
- **PDF:** the page screenshot and the evidence crops carry alternative texts naming the audited URL, or the selector and viewport (#1234). `docs/reference/pdf-ua-check.md` records a structural check of the report PDFs (veraPDF PDF/UA-1 profile: no failed check on the 2.3.0 smoke files); it is no conformance claim.

### Changed

- **Pages:** the project site uses the current shared theme (0.18.0).
- **Dependencies:** `web-checks` 0.10.0. The robots.txt bot classes follow the operators' current documentation: ClaudeBot counts as AI training (was mixed), ChatGPT-User as AI citation, Google-Extended as mixed, Applebot and GoogleOther as search engines, AI crawlers from 2025/2026 are recognised, and user-triggered AI fetchers and web archive crawlers are classes of their own, so the robots policy label and AI-blocking flags of a site can change. A comment line no longer ends a `User-agent` group, end-of-line comments are stripped and an empty `Disallow:` blocks nothing (RFC 9309). The JSON-LD profile `web_site` recommends `alternateName` instead of `potentialAction` (Google retired the sitelinks search box in November 2024), so a WebSite node without `alternateName` is now a review item.
- **Report:** the key measures, the action table and the finding cards name the element kind and the reach for findings of a missing accessible name or label (Refs #1170): "Link without an accessible name, on all 5 audited pages" instead of "Form control, link, or button without an accessible name"; mixed kinds keep the rule title, the JSON `title` is unchanged. The additive `findings[].observed_roles` tallies the AX roles over all occurrences of those findings. The reports tell each finding once in full outside the technical part (Refs #1171): the single report's key measures are one line each (id, title, reach, priority), and its root-cause table and action-plan cards are one analysis section: one card per finding (reach, problem, impact with its evidence status, fix, priority, finding id) under the recurring element pattern it sits in, findings without one last under "Other findings"; the batch report merges the most frequent issues, template causes, top actions and action plan into one section "Recurring problems and actions" with one card per root cause (reach, cause and its confidence, problem, impact with its evidence status, fix, finding id), lists the five lowest and five highest ranked URLs and moves the full ranking to the technical appendix, and names the most important findings in one line each in its status section. The dominant problem named in the German summary uses the German rule title. Apart from `observed_roles` the JSON is unchanged.
- **JSON:** the schema descriptions of `fail_url_count`, `failed_url_count` and `coverage.failed` and the output contract say what each counts: audited URLs by their own verdict (`fail_url_count`, `warn_url_count`, `passed_url_count`, and the deprecated alias `failed_url_count`) against audits that failed technically (`coverage.failed`, `errors`), which have no verdict and enter no average (Refs #1213). No field is renamed or changed.
- **Report:** the batch PDF names an audit caveat in one plain sentence in the run language, with the plain names of the missing checks, instead of the English message with the internal check ids; the rating note no longer calls the grade a "Bandlabel"; the page tables label what they count ("Critical/high (findings)": findings grouped per page, not occurrences) (Refs #1213).
- **Pages:** the project site uses the current shared theme (0.19.0).
- **Report:** the headline verdicts no longer contradict each other (Refs #1208). The accessibility verdict "significant barriers" no longer claims "structural backlog" (a claim about distribution that the "Problem profile: isolated" next to it contradicted); the problem profile now says in its title that it describes the distribution across the modules and, for an isolated profile with weak modules, that no module is below 40 points. In the batch report the status headline states what the WCAG check found on the audited pages ("No WCAG violations were found automatically on the 5 audited pages", "… on all 5 audited pages", "… on 2 of the 5 …"), so a finding of another module (HTML, SEO, security) never decides it. PDF and table text only; JSON is unchanged. A pure check (`verdict_profile_contradiction`) fails for contradictory verdict and profile pairs.
- **Report:** the single report's table of contents moves directly behind the first summary page (verdict, rating, problem profile) instead of after the whole management summary (page 6 of a technical report); the quality profile, weightings and risks follow it. The batch report already carries it on page 3, directly behind the audit frame (Refs #1210).
- **Report:** the single report tells a finding once in full (Refs #1209). The evidence entries of the developer part (the buckets "systemic" and "local") no longer repeat the problem, impact, fix, priority strip and cause text of the analysis card; they carry the finding id, the rule, the implementation priority, the detection metadata, the expected effect and the occurrences, so the entry after the card is evidence, not a second telling. The cause paragraph and the reading note of the pattern table are gone from the entries, which removes the pages that held only them. The report invariant test now treats only the appendix as evidence level and fails when one finding id is rendered in full in more than one analysis component. The JSON is unchanged.
- **Report:** the single report names the element, the check after the fix and the first step (Refs #1211). Where a finding's selector is shared by several elements (a bare `a` over seven links), its occurrences carry the element's HTML excerpt (link target, class, name) and a DOM path of up to three ancestors, and occurrences with different excerpts stay separate examples instead of collapsing into one (JSON: `occurrences[].html_snippet` and an `ax_tree` evidence `dom_path` on these, up to five distinct examples; a unique selector is unchanged). The examples of an entry are labelled with their count ("3 examples of 7 occurrences") and stand once as snapshots, without a table of the same rows beside them. Each analysis card has a row "Check after the fix", derived from the rule (accessible name, contrast, text alternative, headings, landmarks, language, ids, keyboard, ARIA, structure, forms, layout, validator, headers, SEO, otherwise an audit rerun) and, where the check applies to each occurrence, the count of the others to check the same way. The management summary opens with one sentence of result and first step: the confirmed WCAG occurrences and how many are critical or high, then the first key measure by its title and reach. Shorter: the pattern table of an entry (counts of the stored sample only, while the card names the recurring pattern with its full count), the Elements row beside the identical Occurrences row, the "location" of a screen-reader finding that was only an accessibility-tree number, the finding rows of the appendix's audit data (the cards carry them) and the separator page before part 3.
- **Report:** the batch PDF is an overview (Refs #1212). The overview page answers how the pages score, what repeats and which page deserves a single report, by an explicit rule over distinct finding types weighted by severity (`docs/PDF_REPORT_CONTRACT.md`); the page comparison, compact cause cards and a technical part with the method follow. Per-page detail chapters (URL matrix, content and sitemap detail, consistency detail, asset tables) move to the report level technical; a five-page sample of casoon.de takes 9 pages instead of 16, one of inros-lackner.de 10 instead of 19. Nothing is removed from the JSON report.
- **Report:** the appendix list of all violations aggregated by rule is gone from the single report below the technical level; the findings are in the JSON and in their cards. The appendix keeps the audit data table and the note on the JSON report.
- **Accessibility:** a page with an open critical finding keeps a score gradient below its cap (#1226). The score before the cap is mapped into the band below 49 (`raw` up to 15, then `15 + (raw - 15) * 34 / 85`), so pages with different finding profiles no longer all show 49; the verdict and the cap itself are unchanged. The cap is applied once to the 70/30 mobile/desktop blend over the findings of both viewports, so a critical barrier in one viewport bounds the page; `viewport_scores.{desktop,mobile}.accessibility` are now the values before the critical cap (#1242). Scores of pages with a critical finding move down.
- **SEO:** the SEO score deducts for the findings of the page-health checks (critical 12, high 8, medium 4, low 0; each type once, at most 20 in total) (#1227). A score of 100 needs no open finding of medium severity or higher. A missing web-app manifest is a review item and no SEO defect. `EVALUATION_VERSION` is 9.
- **Report:** the problem profile derives from severity, reach and detection confidence (#1228): it is never "punctual" with three modules below 75 or one below 60 next to another below 75. The batch project risk is "high" only for severe findings on at least half of the audited pages; recurring medium rules give "medium".
- **Batch:** with `--max-pages`, the pages are chosen across URL templates (language, section, depth, file type) instead of the first N of the sitemap (#1230). `--sample-strategy first` keeps the old behaviour; `--sample` is an alias. The batch report no longer derives a consistent navigation (WCAG 3.2.3) from its mere presence on several pages: it says that order and content were not compared.
- **Report:** wording review (#1232): 24x24 CSS pixels is named as the WCAG 2.2 AA minimum for touch targets and 44x44 as an ergonomic recommendation; skipped heading levels and several `h1` are structure hints; tracking signals, observed data transfers and a legal assessment are kept apart; the screen-reader section says it analyses the accessibility tree and is no test with assistive technology; the visibility module is called "Technical findability and content structure"; savings of CSS minification are labelled as estimates. The TTI is labelled as derived and the DOM-size note says the limits count DOM nodes.
- **SEO:** a missing web app manifest is an optional PWA recommendation, not an SEO issue (#1258). It stays a Low review finding with no SEO score deduction and no verdict effect (rule id and finding id unchanged), reads "Optional: ... only relevant if the site should be installable" and appears in the PDF SEO section as a separate optional note, no longer in the technical SEO issues table or the measure ranking.

### Fixed

- **Report:** the summary and the appendix no longer state two unlabelled numbers for the automated WCAG criteria (29 on the summary page, 30 in the appendix, #1256). The 30 are the A/AA criteria the tool supports, the 29 those of them evaluated on this page in this run; both are now named and stated alike: the status block reads "N of M supported A/AA criteria evaluated in this run", the appendix scope text "supports automatic checks for M of ~55 ... N of them were evaluated in this run". Both counts come from one source each (`coverage_stats()` and `AccessibilityScorer::executed_aa_criteria`); `summary.wcag_coverage.automated_criteria` in the JSON is the supported count, now documented as such in the schemas.
- **Accessibility:** text whose card tree lies more than six levels below a section with an image and a semi-transparent overlay is no longer measured against the page background (#1194). The check for painted siblings (an absolutely positioned image or overlay over the text) stopped six ancestor levels up, so a light text on a dark gradient overlay over a not-yet-loaded lazy image was reported as `contrast/text-insufficient` at about 1.6:1; it now walks up to the first opaque background, and such text is measured on what is painted behind it.
- **Accessibility:** a fully transparent sibling (`opacity: 0`, such as a hover glow or a header backdrop pseudo-element that fades in later) no longer counts as a layer behind the text: the contrast of text beside it is measured against the background of its ancestors instead of being left as `contrast/text-undetermined` (Refs #1194).
- **SEO:** `seo.page_health.http1_only` no longer fires on sites that serve HTTP/2: the header probe now offers HTTP/2 in its TLS handshake, where before it could only ever negotiate HTTP/1.1 (#1191).
- **Accessibility:** a frame that keeps rendering after its DOM was captured is captured again before its DOM rules run (#1180). Per frame and viewport, the frame pass compares the elements of the frame's accessibility tree with its DOM capture; when the tree has elements the capture lacks, it captures the frame's DOM and layout again (a pause of 0.25 s before each, 3 s in all) until nothing lags any more. A frame that does not settle in that time is still audited, but listed with `gap: "dom_unsettled"` in `execution.frames.audited[]`, and the audit quality is `partial` (`unsettled_frames:N`, collection gap `frame_dom_unsettled`). Runs without a mismatch make no further call. Before, the late content of such a frame (a social-media wall) was missing from the contrast and link-colour findings of one viewport, so the same page scored differently between runs. Details: [output contract](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/).
- **SEO:** hreflang and JSON-LD are judged by `web-checks` instead of by a regex and flags in the page script (Refs #1120). A code such as `de-de` or `zh-Hant-TW` is no longer reported as `hreflang_invalid` (BCP 47: case-insensitive, optional script and region). A page that names itself only as `x-default` now gets `hreflang_no_self_reference`, as `x-default` is no language version. A page with `@graph` and a schema.org `@context` at the root no longer gets `jsonld_invalid`; a block counts as invalid when it is no JSON, has no schema.org `@context`, a node without `@type`, or an empty or malformed `@graph`.
- **Security:** the security score is 100 minus the deductions; the HSTS bonus (+5, +3 with subdomains, +2 with preload) is gone (#1222). A present HSTS header no longer cancels the deduction of an unrelated weakness such as a Content-Security-Policy finding, and a missing HSTS header is deducted as its own finding anyway. Sites that were held at 100 by the bonus now show the deduction; the score breakdown in the report has no bonus row.
- **SEO:** the custom-404 probe follows redirects and judges the final status (#1223). A redirect from a domain variant to the canonical host that ends in 404 or 410 is no longer reported as `custom_404_invalid_status`; a redirect that ends in 200 is still reported.
- **Report:** the lead sentence of the visibility and user-understanding section names only what was measured in the run (#1224). When trust signals or AI readability were not measured, the lead no longer praises them next to the line that says they were not measured.
- **Report:** the Speed Index is labelled as an approximation ("Speed Index (approximation)", "Speed-Index-Näherung") and its explanation states the formula 0.35 × FCP + 0.65 × LCP (#1225). The JSON member `speed_index` is unchanged.
- **Report:** the score-driver row of a module whose wording band was lowered by open findings says "Open findings limit the rating"; it says "severe" only when a Critical or High finding is open. Before, a single medium CSP finding produced "Open severe findings limit the rating" for the security module.
- **Performance:** the DOM node count is counted in the audited document instead of read from the CDP `Nodes` metric. That metric also counts the detached documents of earlier loads in the same tab, so it grew with every reload: a 2,900-node page read 8,710, and three measurement runs read 26,098. `vitals.dom_nodes`, the DOM-size penalty and the DOM findings now follow the page, whatever `--perf-runs` is.
- **Report:** the overall accessibility value is explained when the score cap lowers it. Where the cover strip showed 88 (desktop), 88 (mobile) and 44 "70/30 weighted", it now says "70/30 weighted (88), capped" and the explanation and the raw-data line name the weighted value and the cap.
- **Report:** the quick and management levels no longer point to an appendix they do not contain (#1259). The check status ("manuell prüfen (Anhang)"), the zero-risk statement and the note of an insufficient run now refer to the standard report at these levels; the standard and technical levels keep the appendix wording.
- **Batch report:** the navigation consistency block no longer states that main navigation and skip link are present on every page when one of them was recognised on none (0 of 5 pages); it names the pages without it.
- **Performance:** the DOM-size penalty, the performance findings and the report's guideline values (800 / 1,500) compare the number of elements, the unit of Lighthouse's DOM-size audit, instead of all nodes (Refs #1254). The new JSON member `vitals.dom_elements` is `document.querySelectorAll('*').length`; `vitals.dom_nodes` stays as additional information (text and comment nodes included) and no longer enters a rating. Without an element count there is no DOM-size penalty. The performance note and the PDF rows say "DOM elements" and name the node count separately; scores of pages with many text nodes rise.
- **Mobile:** the finding for touch targets below 44x44 px is `Low` at any count (was `High` from 20 targets, `Medium` from 5), so a Mobile score of 100 no longer sits beside a HIGH finding and the unscored recommendation no longer ranks among the key measures (Refs #1257). The finding is an ergonomic recommendation that no score charges (WCAG 2.5.8, 24 px, is charged in Accessibility); score, counts and wording are unchanged.
- **Batch report:** the average accessibility score is shown with one decimal (`99.8`, German `99,8`) where rounding would print 100 although the mean is below 100 (#1255). Five pages at 99, 100, 100, 100, 100 read "100" next to open violations on the cover, the grade card, the module table, the verdict sentence and the terminal table. The JSON `summary.accessibility_score` stays an integer; the new optional member `summary.accessibility_score_mean` carries the unrounded mean. Grade, band and verdict are unchanged.
- **Batch report:** the navigation consistency rows say "not recognized" instead of "missing" when the main navigation or skip link was found on no page or only some: the check reads the accessibility tree of the audited view, where a menu behind a menu button is hidden (inros-lackner.de has a `<nav>` that the mobile view hides).

## [2.2.0] - 2026-11-24

### Breaking

- **Release:** 2.2.0 carries breaking changes inside the 2.x line, as 2.1.0 did: rules move to the shared barrierlab rules, so rule ids, finding ids and `[rules]` filters change, and the JSON gains members in objects the 2.1.0 schemas close. Every break is listed here and in one table, old to new, in the [2.1 to 2.2 migration guide](https://casoon.github.io/auditmysite/docs/guides/migration-22/).
- **Accessibility:** the tree rule `image-alt` is retired (#1181), so every image is reported by one rule: `<img>` by `images/alt-missing`, `<svg>` by `svg/name-missing`, any other element with `role="img"` by `images/role-img-name-missing` (1.1.1). Its two exceptions are gone with it, as ACT 23a2a8 has neither: an empty `aria-label` no longer marks an image decorative, and an image-role icon inside a named link or button is reported. Gone with it are its reports of SVG elements, which belong to `svg/name-missing` (Refs #1165: in an iframe whose content renders after its `load`, such as basf.com's newsroom frame, each unnamed `<svg>` was a High `image-alt` failure, 15 per viewport). The `image-alt` finding id no longer appears, so a findings baseline reads it as fixed (see [finding id stability](https://github.com/casoon/auditmysite/blob/main/docs/OUTPUT_CONTRACT.md#finding-id-stability)); `image-alt` in `[rules]` (`disabled`, `enabled_only`, `ignore`) now applies to `images/role-img-name-missing`, the `<img>` elements it also reported are `images/alt-missing`. Images generated by CSS (`::before { content: url(…) }`) were reported by `image-alt` at the selector `document`; no rule checks them now (casoon/barrierlab#273).
- **Accessibility:** an unnamed element with `role="img"` that is neither `<img>` nor SVG is reported by the new shared rule `images/role-img-name-missing` (1.1.1, ACT 23a2a8), an unnamed meter or progress bar (`<meter>`, `<progress>`, `role="meter"`, `role="progressbar"`) by `names/indicator-name-missing` (1.1.1), both instead of `names/required-missing` (4.1.2), which keeps the widget roles (barrierlab `a11y-rules` 0.31.1, #1181). Both count in the images area of the score instead of ARIA, and neither is a blocking control in `summary.management_risks`. The rule id of these findings changes, so their finding ids change: a `--baseline` written before reads them as fixed under `names/required-missing` and new under the new ids (see [finding id stability](https://github.com/casoon/auditmysite/blob/main/docs/OUTPUT_CONTRACT.md#finding-id-stability)); a `[rules]` entry naming `names/required-missing` does not reach these elements any more and needs the new id.
- **Accessibility:** a `<video>` without a `<track kind="captions">` or `kind="subtitles"` is reported by the shared rule `media/video-captions-missing` (1.2.2): one review per video instead of the page-level untested note of `video-caption`, no score cost; a muted video without `controls` and a video under `aria-hidden` are left out, and a `<track>` without `kind` counts as subtitles (#1182). `video-caption` keeps what needs the browser: whether a present caption track's file loads same-origin as a caption file, and third-party players (YouTube, Vimeo), now also next to verified tracks; it no longer reports videos without a caption track, so no video is reported by both. The no-track case changes rule id, so its finding id changes and a `--baseline` written before reads it as fixed under `video-caption` and new under `media/video-captions-missing`; a `[rules]` filter on `video-caption` also reaches `media/video-captions-missing`.
- **Accessibility:** `description-duplicates-name` is now the shared rule `names/description-duplicates-name` and a review instead of a 4.1.2 failure: no score cost, no WCAG occurrence; the rule id changes, so its finding ids change and a `--baseline` written before no longer matches them, while a `[rules]` filter on the old id still reaches it. Contrast below the threshold inside an `aria-hidden` svg illustration is a review (`contrast/text-undetermined`) instead of a failure (`contrast/text-insufficient`) (barrierlab `a11y-rules` 0.31.0, #919, #1112).
- **JSON:** `schema_version` stays `2.2`, but objects that the 2.1.0 schemas close (`additionalProperties: false`, or an enum) gain members, so a consumer that validates a 2.2.0 report against the 2.1.0 schemas rejects it: `summary.top_actions[].score_gain`, `audit_scope.measurement_profile.accept_language` (profile `version` 4), the counts `violation`, `review`, `not_testable` and `not_applicable` of `pages[].principle_coverage.*`, and the reason `not_loaded` in `execution.frames.skipped[]`. Validate against the schemas in `docs/` of 2.2.0; the changes themselves are the entries of this release below.
- **Report:** every finding carries its origin (Refs #1109): `findings[].origin` is `first_party`, `same_site_frame`, `cross_origin_frame` or `mixed`, `findings[].providers` names the known third-party providers (`web-checks` provider list) of the cross-origin frames it sits in, and occurrences inside a frame carry `origin` and `provider`. The PDF finding card and the batch top-issue card show a neutral label ("Third-party frame (provider X), fix at the provider"), the provider once per finding, not once per URL. Attribution only: scores, grades, verdicts and finding ids are unchanged; the measurement ([record](https://casoon.github.io/auditmysite/docs/reference/third-party-scoring-measurement/)) does not support a separate weight, so scoring stays unchanged. Cached results are misses (cache `fmt` 37). Details: [output contract](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/#finding-origin-1109).
- **Report:** an action states its simulated accessibility score gain instead of "Score effect not quantified" (#1169): `summary.top_actions[].score_gain` (`accessibility`, `basis`, `capped_at`) is the score recomputed without the rule's violations minus the current score, per page or as the effect on the batch average, marginal and not additive across actions. The PDF prints it under "Expected effect" and in a "Score effect" column of the batch top actions; non-accessibility actions stay "not quantified". Details: [score_gain](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/#score-gain).

### Added

- **report-lint:** `top_action_finding_resolves`, `root_cause_id_resolves` and `root_cause_url_resolves` (all high) fail a report whose `summary.top_actions[]` or `summary.root_causes[]` point at a finding, pattern or page that is not in the report; [Reports](https://casoon.github.io/auditmysite/docs/guides/reports/#report-lint) lists every check (Refs #1168).

### Changed

- **Accessibility:** barrierlab `a11y-rules`, `accname`, `a11y-dom` and `a11y-report` 0.31.1, `style-cascade` 0.4.0 and `html-conform` 0.9.0 (#919, #1112, #1181); the rule moves are under Breaking. Contrast measured under `opacity` below 1 names the opacity in the finding text and carries `opacity`, `effective_foreground` and `state_dependent` as evidence; the single-report PDF shows them per occurrence and the batch PDF card lists the opacities. `tables/header-missing` fails (F91) when the first row is bold `<td>` cells (`<b>`, `<strong>`) above further rows and the table has no `<th>`. `focus/indicator-missing` stays a review: the browser-measured focus pass does not establish that the author removed the outline.
- **Accessibility:** `video-caption` reports a video whose caption and subtitle tracks all fail on the page origin (no `src`, an error status, or an answer that is no caption file) as a review instead of an untested note, the same as a missing track; the finding names those videos and has no score cost (Refs #1182). A track on another origin or beyond the check budget and third-party players stay untested; a server that refuses `HEAD` is asked again with `GET`. Like `media/video-captions-missing` since `a11y-rules` 0.31.1, it counts a `<track>` without `kind` as a subtitle track (HTML missing value default) and an invalid `kind`, empty or with spaces included, as metadata; keywords match ASCII case-insensitively without trimming, so a video is judged by exactly one of the two rules.
- **CLI:** `--accept-language <TAGS>` (or `[audit] accept_language`) sets the languages the browser sends as `Accept-Language` and reports as `navigator.languages`, default `en-US,en`, so a reference run can be pinned (#1110). The list is stored in `measurement_profile.accept_language` (profile version 4) and is part of the cache signature and the replay identity. It is not the report language (`--lang`). Details: [feature reference](https://casoon.github.io/auditmysite/docs/reference/features/).
- **CLI:** the crate description, `--help` and the README no longer call the tool "resource-efficient" or "fast"; they state what the head-to-head run measured instead (#1041).
- **Library:** `seo::technical::TechnicalIssue` and `seo::PageHealthIssue` are replaced by one `seo::SeoIssue` (same JSON; the page-health severity is now the `Severity` enum instead of a string; Refs #939).
- **Pages:** the project site uses the current shared theme (0.17.0).
- **Pages:** the start page is built from the shared theme's content blocks (stat band, split sections, showcase, audience list, trade-offs) instead of a card grid with page-local styles; the WCAG coverage numbers come from `docs/PARITY_CONTRACT.jsonc`.
- **Report:** `pages[].navigation.accept_language` records the `Accept-Language` header the main document's request carried, next to the requested and final URL, redirect chain and `pages[].consent` that were already there, so a reader can see why two runs of a page that redirects by language differ (#1110). Details: [output contract](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/).
- **Report:** the nine manual-check rules (`manual/*`) and the hint-only rules whose title claimed a defect are titled as a check prompt ("Check that gestures have a single-pointer alternative"), and the `manual/*` user impacts are conditional; finding ids are unchanged. Texts of `forms/no-submit` and `keyboard/focusable-no-role` corrected against the detection; five hint-only schema rule pages are no longer classed "automatic" (Refs #1013).
- **Report:** the texts of 80 more rules are checked against the code that emits them and rewritten where they were wrong or too terse (Refs #1013): `technical-impact`, causes and notes of the image, list, table, heading, landmark, form, ARIA, name, focus, zoom and display rules name the markup the rule matches and what follows for assistive technology. `image-alt`, `html-has-lang`, `video-caption`, `motion/reduced-motion-ignored` and `modern-attribute-misuse` had described another case. The finding title of six rules changes in JSON `title`, PDF and table (German alike): `video-caption` (Missing captions for videos to Check captions of videos), `modern-attribute-misuse` (Broken dialog or popover control to Open popover or menu without a name, or marked inert), `aria/reference-missing` (Empty reference in an ARIA relationship attribute to ARIA reference without a target), and `forms/instructions-missing`, `forms/required-unmarked` and `forms/group-name-missing` (all Missing form labels to Missing input instructions, Required field not marked as required and Form group without a name). Finding ids do not change.
- **Rules:** the `keyboard/hidden-focusable` rule page and contract describe the open-modal case: a focusable element hidden with `aria-hidden` behind an open modal dialog (`aria-modal="true"` or an open `<dialog>`) is a review, as with axe `focusable-modal-open`, while one inside the modal stays a violation; a detection corpus case covers both (Refs #920).
- **Contributors:** `reference_sites_test` audits a page outside its band a second time: back in the band it is listed as unstable with the rule ids that differ between the runs, outside in both runs it is a deviation (#1110). Details: [development guide](https://casoon.github.io/auditmysite/docs/guides/development/).
- **Contributors:** GitHub issues are the only tracker (Refs #1121). Comments, tests and docs no longer point to local plan files; the reason stays in the comment, the issue number replaces the pointer where one exists. Client names are gone from comments, docs and test fixtures, and the lessons of three fixed defects are in [Lessons](https://casoon.github.io/auditmysite/docs/reference/lessons/).
- **Contributors:** the detector mutation check runs in eight shards instead of four, and the tag run skips it when a successful pre-tag QA dispatch already ran every shard on the same code (only `CHANGELOG.md`, `README.md` and `CLAUDE.md` may differ); otherwise it runs there as before. Details: [development guide](https://casoon.github.io/auditmysite/docs/guides/development/).
- **Contributors:** `scripts/mutation-check.py` also runs the mutations of `tests/fixtures/mutation_contracts/*.toml` (score computation and penalty curves, module scores and weights, the site-quality score, batch aggregation, the letter-grade bands and the `report-lint` checks), opt-in with `--code` or `--rule <id>`, so the CI shards are unchanged; each mutation has a test that kills it ([rule contracts](https://github.com/casoon/auditmysite/blob/main/tests/fixtures/rule_contracts/README.md)).
- **Contributors:** `scripts/bench-compare.py` measures auditmysite against pa11y, @axe-core/cli and Lighthouse on the same pages and the same Chrome: wall time, peak memory of the whole process tree and the overlap of the reported WCAG criteria (#1041). One measured run and the method: [Compared to typical setups](https://casoon.github.io/auditmysite/docs/reference/comparison/#speed-and-memory).

### Fixed

- **Accessibility:** a lazy-loaded iframe is audited once it has loaded (#1109). Before the frame pass, rendered `loading="lazy"` frames that still show `about:blank` are scrolled into view and waited for (3 s at most, after the performance read, so those numbers do not move). A frame that never loads is no longer judged as its empty placeholder (basf.com: `html-has-lang`, up to 15 points): it is listed in `execution.frames.skipped[]` with the new reason `not_loaded` and makes the audit `partial`; a frame without a source, with `src="about:blank"` or `srcdoc` is audited as before. Details: [output contract](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/).
- **Batch:** `sitemap_diagnostics` prints URLs in the normalised spelling (no fragment, no trailing slash except the root), not the audited one of `pages[].url`; the output contract states the rule and a test pins it (#1111). JSON values are unchanged. Details: [output contract](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/#sitemap-diagnostics-normalised-urls).
- **Browser:** a single-URL run sent `Accept-Language: en-US,en;q=0.9,en;q=0.9;q=0.8` and `navigator.languages` with the entry `en;q=0.9` (Chrome's `--accept-lang` takes a plain list and was given qualities); a batch page sent `en-US,en;q=0.9`, and the mobile pass and later reloads of every page went out without their `Accept-Language`, `DNT` and `Sec-GPC` headers (they only apply while the Network domain is enabled). Every request of the audited page now carries the configured languages and the privacy signals, in a single run and in a batch (#1110).
- **Installer:** the banner of `install.sh` says WCAG 2.2 instead of 2.1 (Refs #909).
- **Report:** the `Project risk` dimension (`summary.management_risks`, PDF risk view) counts only findings of Medium severity or higher, so Low rules that recur on every page (fonts not preloaded, static caching) no longer make a clean report "High" project risk (#1039). The values move for unchanged input; no field changes, no score, finding or verdict moves. Details in the [JSON output contract](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/#management-risks).
- **Report:** the batch content-distribution insights (thin-content share, no editorial page, marketing-dominated) state absolute counts ("1 of 5 audited pages") below ten audited URLs instead of judging a share, in both languages (#1039).
- **Report:** the batch PDF key point "critical/high occurrences on N URLs" counts the URLs that carry them, not all audited URLs, and the key points and cross-page consistency rows agree in number in both languages ("1 audited page has no H1", "1 occurrence on 1 URL"). The thin-content insight names its consequence in the English report too, and its German page type is German (#1039). The JSON is unchanged.
- **Report:** the 1.4.3 explanation names opacity as a cause of a low ratio, says that a dimmed state is measured as rendered (a dimmed scroll state stays a fail) and that text inside an `aria-hidden` svg illustration is a review (#1112, [barrierlab#261](https://github.com/casoon/barrierlab/issues/261), [barrierlab#262](https://github.com/casoon/barrierlab/issues/262)).
- **Report:** the Mobile summary no longer reads "works reliably without noticeable limitations" above a list of mobile issues (the wording and band label are capped at "Good" while issues are listed), and touch targets below 44 px are worded as an ergonomic recommendation that is not part of the Mobile score, no longer as a Mobile lever (#976). Details: [output contract](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/#module-score).
- **Report:** the principle coverage names why a criterion is not passed (#1135): per principle the PDF and `pages[].principle_coverage.*` count the criteria as passed, with a violation (`violation`), needing manual review (`review`), not testable or not run (`not_testable`) and not applicable (`not_applicable`), so "11 of 12 passed" next to no violation and score 100 explains itself. The score is unchanged. Details: [output contract](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/#principle-coverage-ratio).
- **Report:** the verdict and the problem profile no longer contradict the scores (#1131). A severe legal flag caps the verdict at "WCAG violations were found" instead of "structural backlog", which now needs three or more flagged rules (single report and batch cover, new keys `verdict-tier-violations` and `verdict-batch-violations` in `score_band_key`); the profile says "very good technical condition" only while no module is below the good band (75) and otherwise names the weak modules.
- **Report:** the risk overview and `summary.management_risks` list the conversion, SEO and trust dimensions only when findings justify them (blocking controls, an SEO finding of medium severity or higher, a critical or high WCAG finding), no longer as restatements of a module score (#1139). Details: [output contract](https://casoon.github.io/auditmysite/docs/OUTPUT_CONTRACT/#management-risks).
- **Report:** the key measures of the single report come from one ranking across all modules: severity first, then WCAG A/AA obligations, reach and leverage, so a Low accessibility hint no longer ranks ahead of a High finding such as a missing CSP or HSTS. The action-plan line "Reparaturhebel" / "Remediation leverage" is now "Reichweite der Korrektur" / "Fix reach", so it cannot read as low urgency (#1133).
- **SEO:** a heading inside a dialog or consent layer (`<dialog>`, `role="dialog"`, `aria-modal`, a known consent manager) is marked `in_dialog` and no longer counts as the page's H1 or as its first heading, so the SEO view and the keyboard journey agree that a page with an H1 only in its cookie dialog has none; the SEO heading line names such an H1 (`dialog_h1_count`, additive) (#1132).

### Security

- **Dependencies:** `url` 2.5.9 fixes RUSTSEC-2026-0592 (stack overflow in `Url::origin()` on nested `blob:` URLs).

## [2.1.0] - 2026-11-19

### Breaking

- **Release:** 2.1.0 deliberately carries breaking changes inside the 2.x line (there is no 3.0: the tool is young and its consumers are few). Every break is listed here and in one table, old to new, in the [2.0 to 2.1 migration guide](https://casoon.github.io/auditmysite/docs/guides/migration-21/).
- **CLI:** the default run is quiet and writes nothing (Refs #910). Breaking. `auditmysite URL` prints a table and exits with the verdict; it no longer writes a PDF, a JSON report and the screen-reader sidecar into the working directory. `-o report.json` writes JSON (without `-f`, the format follows the extension of `-o`: `.json`, `.pdf`, `.sarif`), `-f pdf -o report.pdf` the PDF; `-f pdf` alone still writes `<domain>-<date>-single-report.pdf` with its JSON. The screen-reader sidecar is opt-in: `--no-screen-reader-report` is replaced by `--screen-reader-report`. The report language defaults to `en` (was `de`; `--lang de` stays) and applies to the PDF and the table. An audit run asks nothing any more: the request-mode prompt and the sitemap menu for a base URL are gone (the sitemap is announced on stderr and `--prefer-sitemap` still switches to it; a bare `auditmysite` still asks for a URL, and a missing browser still asks once before the managed install). A single-URL run captures the PDF cover screenshots only when the effective format is PDF. Library: `Args::no_screen_reader_report` becomes `Args::screen_reader_report`; `Args::effective_format` follows `-o`.
- **CLI:** the maintainer tooling is out of `auditmysite`: the subcommands `plan`, `replay`, `accname-diff` and `report-lint` and the flags `--debug-typ` and `--export-snapshot` now fail as unknown arguments. They live in a second binary, `auditmysite-dev` (`cargo run --features dev-tools --bin auditmysite-dev -- <command>`), which accepts everything `auditmysite` does plus these; `[[bin]] required-features` keeps it out of `cargo install auditmysite`. Breaking for scripts: call `auditmysite-dev report-lint …` instead of `auditmysite report-lint …`. Library: `Args` loses the fields `debug_typ` and `export_snapshot` (now `Args.dev: DevOptions`, never set by the `auditmysite` CLI), `Command` loses the four variants, and `ReportLintFailOn` moves to `cli::report_lint`, next to the new `run_report_lint`. Documented in `docs/guides/development.md` (Refs #912).
- **CLI:** paired and macro flags are pruned (Refs #913). Breaking for scripts, each removed flag now fails as an unknown argument: `--performance`, `--seo`, `--security`, `--mobile`, `--html-conform` and `--stack` become one list, `--modules performance,seo,security,mobile,html-conform,stack` (aliases: `perf`; `a11y` alone runs the WCAG rules only); `--skip-performance` and `--skip-mobile` are gone (list the modules you want instead; `--modules a11y` replaces the `--skip-performance --skip-mobile` run, which already dropped every other optional module); `--force-refresh` (a fresh measurement is the default, `--reuse-cache` is the one cache switch); `--no-sitemap-suggest` (`--prefer-sitemap` stays as the one sitemap switch); `--detect-chrome` (use `auditmysite browser detect` or `browser path`); `--technician` (use `--per-page-reports -f json --modules seo,html-conform -o <dir>`; the preset also suppressed the screen-reader sidecar, which is only written on request since the default-run change). `--full` stays as the explicit spelling of the default and excludes `--modules`; `[modules]` in `auditmysite.toml` is unchanged. Library: `Args` loses the fields `performance`, `skip_performance`, `seo`, `security`, `mobile`, `skip_mobile`, `html_conform`, `stack`, `force_refresh`, `no_sitemap_suggest`, `detect_chrome` and `technician` and gains `modules: Vec<ModuleChoice>` with `Args::module_enabled`; `Args::apply_technician_preset` is removed. `PipelineConfig` is unchanged.
- **Experimental indicators:** UX, Journey, AI Visibility, Content Visibility, Source Quality and Commerce (about 14k lines, weight 0, `signal_contract.validation.status: unvalidated`, calibration set empty) run only with `--experimental <name>[,<name>]` (`ux`, `journey`, `ai-visibility`, `content-visibility`, `source-quality`, `commerce`) and are in no `--full` run (Refs #916). An indicator another one is derived from runs with it (`content-visibility` brings `source-quality` and `ai-visibility`, `source-quality` brings `ux`). Breaking, JSON/PDF/library: without the flag none of them is computed, so the PDF has no chapter for them, `findings[]` no `ux`, `journey` or `commerce` finding, `module_scores[]` no UX, Journey, AI Visibility or Source Quality entry and the Mobile/Search-experience roll-ups no input from them. With the flag, a single report carries them in one `pages[].experimental` block with their signal contracts (`commerce` has no score and so none), a batch report only the commerce roll-up in `summary.experimental`; `detail.modules.{ux,journey,source_quality,ai_visibility,content_visibility,commerce}`, `pages[].ux_score`, `pages[].journey_score`, `summary.ux_score`, `summary.journey_score` and `summary.commerce` are removed (schemas updated). The table lists them only when asked for; the add-to-cart and quantity-stepper journeys belong to `commerce` and `--check-ssr-content` needs `content-visibility`. Library: `PipelineConfig` gains `experimental: Vec<ExperimentalIndicator>` (and `runs_indicator`), `AuditReport` gains `experimental` (the audit assembly moves the results there out of `ux`, `journey`, `commerce` and `discoverability.*`), `ExtraCheckRequest` gains `content_visibility_active`. The SEO module estimates the page type for its page-to-schema fit itself (`SeoAnalysis::page_intent`, not serialized) instead of reading it from the Journey module, so SEO results do not depend on an experimental indicator. Stored snapshots are cache misses (`EVALUATION_VERSION` 7, `SNAPSHOT_SCHEMA_VERSION` 2, cache format 32). Docs: [Experimental indicators](https://casoon.github.io/auditmysite/docs/reference/features/#experimental-indicators).
- **Opt-in checks:** `--design-quality`, `--ai-transparency` (and the `ai-transparency` Cargo feature with its `c2pa` dependency) and `--dns-check` are removed, together with the `design_quality`, `ai_transparency` and `network_dns` modules, their findings and PDF chapters, and about 130 transitive crates (the crypto stack behind C2PA, `hickory-resolver`); the removed flags now fail as unknown arguments (Refs #915). Breaking, JSON/library: `detail.modules.design_quality`, `.ai_transparency` and `.network_dns`, their findings and the `design_quality`, `ai_transparency` and `network_dns` finding domains are gone, as are the `dns` collection method and the `design_quality` signal contract; `PipelineConfig` loses `check_design_quality`, `check_ai_transparency` and `check_dns`, `AuditReport.experience` the three module fields and `Args` the three flags. The `--annex bik` chapter "Images & alt text" no longer lists `design.alt_*` hints. `--full` is unaffected. Stored snapshots are cache misses (`EVALUATION_VERSION` 4).
- **Tech stack:** `--stack` (and `--full`) no longer send requests of their own to the audited host: the probes for `/wp-admin/`, `/wp-json/wp/v2/users`, `/xmlrpc.php`, `/user/login`, `/admin/`, `/administrator/` and the Next.js debug endpoint (user agent `auditmysite-stackcheck/1.0`) and their findings are gone (Refs #914). Breaking, JSON/library: `detail.modules.tech_stack` holds only `detected`; `findings`, `score`, `grade` and `audited_stacks` are removed, as are `tech_stack` findings and the `tech_stack` finding domain. `--stack` remains and enables the read-only detection of CMS and frameworks from in-page signals. Stored snapshots are cache misses (`EVALUATION_VERSION` 3).
- **Dark mode:** the standalone module is gone: its `detail.modules.dark_mode` block, PDF chapter, "Dark Mode" score entry and `dark_mode.*` findings (design-choice indicators, print and forced-colors layout, colour-vision emulation; weight 0, so no score moves). **Breaking** for JSON consumers (block, `finding.domain: "dark_mode"` and `measurement_type: "optional"` are gone; schema updated) and library users (`PipelineConfig::check_dark_mode`, `dark_mode::*`, `AuditReport::with_dark_mode`, `ModuleData::DarkMode` removed). The contrast part lives on, see Added (Refs #917).
- **JSON:** the mixed score (accessibility 40, performance 20, SEO 15, security 10, mobile 10, HTML 5) is now named "site quality (optional modules)" everywhere, and its keys follow, without an alias: `overall_score` is `site_quality_score` (`summary` and `pages[]`, single and batch, also the Studio contract, the technician index and `-f ai`), `overall_score_weight_basis` is `site_quality_score_weight_basis`, `overall_score_weight_basis_uniform` is `site_quality_score_weight_basis_uniform`, `module_scores[].contributes_to_overall` is `contributes_to_site_quality_score`, `viewport_scores.{desktop,mobile}.overall` is `.site_quality`, `viewport_scores.weighted_overall` is `weighted_site_quality`, `score_breakdown.{desktop,mobile,viewport_blended}_overall` is `..._site_quality`, the validation code `overall_score` is `site_quality_score`, and the summary feed key `overallScore` is `siteQualityScore`. `schema_version` is `2.1` (technician index `1.1`), stored snapshots and cache entries are misses (`SNAPSHOT_SCHEMA_VERSION` 3, cache `fmt` 34); no score, finding or verdict changes. Library: the matching fields and functions are renamed too (`NormalizedReport::overall_score`, `ModuleScoreEntry::contributes_to_overall`, `ViewportScoreSet::overall`, `ViewportScores::weighted_overall`, the Studio types `StudioAuditResponse`, `StudioModuleScore` and `StudioHistoryEntry`). Old-key to new-key table and the naming rule: [Output contract](https://github.com/casoon/auditmysite/blob/main/docs/OUTPUT_CONTRACT.md#site-quality-score-optional-modules) (Refs #909).
- **JSON:** the accessibility score has one set of components: the points each area cost, adding up to the headline (`100 - sum(estimated_lost_points) = accessibility_score`). `summary.accessibility_score_breakdown[].score` (the scorer re-run on one area alone, which did not add up) and `pages[].detail.accessibility_subcategory_scores` are removed, without an alias; read `estimated_lost_points` and `weight_pct`. `schema_version` is `2.2`, cache `fmt` 35; no score, finding or verdict moves. `security_category_scores` is unchanged. Old-key to new-key table: [Output contract](https://github.com/casoon/auditmysite/blob/main/docs/OUTPUT_CONTRACT.md#one-axis-for-the-accessibility-score-and-its-components) (Refs #902).
- **JSON:** the certificate (Breaking for the Studio contract too): is gone (#911). An automated check that covers part of the WCAG criteria and reports `conformance: not_determined` cannot issue anything that reads as a certificate. `decision.certificate` (`very_good` … `not_passed`) is removed from the JSON report, the batch report, the summary feed and the Studio response (`auditmysite.decision/3`, `docs/*.schema.json` updated); the verdict, its reasons and exit codes are unchanged. Read `decision.verdict` for the outcome and `summary.grade` / `accessibility_score` for the band. Cached snapshots written under `decision/2` are cache misses. The PDF has no badge, the `assets/certificates/` SVG and PNG files and `docs/zertifikat.ai` are deleted, the batch cover card shows the grade with a neutral score-range label, the single-report "Overall rating" block names the score range and the verdict instead of SEHR GUT / GUT / STABIL, and `--format table` drops its Certificate row. `report-lint` loses `certificate_matches_accessibility_score`; `pdf_certificate_traceable_to_json` becomes `pdf_score_traceable_to_json` (the accessibility score `N/100` must appear in the `--typst-source`). The validation code `certificate` is removed. The cover sentence and the score tiers still use the 90/75/60/40 bands, so "stable" can no longer sit next to a different tier name (Refs #896).
- **SARIF:** `-f sarif` is usable for GitHub Code Scanning: every result has stable `partialFingerprints`, rules carry `help`, `defaultConfiguration` and `precision`, review findings are capped at `note`, and checks that did not run are listed as invocation notifications instead of being absent. Breaking for SARIF consumers: `artifactLocation.uri` is now a relative pseudo-path `audited-pages/<host>/<path>` (the page URL moves to `run.artifacts` and `properties.pageUrl`) and the element is a logical location; no `region` is written because no finding has a source line. Location strategy and fingerprint derivation: [SARIF output](https://casoon.github.io/auditmysite/docs/reference/cli-and-output/#sarif-output). Not verified with a live GitHub upload (Refs #977).
- **Report:** the accessibility callout of the management page lists the points lost per area and states the arithmetic (`100 − 7 = 93`) instead of per-area sub-scores that did not add up to the headline; `report-lint` now fails a breakdown that does not sum to `100 - accessibility_score` exactly, or whose component carries its own score (Refs #902).
- **Report:** one definition of a legally relevant finding: a confirmed finding that occurs with BFSG/EAA relevance `high` or `medium` (`is_bfsg_relevant_open`). Every count shown to readers reads it: `risk.legal_flags`, the batch `summary.legal_flags`, the baseline gate, the number in the verdict reason (`legal_flags: n`), the executive key point, the Legal / BFSG-EAA card, the screen-reader callout and the finding rows, so the card can no longer say "0 findings with possible legal relevance" next to a Medium 1.4.3 finding. Verdict, risk score, risk level and the Legal card tier keep their severity bar: they react only to the new `severe_legal_flags` (`pages[].risk`, batch `summary`, baseline gates), the legally relevant findings of High or Critical severity, so Medium and Low ones are shown and counted but do not by themselves fail the verdict or raise the risk. `risk.legal_flags` and the number a failing verdict names can therefore be higher than before (they counted only the severe ones); the verdict itself does not change. Scores, verdicts, finding ids (`FINDING_ID_SCHEME` stays 1), `decision/3`, `schema_version` 2.0 and `EVALUATION_VERSION` are unchanged; `severe_legal_flags` is an added field (definition in `docs/OUTPUT_CONTRACT.md`, Refs #952).
- **Report:** the explanation texts of the findings (customer title, description, user impact, typical cause, recommendation, technical note) moved from `src/output/explanations.rs` into Fluent (`locales/de/rules.ftl`, `locales/en/rules.ftl`: one message `explanation-<key>` per entry, the title as its value, the other five texts as attributes); no wording changed in either language. **Breaking** for library users: `output::explanations::RuleExplanation` no longer has the fields `customer_title`, `customer_description`, `user_impact`, `typical_cause`, `recommendation` and `technical_note` nor their `*_en` counterparts, and the accessors `customer_title_for`, `customer_description_for`, `user_impact_for`, `typical_cause_for`, `recommendation_for` and `technical_note_for` are gone; the text comes from the methods `customer_title(en)`, `customer_description(en)`, `user_impact(en)`, `typical_cause(en)`, `recommendation(en)` and `technical_note(en)`, which return a `String`, and the struct carries its table key in the new field `key` (Refs #935).
- **Report:** one text registry per rule id (Refs #935). A rule that has an explanation entry under its own id (61 rules) now carries the five explanation texts as attributes of its `rule-<id>` message in `locales/{de,en}/rules.ftl` (`.description`, `.explanation-user-impact`, `.typical-cause`, `.recommendation`, `.technical-note`; `.user-impact` stays the shorter catalogue text) and its message value is the one title of the rule; the 61 `explanation-<id>` messages are gone, the 70 entries keyed by a WCAG criterion number or an axe id keep theirs. Which entry a rule id uses is the explicit table `RULE_ENTRIES` in `src/output/explanations.rs` (61 own entries, 43 shared entries, 35 criterion entries; 25 rules have no explanation), checked against the taxonomy by tests; the lookup no longer guesses through `external_ref`, and `resolve_explanation` still tries the axe id, then the rule id, then the criterion (#571). No description, user impact, typical cause, recommendation, technical note or code example changed. **Breaking** for library users, narrowly: `output::explanations::explanation_text_key(key)` returns the rule's message name (`rule-<id>`) instead of `explanation-<id>` for a key that is a taxonomy rule id, and `RuleExplanation::customer_title(en)` of such an entry returns the rule's title. The private alias table `SHARED_ALIASES` and the criterion fallback inside `get_explanation` are gone; `get_explanation` and `resolve_explanation` keep their signatures and return the same entry for every rule id, axe id and criterion as before.
- **Rules:** the unconditional notes `pointer-cancellation` (2.5.2) and `meta-refresh` (2.2.1, the script time limit note; `timing/meta-refresh` is unchanged) are replaced by the shared checklist items `manual/pointer-cancellation` and `manual/timing`, which appear only where the criterion applies (a down-event handler attribute; form fields). The AAA notes `timeouts` (2.2.6) and `visual-presentation` (1.4.8) are removed without a replacement. Finding ids derive from the rule id, so a baseline reads the old ones as `fixed`; `FINDING_ID_SCHEME` stays 1. A `[rules]` filter on `pointer-cancellation` or `meta-refresh` keeps hitting the successor, one on `timeouts` or `visual-presentation` matches nothing. Library: the four `check_*_with_page` functions of these notes are removed from `auditmysite::wcag` (Refs #1114).
- **Rules:** every WCAG rule has its own documentation page at `https://casoon.github.io/auditmysite/rules/<rule_id>/` with its success criterion, why it is flagged, what it checks, a failing and a passing example from the detection corpus and its outcome class (automatic, hint only, manual); so do the security header checks, the structured-data features and the checked JavaScript libraries, under the ids their findings carry. The [rule overview](https://casoon.github.io/auditmysite/rules/) lists all 210 with the coverage counts. Generated from the rule catalogue and contracts, kept in step by `cargo test --test rule_docs`. **Breaking** for JSON, SARIF and AI report consumers: `help_url` (SARIF `helpUri`) is now the rule page and the W3C Understanding page moves to the new `understanding_url`. Stored snapshots and cache entries are misses ([contract](https://casoon.github.io/auditmysite/docs/reference/cli-and-output/), Refs #929).
- **Rules:** six browser-measured rules move to the shared rules in `a11y-rules`: `frames/cross-origin`, `orientation/root-rotated`, `text-spacing/clipped`, `focus/obscured`, `focus/obscured-enhanced` and `auth/paste-blocked` replace the page rules `frame-tested`, `css-orientation-lock`, `text-spacing`, `focus-not-obscured-minimum`, `focus-not-obscured-enhanced` and `accessible-auth-paste-blocked` (one source; Closes #1002, #1003, #1004, #1005, #1006). The values come from a new measurement pass on the running page (`accessibility::probes`, one script per measurement, results keyed by backend node id); a measurement that did not come back leaves its rules `capability_missing`, never a pass. Behaviour differences: `text-spacing/clipped` is a review per newly clipped element (was a violation for the first one per page); the focus rules measure after focusing and scrolling a control into view (3 x 3 sample points, paint order) instead of comparing rectangles at rest, and `focus/obscured-enhanced` reports any covered point instead of 5 % of the area; `auth/paste-blocked` reports every blocked field (was capped at five) and runs in same-origin frames through the frame pass; the focus pass covers at most 300 controls, the spacing pass 5000 elements, and a cap shows as the `reason` of the rule's outcome. The old ids in `[rules]` filters keep working.
- **Rules:** the titles and impact texts of the rule catalogue moved from `src/taxonomy/rules.rs` into Fluent (`locales/de/rules.ftl`, `locales/en/rules.ftl`: one message per rule id, user impact and technical impact as attributes); no wording changed in either language. **Breaking** for library users: `taxonomy::Rule` no longer has the fields `title`, `title_en`, `description`, `user_impact`, `user_impact_en`, `technical_impact` and `technical_impact_en`; the text comes from `Rule::title(en)`, `Rule::user_impact(en)` and `Rule::technical_impact(en)`, and `description`, which nothing read, is gone without a replacement (Refs #935).
- **Rules:** one rule catalogue (Refs #918). The `rule_id` of a finding is now the id of the engine rule that reported it (`images/alt-missing`, `contrast/text-insufficient`, `text-spacing`), and the taxonomy (`src/taxonomy/rules.rs`) is keyed by that id; the second `a11y.*` namespace (`a11y.alt_text.missing`), `LEGACY_WCAG_MAP`, `RuleLookup::by_legacy_wcag_id` and the severity-based `default_impact` fallback are gone. **Breaking** for JSON, SARIF (`ruleId`), Studio and library consumers: `findings[].rule_id`, `aggregation_key`, `id`, `related_rule` and `maps_to_finding` carry engine ids instead of `a11y.*` ids, and rules that used to share one taxonomy entry are separate findings now (for example `forms/label-missing` and `forms/placeholder-as-label` instead of one `a11y.form_labels.missing`). Scores do not move: a criterion still costs the same points whichever rule found it (`taxonomy::criterion_impact`). SARIF `partialFingerprints` change once, because the rule id is part of them. Stored snapshots are cache misses (`EVALUATION_VERSION` 6). The taxonomy entries no rule reports (legacy axe ids, the criterion buckets and the never-emitted `perf.*`, `seo.*`, `sec.*`, `mob.*` entries) are deleted, so WCAG 1.2.1, which no rule reports, is now a manual-review criterion: 29 of 55 A/AA criteria count as automated (was 30), 26 as manual (was 25). `cargo test --test taxonomy_catalogue` holds the catalogue to the rules.
- **Compliance:** the EN 301 549 annex now targets V4.1.1 (2026-09), the edition that requires WCAG 2.2 A/AA: 55 clauses instead of 50, with the six WCAG 2.2 criteria mapped to 9.2.4.11, 9.2.5.7, 9.2.5.8, 9.3.2.6, 9.3.3.7 and 9.3.3.8 and the retired 9.4.1.1 (Parsing) dropped; `en301549_annex.standard_version` is `EN 301 549 V4.1.1 (2026-09)` and `mapping_version` is 2, and the PDF annex names the edition. The three WCAG 2.2 AAA criteria have no normative clause (informative clause 9.5 only) and stay in `out_of_standard_findings`. Behaviour change: WCAG 2.2 criteria are no longer "outside the standard", so their findings get `bfsg_relevance` `medium`/`high` instead of `low`, and a confirmed High WCAG 2.2 A/AA finding (e.g. paste blocked in a password field, 3.3.8) now counts as a legal flag. Chapter titles of the out-of-scope list follow V4.1.1 (Refs #923).
- **Risk:** `risk.legal_flags` now covers WCAG Level A **and** AA (High/Critical, automatically confirmed, criterion covered by EN 301 549), not only Level A: a High contrast failure (1.4.3) is a legal flag, so such pages can reach a higher risk level, a failing verdict; the report texts say "Level A/AA". The risk score weights and level conditions are documented as tool conventions in `docs/OUTPUT_CONTRACT.md` (Refs #922).
- **Library:** the security and mobile finding texts, the structured-data issue labels and the robots.txt bot-class and policy labels now come from Fluent (`locales/{de,en}/security-issues.ftl`, `mobile-issues.ftl`, `seo-issues.ftl`) instead of paired string literals; no wording changed. **Breaking** for library users, narrowly: `seo::BotClass::label(en)` and `seo::schema::schema_issue_label(issue, en)` return a `String` instead of `&'static str` (Refs #936).
- **Library:** the labels of `security::SecurityCategory`, `seo::profile::SeoMaturityLevel` (with its description), `seo::profile::PageType`, `seo::SerpSignalStatus`, `page_flow::PageIntent`, `audit::prioritization::{Priority, Effort, ExecutionPriority}`, `output::report_model::Role`, `taxonomy::IssueClass` and `taxonomy::Subcategory` now come from Fluent (`security-issues.ftl`, `seo-issues.ftl` and the new `locales/{de,en}/labels.ftl`) instead of paired string literals; no wording changed. **Breaking** for library users, narrowly: these `label(en)` methods and `SeoMaturityLevel::description(en)` return a `String` instead of `&'static str` (Refs #936).
- **Library:** the structured-data fit and content-parity texts (`seo::schema_fit`, `seo::schema_parity`), the HTML validation texts of the SEO view (`seo::page_health`) and the evidence source labels (`EvidenceSource`) now come from Fluent (`seo-issues.ftl`, `page-health.ftl`, `labels.ftl`) instead of paired string literals; no wording changed. **Breaking** for library users, narrowly: `seo::schema_fit::SchemaPageKind::label(en)`, `SchemaFitAssessment::fit_text(en)`, `seo::schema_parity::ContentParityAssessment::status_text(en)`, `seo::page_health::html_validation_check_text`, `html_validator_delegated_text`, `html_validator_executed_text` and `EvidenceSource::label(en)` return a `String` instead of `&'static str` (Refs #936).
- **Library:** **Breaking for library users.** `taxonomy::ScoreArea::localized_label` returns `String` instead of `&'static str`, because its texts now come from Fluent (Refs #936).
- **Library:** `PipelineConfig` implements `Default` (the default CLI run: WCAG AA, the six `--full` modules, no privacy check), is `#[non_exhaustive]` and gains the setters `with_wcag_level`, `with_modules`, `with_experimental` and `with_interactive`; the modules of a run are one field, `modules: ModuleSet` (new `audit::Module` and `audit::ModuleSet`). **Breaking** for library users: the fields `check_performance`, `check_seo`, `check_security`, `check_mobile`, `check_html_conform`, `check_stack` and `check_privacy` are removed (read `config.modules.contains(Module::Seo)`, write `config.modules = config.modules.with(Module::Seo)`), `full_audit` is removed (derived: `PipelineConfig::is_full_audit`), and the struct literal no longer compiles outside the crate: start from `PipelineConfig::default()` and use the setters or assign fields. JSON: `full_audit` is `true` whenever all six modules run, so `--modules` with all six listed by name now reports `true` instead of `false`. Nothing else changes in CLI behaviour or reports, and the cache signature is the same ([library reference](https://casoon.github.io/auditmysite/docs/reference/api/#configuring-a-run), Refs #933).
- **Library:** **Breaking** for library users: `output::terminal::render_single_report`, `render_single_report_for` and `render_batch_report` take `&TerminalOptions` (report level, language, `ColorPolicy`, file target; new, `#[non_exhaustive]`, `Default` is the plain `auditmysite <URL>` run) instead of `&Args`; pass `&TerminalOptions::from(&args)` or start from `TerminalOptions::default()`. `BudgetConfig` now lives in `audit::budget` and is still re-exported from `cli::config` (Refs #934).
- **Library:** names the boundary between `patterns` (detects), `a11y_journey` (exercises) and `interaction` (CDP primitives) in the module docs, `docs/ARCHITECTURE.md` and `tests/architecture_test.rs` (the first imports neither of the others, `interaction` imports neither). The unrelated AXTree heuristic behind the `journey` indicator moves from the module `journey` to `page_flow`, so the name is free for the interactive layer; the `--experimental journey` flag, the JSON key `journey`, the `Journey*` types and the rule ids are unchanged. The thin `screen_reader::bfsg` wrapper over `wcag::en301549` is removed. **Breaking** for library users: `auditmysite::journey::*` is now `auditmysite::page_flow::*` (the crate-root re-exports `analyze_journey`, `analyze_journey_with_dom_check`, `JourneyAnalysis` and `PageIntent` are unchanged); `screen_reader::bfsg`, `screen_reader::map_to_bfsg`, `screen_reader::wcag_21_aa_criteria` and `screen_reader::BfsgMapping` are removed, use `wcag::en301549::EN301549_WEB_CLAUSES`. No change to any report (Refs #938).
- **Library:** **Breaking for library users.** `seo::schema_rules::feature_label`, `status_text` and `manual_review_text` return `String` instead of `&'static str`, because their texts now come from Fluent (Refs #936).
- **Library:** **Breaking for library users.** `audit::batch_consistency::help_region_name` returns `String` instead of `&'static str`, because its texts now come from Fluent (Refs #936).
- **Library:** **Breaking for library users.** The modules `auditmysite::assessment` and `auditmysite::commerce` are now `pub(crate)`; the assessment types stay available at the crate root (`auditmysite::AssessmentLevel`, `ContentArea`, …), the commerce analysis only through the report. The library now has a declared surface: the CLI, the JSON report and the curated items listed in the [library reference](https://casoon.github.io/auditmysite/docs/reference/api/) are stable, every other `pub` item is not and is narrowed module by module; `cargo test --test library_surface` fails for a `pub mod` that is not in that table (Refs #940).
- **Library:** **Breaking for library users.** The report types and the public enums of the library surface are `#[non_exhaustive]`, so a new field or variant is no longer a breaking change: `AuditReport`, `BatchReport`, `NormalizedReport`, `NormalizedFinding`, `VerdictResult`, `Violation`, `WcagResults` and every type of `audit` their fields name, `Verdict`, `AuditError`, `InteractiveMode`, `ReportLevel`, `AnnexKind` and `ExperimentalIndicator`. Code outside the crate builds them through their constructors (`AuditReport::new`, `BatchReport::from_reports`, new: `BatchError::new`, `SampleMetadata::new`, `SampleStratum::new`, `PerformanceResults::new`) or `Default` plus field assignment, and a `match` on one of the enums needs a wildcard arm; `WcagLevel`, `ColorPolicy` and `Severity` stay exhaustive; for `Verdict`, `Verdict::exit_code` and `Verdict::label` are the stable mapping. The JSON output is unchanged (Refs #940).
- **Library:** **Breaking for library users.** A finding's view model no longer copies the finding: `output::report_model::FindingGroup` carries the `NormalizedFinding` it presents in the new field `finding` and drops the copied fields `rule_id`, `finding_id`, `wcag_criterion`, `wcag_level`, `help_url`, `dimension`, `subcategory`, `issue_class`, `severity`, `confidence`, `false_positive_risk`, `verification`, `complexity`, `complexity_reason`, `complexity_kind`, `expected_impact`, `expected_impact_kind`, `bfsg_relevance`, `remediation_priority`, `occurrence_count` and `affected_elements`; read them from `finding` (`finding_id` is `finding.id`, `help_url` is `finding.understanding_url`, `affected_elements` is `finding.occurrence_count`, `dimension`, `subcategory` and `issue_class` are plain strings). `audit::normalized::BatchFinding` is gone: `aggregate_batch_findings` returns each aggregate finding with the pages it occurs on as a `(NormalizedFinding, Vec<String>)` pair. JSON, PDF and table output are unchanged (Refs #937).
- **Library:** **Breaking for library users.** The modules `auditmysite::html_conform` and `auditmysite::tech_stack` are now `pub(crate)`. Their report types stay available at the crate root (`auditmysite::HtmlConformAnalysis`, `auditmysite::TechStackAnalysis`, new); so are the types their fields name (`HtmlConformFinding`, `SchemaDetail`, `DetectedTech`, `TechCategory`, and `tech_stack::Confidence` as `auditmysite::TechConfidence`), and `analyze_html_conform`, `analyze_tech_stack`, `HtmlConformModule`, `TechStackModule` and the `html_conform::message` and `html_conform::recommendation` helpers are no longer public. The JSON output is unchanged (Refs #940).
- **Library:** **Breaking for library users.** The modules `auditmysite::display`, `auditmysite::i18n`, `auditmysite::lint` and `auditmysite::util` are now `pub(crate)`. `AuditedDisplayMode`, `DisplayMode`, `DisplayModesInfo`, `VisualisationCount` and `I18n` (the type `audit::exclusion_note` and `label_localized` take) are available at the crate root; `util::build_browser_client` and `util::truncate_url` are now `cli::build_browser_client` and `cli::truncate_url`; the text functions of `i18n`, the number formatters and the remaining `util` helpers are no longer public, and `lint::lint` is replaced by `cli::report_lint::run_report_lint` as the entry. Nineteen further modules (`a11y_journey`, `accessibility`, `ai_visibility`, `annotations`, `best_practices`, `content_visibility`, `interaction`, `page_flow`, `patterns`, `performance`, `privacy`, `registry`, `screen_reader`, `security`, `seo`, `source_quality`, `taxonomy`, `ux`, `wcag`) stay `pub` but are marked `#[doc(hidden)]`: deliberately not API, public only because tests, corpora and the dev binary drive them, and they may change in any release. `mobile` stays queued until #1035; the surface guard has the new tier `hidden` (Refs #940).
- **Library:** **Breaking for library users.** `NormalizedFinding` no longer stores `category`: the field is replaced by the method `category()`, derived from `contract.domain` (`FindingDomain::category`), so the two cannot disagree. The JSON is unchanged, `category` included; reading a finding back (cache, replay, library `Deserialize`) rejects a `category` that names another domain than `contract.domain` and accepts a missing one. The validation code `finding_domain` is gone from `audit::CONTRACT_CODES`, since that contradiction can no longer be built (Refs #937).
- **Library:** **Breaking for library users.** Reading a finding back (cache, replay, library `Deserialize`) also rejects a `rule_id` that its contract does not name (`contract.check` for a WCAG finding, `<source>.<check>` otherwise) and an `aggregation_key` other than the `rule_id`; the tool never writes either. `Interpretation::per_module` is a `BTreeMap` instead of a `HashMap`, so a serialized `NormalizedReport` (cache, `--export-snapshot`) lists the modules in key order instead of a run-dependent one; the report JSON is unchanged (Refs #937).
- **Library:** **Breaking for library users.** `output::report_model::ActionItem` has the new field `affected_urls` (the audited pages an action reaches; empty in the single-page report), so a struct literal needs it. New: `security::SecurityIssueKind::from_stored` (Refs #1039).

### Added

- **Docs:** [Migrating from 2.0 to 2.1](https://casoon.github.io/auditmysite/docs/guides/migration-21/): one table of every breaking change, old to new, with the report-lint code and the reason (Refs #1115).
- **Experimental:** `--experimental ux` also reports advisory page hints from the accessibility tree under `experimental.ux.heuristics` (and as `UX hint:` lines in the terminal table, in the run language): a cookie or consent banner is present, a dialog is not marked modal, several dialogs at once, no call-to-action wording, many competing ones. Unvalidated keyword and role heuristics (English and German wording, matched at word starts); no score, rule id, finding or verdict effect, never in the PDF, and no font check because the accessibility tree holds no font information (Refs #1035, see `docs/OUTPUT_CONTRACT.md`).
- **JSON:** `summary.fail_url_count` and `summary.warn_url_count` count the pages with verdict `fail` and `warn` apart; `failed_url_count` stays as a deprecated alias (verdict not `pass`), `schema_version` stays `2.0`. The batch decision reason `N URLs failed quality threshold` becomes `N URL(s) failed its/their own check` and `N URL(s) with a warning`, each only above zero (Refs #899, see `docs/OUTPUT_CONTRACT.md`).
- **Report:** the batch PDF and terminal table name failed and warned URLs separately (terminal: `Failed` counts verdict `fail`, new `Warned` counts verdict `warn`; PDF decision reasons: new `batch-reason-warned-urls`) (Refs #899).

- **Reporting:** `--annotations <file.json>` shows external assessments (reviewer or agent, annotation file schema 1 from barrierlab) next to the findings in the PDF and `-f ai`, and as a separate `annotations` block in the JSON; they change no result and unmatched ones are listed ([details](https://github.com/casoon/auditmysite/blob/main/docs/reference/cli-and-output.md#annotations), Refs #961).
- **Rules:** `focus/indicator-missing` (WCAG 2.4.7): a control whose computed style does not change on focus in a way that can serve as an indicator (outline, box-shadow, border, background, text colour or decoration) is a review hint; measured by a focus pass that compares the styles before and after focusing, transitions suspended (Closes #1007).
- **Rules:** six shared rules from barrierlab `a11y-rules` 0.30.3, taken from the W3C ACT test cases: `language/part-invalid` (3.1.2, invalid `lang` on a passage; ACT de46e4), `aria/presentation-conflict` (4.1.2, decorative element kept in the tree by a global ARIA attribute or focus; ACT 46ca7f), `aria/presentational-children-focusable` (4.1.2, focusable element inside a button, checkbox, tab or similar; ACT 307n5z) and `text-spacing/letter-important`, `text-spacing/word-important`, `text-spacing/line-height-important` (1.4.12, spacing fixed below the minimum with `!important` in a `style` attribute; ACT 24afc2, 9e45ec, 78fd32). The a11y crates move from 0.30.0 to 0.30.6, which also brings the rule fixes of 0.30.1–0.30.6 ([a11y-rules changelog](https://github.com/casoon/barrierlab/blob/main/crates/a11y-rules/CHANGELOG.md)).
- **Rules:** `orientation/locked` (WCAG 1.3.4, shared rule from barrierlab `a11y-rules` 0.30.7; ACT b33eff): an element whose `rotate` or `transform` under `@media (orientation: landscape|portrait)` differs by a quarter turn from its rotation in the other orientation stays in place when the device turns and is a violation; further media conditions, undecided selectors or values that cannot be evaluated are a review. The a11y crates move from 0.30.6 to 0.30.7.
- **Rules:** `media/audio-autoplay-measured` (WCAG 1.4.2, shared rule from barrierlab `a11y-rules` 0.30.11; ACT 80f0bf): an `<audio autoplay>` or `<video autoplay>` that plays, is not muted, is heard and lasts more than three seconds without native controls is a violation; the page's own pause or mute button, an audio track that stays silent while measured, a medium of another origin or an unknown duration is a review (for an unmeasurable medium it says what could not be measured). A measured medium leaves `media/audio-autoplay`.
- **Rules:** `timing/meta-refresh-enhanced` (WCAG 2.2.4 and 3.2.5, AAA, shared rule from barrierlab `a11y-rules` 0.30.10; ACT bisz58): every `<meta http-equiv="refresh">` with a delay above 0 is a violation, also 20 hours or more.
- **Accessibility:** a playback probe measures autoplaying `<audio>` and `<video>` after load (`paused`, `muted`, how long it plays, whether its audio track is heard); it waits for media metadata, at most about 4.5 s, and runs only on pages with autoplay media when the rule is selected. Chrome starts with `--autoplay-policy=no-user-gesture-required`, so autoplay with sound is measured instead of blocked by the headless policy. The a11y crates move from 0.30.8 to 0.30.11.
- **Release:** every release now carries an aggregate `SHA256SUMS` next to the per-archive `.sha256` files, and each archive has signed build provenance (`gh attestation verify <archive> --repo casoon/auditmysite`); the README gains a "Verify your download" section. The Windows `.sha256` now uses an LF line ending so `sha256sum -c` accepts it (Refs #945).
- **Release:** the crate is published to crates.io by the release workflow through Trusted Publishing, after the GitHub release and an approval in the `crates-io` environment; no registry token is stored, and crates.io accepts no other upload for `auditmysite`.
- **Docker:** `Dockerfile` and a multi-arch (`linux/amd64`, `linux/arm64`) image `ghcr.io/casoon/auditmysite` with the released binary (checksum-verified, not rebuilt), Debian Chromium and a non-root user, published from `release.yml` on tags with build provenance; `docker run --rm ghcr.io/casoon/auditmysite URL -f json --quiet` (Refs #927).
- **GitHub Action:** `action.yml` at the repo root: installs the release binary for the runner (verified against the release's `SHA256SUMS`, or its `.sha256` file for releases without one; optional input `verify-attestation` also runs `gh attestation verify`), makes sure a browser is present, audits a URL, sitemap or URL file and outputs `report-json` and `report-sarif`; README section with a `upload-sarif` example. A manual `workflow_dispatch` self-test runs the action (Refs #926).
- **npm:** `npx auditmysite <url>` runs the release binary through a thin npm package (`packages/npm`, no runtime dependencies): the install downloads the archive of the matching tag, verifies it against the release's `SHA256SUMS` (a 404 falls back to the per-archive `.sha256` for releases up to v2.0.2; any other status or network error aborts the install), and forwards arguments and exit code; the package README shows how to check build provenance with `gh attestation verify`. A separate workflow publishes it with provenance after the Release workflow succeeds (Refs #928).
- **Security:** `SECURITY.md` with the disclosure contact, supported versions and scope; Dependabot also watches Cargo dependencies (monthly, grouped); `deny.toml` and a `cargo deny check licenses bans sources` step in the dependency-audit CI job (Refs #944).

- **Contrast:** a page that declares a dark colour scheme (`@media (prefers-color-scheme: dark)` or a `color-scheme` naming `dark`) gets its `contrast/*` rules run a second time under dark emulation, in both viewport passes. Findings keep their rule ids and carry the evidence attribute `color_scheme: dark`; a dark failure identical to the light one is not reported twice. They count like any contrast failure in the Accessibility score (Refs #917).

- **Baseline:** `--write-baseline <file>` records the finding ids of a run, `--baseline <file>` gates later runs against them: known findings (`findings[].known`) no longer affect the verdict or exit code and show as one count; only new findings decide. Scores and the finding list are unchanged; a batch gates per URL; the baseline digest is stored in `decision.profile`; a malformed file or another finding id scheme exits 3. A baseline entry means "this rule on this URL", not "these elements" ([contract](https://casoon.github.io/auditmysite/docs/reference/cli-and-output/), Closes #930).

- **SEO:** a host variant (with or without `www`) that was probed and did not answer (no response, connection or TLS error, or no answer within 8 seconds) is now a Medium finding `seo.technical.www_alternate_unanswered` with a written fix, so it reaches the action plan instead of only the `side_check_unanswered` flag. Score-neutral: no module score, severity count or verdict changes. Only a probe that ran and got no answer counts; a probe that could not run stays the flag. The unanswered variant is stored additively as `seo.technical.www_alternate_unanswered` (Refs #899).

- **Library:** `i18n::text_args(key, args, en)` resolves a Fluent message with named arguments for the pure `*_text(…, en)` functions; the page-health issue texts (`seo::page_health::collect_issues`) now come from `locales/{de,en}/page-health.ftl` instead of paired string literals, texts unchanged (Refs #936).


### Changed

- **Report:** WCAG 1.4.2 and 2.2.4 count as automatically checked now that `media/audio-autoplay-measured` and `timing/meta-refresh-enhanced` can report violations: 30 of the 55 A/AA criteria instead of 29, 25 for manual review instead of 26. 3.2.5 stays review-only.
- **PDF:** the headline number of the batch cover is the accessibility average, next to the grade it is banded from; the site-quality average is a labelled secondary note under the score row. The label of the single cover's gauge strip reads "modules in the site-quality score" and the score-driver, methodology, ranking and terminal labels that said "overall score", "combined technical score" or "Gesamtscore" say "site quality (optional modules)" / "Website-Qualität (optionale Module)". The rating callout that states the verdict is titled "Accessibility rating" (it rates the accessibility score; it was "Overall rating"). Docs: README and `docs/img/score-weights.*` ("How the site-quality score (optional modules) is weighted") (Refs #909).
- **PDF:** the "Reference" row of a finding in the single report links the rule's page on the project site (`help_url`) instead of the W3C Understanding page; a finding without a rule page keeps the W3C link. JSON, SARIF and AI output are unchanged (Refs #1013).
- **Rules:** `orientation/root-rotated` reports a rotated `html` or `body` as a review instead of a violation: one snapshot sees one orientation, and a rotation in both orientations locks nothing; `orientation/locked` compares both. `orientation/content-hidden` reports only content hidden per orientation, no longer rotation (barrierlab `a11y-rules` 0.30.7).
- **PDF:** renderreport 0.8: the batch report's ranking table no longer carries its own "Website-Ranking" title above the table (the section heading before it stays), and its column headers in English reports are English ("No.", "Crit.") instead of German. Single reports and German batch reports render as before.
- **Pages:** the project site uses the current shared theme (0.12.14).
- **Report:** one wording per action priority, effort and role: `Priority::label`, `Effort::label` and `Role::label` resolve the same `priority-*`, `effort-*` and `role-*` messages of `report.ftl` as the PDF tables, and the second set `labels-priority-*`, `labels-effort-*`, `labels-role-*` in `labels.ftl` is gone. Visible in the single-page PDF action plan, whose remediation-leverage line now uses the short effort form the PDF uses after its own label: "effort: Low complexity / Medium effort / High complexity" becomes "effort: low / medium / structural", "Aufwand: Geringe Komplexität / Mittlerer Aufwand / Hohe Komplexität" becomes "Aufwand: gering / mittel / strukturell". For library users `Effort::label(en)` returns "Low effort" / "Structural" (was "Low complexity" / "High complexity"), "Geringer Aufwand" / "Strukturell" (was "Geringe Komplexität" / "Hohe Komplexität"), `Role::label(true)` returns "Editorial" and "Project Management" (was "Content" and "Project management"), and the new `Effort::short_label(en)` gives the short form. JSON, SARIF, AI output, terminal table and rule pages carry none of these labels and are unchanged.
- **Report:** the finding title of 12 rules changes in JSON `title`, PDF and table, because the rule now has one title and the explanation's wording won: `orientation/root-rotated` (Restricted screen orientation to Page forces a screen orientation by rotating its root), `keyboard-trap` (Keyboard trap, focus cannot leave the element, to Keyboard trap cannot be automatically tested), `zoom/viewport-locked` (Text not sufficiently resizable to Zoom blocked by the viewport meta tag), `modern-attribute-misuse` (Invalid modern interaction attributes to Broken dialog or popover control), `document/lang-mismatch` (Conflicting language declarations to lang and xml:lang disagree), `tables/header-without-data` (Table header without associated data cells to Table header without data cells), `aria/combobox-popup-missing` (Combobox without an options list to Expanded combobox without a reference to its popup), `lists/item-outside-list` (List items outside a list container to List item outside a list), `aria/owns-conflict` (ARIA reference points to an ambiguous ID to Element owned by several elements via aria-owns), `aria/required-children-missing` (Required child elements of an ARIA role are missing to Required owned elements of an ARIA role are missing), `display/text-not-visible` (Visualisation text layer missing in text mode to Text layer missing in text mode) and `viz/text-missing` (Visualisation text layer missing in text mode to Visualisation without a text layer). German titles change alike.
- **Report:** `fix_guidance[].title` of 15 rules now shows the rule's own title instead of the explanation's: `links/new-window-unannounced` (New window without notice to New window without notice (AAA)), `auth/captcha` (Review CAPTCHA in sign-in form to Review CAPTCHA in authentication form), `forms/no-submit` (Form without a submit control to Form without submit button), `keyboard/hidden-focusable` (Keyboard focus on hidden elements to Focusable element hidden from screen readers), `aria/attribute-not-allowed` (ARIA attribute not allowed on this role to ARIA attribute not allowed for this role), `aria/reference-missing` (ARIA reference points nowhere to Empty reference in an ARIA relationship attribute), `aria/attribute-unknown` (Unknown ARIA attribute to Invalid ARIA attribute name), `tables/headers-attr-invalid` (headers attribute points nowhere to Invalid headers reference in a table cell), `frames/name-missing` (Embedded frame without a name to Iframe without accessible name), `frames/cross-origin` (Embedded frame could not be tested to Cross-origin iframe: review manually), `lists/term-without-definition` (Term without definition to Term without definition in a description list), `zoom/viewport-scale-limited` (Zoom limited by the viewport meta tag to Viewport meta tag prevents zooming to 500%) and `display/text-hidden` (Text layer hidden from assistive technology to Visualisation text layer hidden from assistive technology); for `aria/required-attribute-missing` and `aria/attribute-prohibited` only the German title changes, the English one was already equal.
- **Dependencies:** barrierlab 0.29: `a11y-dom`, `a11y-report`, `a11y-rules`, `accname` 0.29.0, `style-cascade` 0.2.0 (transitive), `html-conform` 0.5.0 (with `html5-parser` 0.5, `relax-ng` 0.2.4, `schematron-engine` 0.3.1; it now shares `a11y-report` 0.29, so there is a single copy in the tree). `a11y-perception` 0.2.1 is unchanged and independent of `a11y-dom`. Nine shared rules now report a missing host measurement as `NotRun::CapabilityMissing` in `rule_outcomes` instead of an `UNTESTED` finding on the root node; `focus/indicator-unmeasured` is gone (auditmysite does not adopt either). No JSON, SARIF or Studio schema changes. `html-conform` reports more HTML parse errors, so `html/*` findings can differ on malformed pages.
- **Dependencies:** barrierlab 0.30: `a11y-dom`, `a11y-report`, `a11y-rules`, `accname` 0.30.0 (lockstep, no rule change), `style-cascade` 0.3.0 (transitive), `html-conform` 0.8.0 (with `html5-parser` 0.5.1, `relax-ng` 0.2.6, `schematron-engine` 0.5.0, `xpath-eval` 0.4.0). The HTML-conformance module reports two new rules, `text.normalization` (text not in Unicode NFC, warning, own recommendation family) and `assertion.elements.svg-a-in-svg-a` (error), and `xmlns:*` on SVG and MathML elements other than `xmlns:xlink`; XLink attributes on SVG, RDFa and ITS 2.0 attributes are no longer reported. Its score can change on such pages; JSON shape unchanged (Refs #1034).
- **Dependencies:** renderreport 0.7.4: the batch PDF ranking table labels its fixed columns in the run language ("No.", "Page", "Overall", "A11y", "Critical/high"; German "Nr.", "Seite", "Gesamt", "Barrierefr.", "Krit./hoch") instead of renderreport's German "Nr", "Domain", "Score", "A11y", "Krit."; the score column is named as the overall score and the last column as the count of critical and high findings it holds (Refs #1039).
- **EN 301 549:** a clause whose only rules recorded `capability_missing` is `not_evaluated` (or `partial_automated_evaluation` next to rules that ran) in the JSON annex and listed as incomplete in the PDF annex, no longer "no violations in the automated scope". Before, only errored rules counted ("not run" is not "passed").
- **Dependencies:** thiserror 2, colored 3, dialoguer 0.12 and dirs 7 (no behaviour change) (Refs #975).
- **Library:** the interactive (journey) finding texts and fix suggestions (`audit::interactive_finding::interactive_finding_text`) and the uncertainty note (`finding_uncertainty_text`) now come from Fluent (the new `locales/{de,en}/interactive.ftl`) instead of paired string literals; no wording changed (Refs #936).
- **Report:** the texts of the batch PDF's cross-page consistency section, its management assessment and key points, the recurring audit caveats, the internal module comparison and the decision-oriented top actions now come from Fluent (the new `locales/{de,en}/batch-consistency.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the single PDF's page sections (part dividers, management summary, findings classification and matrix, appendix notes, structural patterns, dual viewport summary) now come from Fluent (the new `locales/{de,en}/single-report.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the SEO content profile (content type, summary fallback, page attributes and the names, check labels and details of the signal categories, `seo::profile::build_content_profile`) now come from Fluent (`seo-profile-*` in `locales/{de,en}/seo-issues.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the single report's SEO module details (meta-tag labels and notes, the heading, social, technical and tracking summaries, the schema inventory details, the signal ratings and the content identity and page profile labels) now come from Fluent (the new `locales/{de,en}/seo-details.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the single report's methodology section (scope, method, limitations, disclaimer, audit facts, confidence summary and capability matrix) and the appendix score methodology now come from Fluent (the new `locales/{de,en}/methodology.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the single report's findings overview and system diagnosis (issue pattern, severity tiers, criticality groups, thematic clusters, dominant-issue spotlight) now come from Fluent (the new `locales/{de,en}/diagnosis.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the single PDF's accessibility detail sections (the keyboard journey, the screen-reader reading order and the BFSG callout) now come from Fluent (the new `locales/{de,en}/accessibility-details.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the SERP signals (the category, label and detail of each signal, `seo::serp::build_serp_analysis`) now come from Fluent (`seo-serp-*` in `locales/{de,en}/seo-issues.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the single PDF's score drivers in the management summary (the combined technical score card, the score-driver table, the weight-basis note, the score derivation and the subcategory breakdown) now come from Fluent (the new `locales/{de,en}/score-drivers.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the rich-result rule wording of structured data (the requirement status, the manual-review points and the breadcrumb feature name, `seo::schema_rules`) now comes from Fluent (`seo-schema-rules-*` in `locales/{de,en}/seo-issues.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the PDF finding cards (severity prefix, code labels, metadata and assessment rows, occurrence evidence rows, screenshot captions, structural cause) and of the module chapters' shared texts (customer context, derived-from and accessibility penalty notes, score caption, Web Vitals rating, journey category labels) now come from Fluent (the new `locales/{de,en}/pdf-findings.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the single PDF's frame (cover labels, table of contents title, the three part intros with their audience, confidence notes and audit flag texts) and of the action plan block (systemic and local columns, block title and intro, risk effect) now come from Fluent (the new `locales/{de,en}/pdf-frame.ftl` and `actions-block.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the search experience, the root cause analysis, the action plan, the problem profile and the WCAG coverage section now come from Fluent (the new `locales/{de,en}/pdf-analysis.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the single report's builder (positive signals and aspects, executive key points and score driver note, audit quality note, overall score explanation, page health rows, performance, security and mobile detail rows) and of the terminal table's experimental indicator lines now come from Fluent (the new `locales/{de,en}/report-builder.ftl`) instead of paired string literals; the batch cover date takes its format from `date-format-str`; no wording changed in either language (Refs #936).
- **Report:** the texts of the batch PDF's keyboard journey summary, impact summary, commerce roll-up, cover contents, EN 301 549 clause roll-up and overview cards (and the module name "HTML Conformance") now come from Fluent (the new `locales/{de,en}/batch-report.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the audit layer (the technical impacts of the SEO heading issues, the 3.2.6 assessment basis, region names and deviation sentences, and the management risk dimension names and rationales, including the blocking-control sentences) now come from Fluent (the new `locales/{de,en}/audit-texts.ftl`) instead of paired string literals; the JSON stays canonical English and no wording changed in either language (Refs #936).
- **Report:** the texts of the accessibility analysis layer (the screen reader issue messages of the reading-sequence analysis and the recognized-pattern messages, including the easy-language note) now come from Fluent (the new `locales/{de,en}/a11y-analysis.ftl`) instead of paired string literals; the JSON stays canonical English, the page-language detection of generic link texts is untouched, and no wording changed in either language (Refs #936).
- **Report:** the texts of the report builder helpers (report title and subtitle, security header tier and issue kind labels), the batch builder (page-type distribution insights, render-blocking summary labels, cover title and URL line), the display modes (audited mode, offered modes) and the PDF detail modules for tech stack, best practices, SEO and performance (chapter takeaways, schema count, viewport score notes and legend, lab metric headings) now come from Fluent (the new `locales/{de,en}/output-texts.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Report:** the texts of the interpretation layer (the SEO, performance and score interpretation sentences, the verdict reasons, the complexity and expected-impact sentences of a finding, the audit summary narrative, the long-heading message, the baseline line and the score area labels) now come from Fluent (the new `locales/{de,en}/audit-interpretation.ftl`) instead of paired string literals; the JSON stays canonical English and no wording changed in either language (Refs #936).
- **Dependencies:** toml 1 (config file parsing; same accepted syntax for `auditmysite.toml`) (Refs #975).
- **Dependencies:** fluent-bundle 0.16 (message lookup unchanged) (Refs #975).
- **Dependencies:** sha2 0.11 (storage-state digest is still lowercase hex SHA-256, same value as before) (Refs #975).
- **Dependencies:** jsonschema 0.49 and lopdf 0.47 (dev-only). `docs/studio-contract.schema.json` now uses `prefixItems` instead of a draft-07 tuple `items` for `overall_impact`; accepted documents are unchanged (Refs #975).
- **Dependencies:** rcgen 0.14 (dev-only; fixture CA for the HTTPS test server) (Refs #975).
- **Dependencies:** html5ever 0.40 and markup5ever_rcdom 0.40 (link extraction in the crawler and the source-map asset scan; the 0.40 tokenizer/tree builder follows the current WHATWG spec) (Refs #975).
- **Docs:** all pages under `docs/` and `CLAUDE.md` are English; new [2.0 migration guide](https://github.com/casoon/auditmysite/blob/main/docs/guides/migration-2.0.md) with one table of the breaking changes; `SCREEN-READER-AUDIT-LLM.md` moved to `docs/guides/`, `WCAG-MANUAL-CHECKS.md` to `docs/reference/`, and the recorded README casts from `examples/` to `assets/casts/` (Refs #946, #947, #948).
- **Dependencies:** runemark 0.10: with `--color auto` an empty `NO_COLOR` counts as unset and `TERM=dumb` disables colour. The `--format table` overflow line ("... N more finding(s)") now reads "use --format json or --format pdf for all" instead of runemark's default, which pointed at a `--details` flag this CLI does not have (Refs #978).
- **SEO:** a meta description over 160 characters is an advisory (Low, no score effect) instead of a Medium problem (Refs #1138). Google sets no fixed maximum and truncates snippets dynamically, so the finding now reads "Description is N characters; it may be truncated in search results, check that the key statement comes first" (DE and EN). A too-short description is unchanged.
- **Scoring:** small touch targets (WCAG 2.5.8) and a locked zoom (WCAG 1.4.4) are charged once, in the Accessibility score. The Mobile module no longer deducts for `small_targets` (up to -20) or `not_scalable`; both stay in `detail.modules.mobile.issues` with their counts, samples and contexts. In `findings`, `mobile.small_targets` and `mobile.not_scalable` carry `scoring.effect: "reference"` and share the cause of `a11y.target_size_minimum.small` and `a11y.resize_text.weak`, so a page with small targets or a locked zoom scores up to 20 points higher in Mobile (and slightly higher overall) than before (Refs #921).
- **Dependencies:** barrierlab 0.28.1 (`a11y-*`), `html-conform` 0.4.1, `csp-parse` and `stylesheet-parse` 0.1.1: names from a hidden `aria-labelledby` target keep its descendants, selectors with CSS escapes match, ten more `manual/*` checklist items, CSP nonces no longer flag inline scripts. JSON shape unchanged.
- **Library:** `WcagLevel`, `InteractiveMode`, `ReportLevel`, `AnnexKind` and `ColorPolicy` now live in the new module `auditmysite::model`; `auditmysite::cli::…`, `auditmysite::wcag::WcagLevel` and `auditmysite::wcag::level::WcagLevel` still re-export them, so existing imports keep working (Refs #934).
- **Report:** the finding groups of the batch report (action plan, top recurring rules, PDF and terminal table) now come from the same builder as those of the single report instead of a second copy (Refs #937). Visible in batch reports: for a rule without an explanation the problem text is the localized rule text (it was the finding's description, a message of one occurrence) and the fix is the recommendation of the rule family or the fix of the first occurrence (it was the first fix found on any occurrence, and nothing for HTML conformance findings); the technical note is empty there (it repeated the rule text); the effort is raised to match the complexity of the finding, so a rule with many occurrences reads "structural" instead of the rule's per-occurrence effort, which can move its execution priority and the action plan (structural actions get their own section, the quick-win checklist shrinks); the example occurrences are the three most actionable ones with distinct selectors (they were the first three), location hints are trimmed and de-duplicated, the pattern clusters are filled and "further occurrences" counts the total minus the examples shown. The hard-coded batch wording of the structural-cause hint was identical to the Fluent text now used. JSON of single and batch reports and the single report are unchanged.
- **Report:** the privacy finding texts and the policy document names (imprint, privacy policy) now come from Fluent (the new `locales/{de,en}/privacy-findings.ftl`) instead of paired string literals; the JSON stays canonical English and no wording changed in either language (Refs #936).
- **Report:** the texts of the single PDF's EN 301 549 and BIK annexes, the search experience and budget violation sections, the self-check instructions for screen reader findings, the "Indicator" suffix of heuristic module names, the cover phrase of a failed or provisional run and the occurrences word of the appendix table now come from Fluent (the new `locales/{de,en}/pdf-sections.ftl`) instead of paired string literals; no wording changed in either language (Refs #936).
- **Contributors:** the browser-installer tests open one loopback connection per test process with a generous timeout before they measure against their 500 ms connect limit, so a host network filter that holds a new process's first connection (seen with LuLu on macOS) no longer fails them.
- **Contributors:** the PDF renderers of the experimental indicators (UX, journey, source quality, AI visibility, content visibility, commerce) are removed together with the notes and messages only they used (75 messages per language, `assessment::evidence_field_label`): `active_report_modules` never returns these modules (#916), a test now states it, so no PDF path could reach the code. JSON, the terminal table and the public view-model types are unchanged.
- **Contributors:** the batch PDF's site-wide commerce section (`render_batch_commerce`) is removed with its 14 messages per language: the audit assembly moves the commerce result into `AuditReport.experimental` (#916), so no report from the pipeline ever reached it, and the batch JSON still carries the roll-up under `experimental`. A report built by hand with `AuditReport::commerce` set no longer shows the section in the batch PDF. A test states that the assembly leaves none of the six experimental results in an ordinary field.
- **Contributors:** `cargo test --test architecture_test` counts the lines that pick a text by the output language (`if en`, `if is_english(..)`, `match (.., en)`) per file of non-test code against `tests/fixtures/architecture/language_branches.txt` (#936): the baseline may only shrink, `UPDATE_LANGUAGE_BRANCHES=1` lowers it and refuses to raise it. It starts at 575 lines in 57 files, 304 of them in the parked experimental modules.
- **Contributors:** every best-practice rule has one row in `taxonomy::BEST_PRACTICE_DECISIONS` (outcome class, source, convention flag, reason) and `is_convention_rule` reads it instead of three hard-coded ids; no rule changes class, score or JSON. [`docs/reference/best-practice-rules.md`](https://github.com/casoon/auditmysite/blob/main/docs/reference/best-practice-rules.md) is generated from the table, and `cargo test --test best_practice_decisions` fails for a `best-practice`-tagged rule without a row and for a row without a tagged rule (Refs #919).

### Fixed

- **CLI:** with `--lang de` the table's own labels are German (`Barrierefreiheit`, `Verstöße`, `Dauer`, the batch counters, scope and baseline notes, the overflow hint); they were English next to German findings. The location after a finding is where it sits (`249:66`), no longer the rule title. The words of the table library itself (`Next steps:`, `more finding(s)`, `PASS`) stay English until it can be localized.
- **Pages:** the project site builds again: the generated `docs/reference/best-practice-rules.md` carries its front matter, so the Pages workflow no longer fails on every push to `main`.
- **Performance:** the score-gap sentence no longer claims "Core Web Vitals are green" (Refs #1137). The flag checks lab LCP and CLS only; a missing metric is unknown instead of good, FCP is no longer counted as a Core Web Vital, the text states that INP is not measured (Total Blocking Time is the proxy), and measured values are separated from the inference that real users may notice delays.
- **Report:** the batch top-actions rows no longer show a bare element name ("span: ...") or "cause open" and say "no shared cause established"; the action-plan table names every action as "problem: fix" and heads its last column "Priority"; the cover URLs card says how many URLs passed instead of counting WCAG occurrences; the per-page top-issues cell shows two titles in both languages; the HTML schema card no longer promises a message per element (Refs #1039).
- **JSON:** `user_impact` and `technical_impact` of `html_conform.*` findings carry the readable sentence instead of the validator's parser string (which stays in `description` and the occurrences); `accessibility_score_breakdown[].main_driver` counts the rule over all pages and reads "1 occurrence" in the singular (Refs #1039).
- **Report:** the technical impact of 68 rules (for example `images/alt-missing`, `document/lang-missing`, the `forms/*` label rules, `context/on-input`, `lists/item-outside-list`) is no longer a terse or shared one-liner such as "Missing <label> elements.": each now states in English and German what is wrong in the markup and what follows for assistive technology. A test fails if two rules share a technical impact or one is under 40 characters (Refs #1013).
- **Report:** the technical impact of 50 rules, and the title or user impact of 8 of them, now match what the detection really does, in English and German: the hint-only manual-check notes (`timeouts`, `meta-refresh`, `visual-presentation`, `media-alt`, `pointer-cancellation`, `manual/*`, `keyboard-trap`) no longer claim to have found a timer, a gesture or a missing alternative, and `dialog/focusable-missing`, `focus-visible`, `patterns/tooltip-unreferenced`, `viz/table-missing` and others no longer describe a different rule. The five structured-data rule pages without required properties (Article, Organization, Person, WebPage, WebSite) are titled "missing recommended properties" (Refs #1013).
- **Rules:** `label-in-name/mismatch` no longer reports text drawn in a ligature icon font (Material Icons, Material Symbols) as a visible label: `<button aria-label="Find">search</button>` in that font shows a magnifier, not the word (barrierlab `a11y-rules` 0.30.8; ACT 2ee8b8). The a11y crates move from 0.30.7 to 0.30.8.
- **Rules:** the rule pages of `keyboard/positive-tabindex`, `keyboard/hidden-focusable`, `keyboard/interactive-not-focusable`, `keyboard/focusable-no-role`, five structured-data features and the Cross-Origin-Opener/Resource-Policy checks now show a failing or passing example; checks without a violation state show their review case (Refs #1013).
- **Report:** wording errors in the report texts: the German summary intro wrote "Theman" and "brauchtn" and now reads "Themen brauchen"; English counts no longer print "1 occurrence(s)", "1 open finding(s)" or "1 render-blocking resources" (the German "offene(r) Befund(e)", "Hinweis(e)" and "1 Ressourcen" likewise), and the EN 301 549 note, the open-findings note and the summary intro agree in verb and pronoun with their number; the clause roll-up title of a batch report names the real number of clauses (55 of WCAG 2.2, not "all 50 WCAG 2.1"); German quotation marks are closed with “ instead of an ASCII quote, "unvollstaendig", "koennen" and "verlaesslich" are spelled with umlauts, and the summary intros use — instead of --.
- **Contrast:** text under `opacity`, over a CSS gradient or with a `text-shadow` is judged against the colours it is actually drawn with (`style-cascade` 0.3.2, as in barrierlab-cli): `opacity` is mixed into text and background, a gradient gives one pair per stop, a shadow can be the halo behind the glyphs. Before, `opacity` was ignored and a gradient was sampled across the whole box, also where no text lies (W3C ACT afw4f7, 09o5cg).
- **Text spacing:** the override for WCAG 1.4.12 is a constructed stylesheet adopted through the CSSOM instead of an injected `<style>` element, so a CSP `style-src` no longer blocks it and turns the check into a silent pass; where the page wins with a stronger `!important` and the override reaches no element, the rule is recorded as not run.
- **PDF:** German HTML-conformance schema findings are written from the checker's structured arguments (`html-conform` 0.4.2) instead of its English message: unexpected element, text and attribute, invalid attribute value and missing content now name the element, without the XHTML namespace or source position; the JSON `message` stays the checker's English (Refs #902-12).
- **PDF:** the accessibility sub-scores in the Management Summary ("Weitere Teilbereiche der Barrierefreiheit") come from the same breakdown as the JSON `summary.accessibility_score_breakdown` (eight areas, same numbers) instead of the seven-subcategory scores, which gave 98/95 next to 94 for the same findings; the seven subcategory scores remain in `detail.accessibility_subcategory_scores` (Refs #902-10).
- **PDF:** "Problemprofil: punktuell" no longer says "without structural problems" while "Wichtigste Risiken" lists a finding with wide reach or a structural fix; the badge text reads the same project-risk count (Refs #952-4).
- **Report:** three places wrote the wrong language: the Technical-level appendix named the element count and the selectors in German in every language (and the German count read "1 Elemente betroffen"), the SEO meta-issue table showed its severity in German in English reports, and the budget table showed "Error"/"Warning" in German reports (now "Fehler"/"Warnung").
- **Report:** counts agree with their nouns in more places ("1 step", "1 question", "1 level", "1 region", "1 basic issue", "1 H1 heading, 1 heading total, 1 issue", "1 WCAG finding group", the interactive-findings notes, and in the JSON text "1 language", "[1 entry]" and "1 hreflang entry"), the methodology's node, rule and finding counts use the language's thousands grouping, the SEO storage row reads "Browser-Speicher" in German reports, and a detected Zaraz without signals no longer reads "Detected ()".
- **Report:** more places wrote the wrong language or broke agreement: the batch overview card for broken internal links ("Broken Links" in German reports), the status of a broken crawl link without code and error ("Unbekannt" in English reports), the legacy-script rows of the performance chapter (German in English reports), the German findings "Link zur Impressum" (now "zum Impressum"), the module names Privacy and Commerce in the batch tables, "Screen Reader" in one German message, and "1 URLs audited", "1 technologies detected." and "1 Regel treten … auf" (singular forms and verbs).
- **Report:** the batch PDF states the batch decision: an "Overall rating" callout with the verdict, how many URLs passed and the reasons, and a failing batch's cover says so under the grade, as the single report does; the cover sentence is gated by legal flags like a single page (`verdict-batch-deficient` instead of "a very good result"), and the status title, legal key point and risk row follow the legal flags instead of critical findings alone (Refs #1039).
- **Report:** batch PDF numbers match their labels and the JSON: the cover counts "WCAG occurrences" (not "all modules"), the management risk view shows the `summary.management_risks` levels and rationales, the risk summary counts the pages at its level, module effect texts claim a clean state only without open high findings and with every page at 90 or above, the URL matrix column is "Accessibility", the page-type group's most common finding breaks ties by rule id in every language, the schema check's page kind has its own label, a balanced page-type mix is no longer an "Action needed" row, and the scope note, the `sitemap_http_issues` note and the manual-review share (29 of 55 criteria) no longer point at absent content (Refs #1039).
- **Batch:** inbound links are counted as distinct other audited pages, with relative link targets resolved against the linking page and links to the page itself left out. This changes JSON values: `site_analysis.consistency.orphan_pages.urls` no longer lists every page because relative links never matched, `site_analysis.consistency.wcag_cross_page` 2.4.5 `affected_pages` follows it, and `url_matrix[].inbound_links` no longer counts repeated links, self-links or only exact paths. The PDF notes on pages without an inbound link or without a path from the homepage say "1 audited page" in the singular (Refs #1039).
- **Report:** the batch PDF writes the run language in more places: word counts and kilobytes use the language's separators ("1,392" / "1.392", "0,0 KB"), the content-profile attributes are localized and no longer cut mid-word, module names read the same everywhere ("Barrierefreiheit", "HTML-Konformität"), the ranking table drops renderreport's German "Website-Ranking" title and its extra columns are labelled per language, the German action table says "Maßnahme / Ursache" and the keyboard section "Tastatur-Journey zur Barrierefreiheit", and a missing CSP directive is named in the German title. The URL matrix says "Inbound links" / "Outbound links", the module table's score column is "Average", the schema matrix is "Schema coverage by page kind", and counts agree with their nouns ("1 occurrence", "Present on 1 audited page", "1 of 5 tested pages has") (Refs #1039).
- **Findings:** findings outside the WCAG taxonomy (SEO, page health, security, mobile, HTML conformance, screen reader, UX, journey, commerce, privacy, keyboard journey) take their title from one Fluent message per rule id (`locales/{en,de}/finding-titles.ftl`) in both languages. This changes JSON values: `findings[].title` is now a readable English title instead of the check code ("Large DOM" instead of "Large dom", "Meta description" instead of "Description", "HTTP/1.1 only" instead of "Http1 only"); screen-reader findings are titled per WCAG criterion ("Screen reader: page regions not identifiable" instead of "Wcag 1 3 6"); HTML conformance findings carry the title of their rule family and, for a Schematron assertion, its rule id ("Redundant ARIA role (roles.unnecessary-list)" instead of "Assertion roles unnecessary-list"), so two rules no longer share "HTML-Zusicherung verletzt" in German; a missing structured-data property names its feature. The rule pages of the security checks show the same titles. Budget metrics, library names and the SEO heading issues keep their titles (Refs #1039).
- **Batch:** the structured-data graph compares only the entities a page declares: a node reference without `@type` (`"founder": {"@id": "…#person"}`) is no longer collected as an empty type, and an array `@type` is compared as its set of types. This changes JSON values: `site_analysis.consistency.schema_graph.conflicts` and `site_analysis.structured_data.entity_conflicts` no longer report "@type conflict: Person vs  vs Person" for consistently declared entities, and `schema_graph.findings` follows (Refs #1039).
- **Batch:** the management risk view and the outlier comparison round the batch averages of the accessibility and module scores instead of truncating them, as `summary.average_score` and the module averages already do. This changes JSON values: the scores in `summary.management_risks[].rationale` (Conversion, Trust, SEO, Performance & Mobile) and, where an average crosses a threshold, their `level`, and `internal_comparison.outlier_urls[].batch_average` and `delta_points`; pages at 95 and 96 now average 96 everywhere instead of 95 next to 96 (Refs #1039).
- **Report:** English PDFs and tables show HTML-conformance schema findings as readable sentences written from the finding's structured detail ("Element <style> is not allowed here.") instead of the validator's raw message with its XHTML namespace and position; the German report already did. The JSON `message` keeps the validator's output unchanged (Refs #1039).
- **Report:** a misconfigured security header (CSP `unsafe-inline`, missing directive, wildcard source and the like) gets the fix the security module gives for it on its finding card, so it now appears in the action plan of the batch and the single-page report next to the findings it ranks; a quick action cut from a fix no longer ends at a "bzw." inside its first sentence (Refs #1039).
- **Report:** the batch PDF reads as a cross-page report: the action plan's scope is the measured reach ("All audited pages", "2 of 5 pages", "One page") instead of a guess from the action's wording, and the closing section no longer repeats its first three actions with a bare rank; finding cards leave out a user impact that only repeats the problem and the single page's checker message with its line and column; the user line of the impact summary no longer reads "Very good" when barriers fail the check; lists that would name every page are merged ("Content profile per page") or retitled, a shared metadata value names "All audited pages" or the rest as a count, and only topics on several pages and pages more than one click away are listed (Refs #1039).
- **Report:** batch PDF wording matches its content: localized German criterion and module names, the defined band words, WCAG-labelled critical/high counts, intros naming the printed columns, ties disclosed, URLs and titles cut at path or word boundaries, no rule ids in titles and no duplicate schema table. The caching findings are now titled "HTML document without effective caching" and "Static resources without efficient caching" (JSON too) (Refs #1039).
- **Report:** each HTML-conformance heading rule has its own fix text: a section or article without a heading, an empty heading, a missing h1, a skipped level and an invalid `headingoffset` no longer share one recommendation that led with skipped levels (Refs #1039).
- **Report:** the batch action plan arranges the same findings as the top actions (`summary.top_actions`, the PDF's top-actions table) instead of every finding that had a fix text; the page-health and mobile checks (HTTP/1.1 only, inefficient caching, large DOM, small touch targets and the others) now carry a written fix in both languages, on their finding cards and in the single-page action plan too (Refs #1039).
- **Report:** the batch PDF opens with a cover like the single report's (domain, sample scope, average accessibility score with its band, WCAG occurrences, module averages) instead of the bare title page, where the long title broke at its hyphen (`Audit-` / `Report`). Page 2 now starts with its own heading, "Audit-Rahmen" / "Audit frame".
- **Report:** a module of the technical appendix no longer always starts on a new page: it follows the previous one when at least 30 % of the page is left (`soft-page-break` of renderreport 0.8.1). Short module tails no longer leave pages that are mostly empty; the sample report of casoon.de goes from 44 to 40 pages.
- **Report:** the Search Experience breakdown shows the weights the score was actually computed with (renormalized over the measured components, summing to 100 %), so the score can be recomputed from the rows. A line below the table names the components not measured in the run, and the intro lists only measured components (Refs #1134).
- **Report:** English PDFs no longer print the German rating words "Stark", "Solide", "Uneinheitlich" and "Schwach" (and "Intent-Fit") in the SEO profile score grid; they come from `locales/{de,en}/report.ftl` in the run language. `SiteState::label()` returns canonical English ("Strong", "Stable foundation", "Unstable", "Critical") instead of German; a test fails on German rating-label literals in `src/output` (Refs #1136).
- **Batch:** a reference finding whose cause no other finding on the page charges is listed in the batch aggregation: the Mobile touch-target finding (44 px) on pages where WCAG 2.5.8 (24 px) did not fire. This changes JSON values: `summary.top_actions` can include `mobile.small_targets`, and the PDF lists it under the most frequent violations; scores are unchanged (Refs #1039).
- **Docs:** five broken links on the project site point to existing pages again (the manual WCAG checks, the CLI and output contract) or to the repository file where no site page exists (accname differential, privacy findings).
- **Rules:** `keyboard/hidden-focusable` no longer counts a closed `aria-modal` box with an empty 0×0 layout (such as a closed cookie preference centre) as an open modal, so focusable elements in the hidden background stay a violation instead of a review (barrierlab `a11y-rules` 0.30.12). The a11y crates move from 0.30.11 to 0.30.12.

## [2.0.2] - 2026-11-05


### Changed

- **Report:** the "legally relevant finding" has one definition for the management card, the screen-reader BFSG callout and each finding's "BFSG-/EAA-Relevanz" row: an open, confirmed finding whose relevance is high or medium (Refs #952-2). The Legal card counts those findings (never fewer than `risk.legal_flags`) and is at least "medium" while one is open; the callout says "violations found" only for such a finding or a high-severity screen-reader blocker, low reading-order notes alone read "needs review". `risk.legal_flags`, the risk score, the verdict and all JSON field names are unchanged: `legal_flags` stays the narrower Level-A count, but `management_risks[].rationale` and `.level` of the Legal card follow the wider set.
- **Report:** `principle_coverage` (JSON and PDF) is scoped to the A/AA criteria the "N of ~55 checked automatically" statement counts; criteria that only emit review hints ran but are neither checked nor passed, so the totals (were 40) no longer exceed that statement (30) (Refs #952-5).
- **Library users:** public structs gained fields (`seo::headings::HeadingInfo.hidden`, `source_quality::SignalValues.total`); code that builds them with struct literals must add the fields.

### Fixed

- **Report:** the SEO heading check "Logical hierarchy" fails when the first heading a reader meets is not the H1 ("1 issues, first heading is H2"), like the structure signal and the screen-reader audit; headings hidden from everyone (`hidden`, `inert`, `aria-hidden`, not rendered) no longer count as first, so casoon.de's closed mega menu no longer makes its H1 "not the first heading" (Refs #952-1).
- **Report:** the 79 touch targets of one finding count as 79 occurrences (scope "Lokal · 79", complexity, project risk "findings affecting 10 or more elements"), not as 1 (Refs #952-3).
- **Report:** the "Performance & mobile" card lists high-severity findings of those modules and is at least "medium" while one is open, so a good score no longer puts it under strengths next to a high touch-target finding (Refs #952-3).
- **PDF:** the score-driver row of a module whose wording band was lowered by open severe findings says "Open severe findings limit the rating" instead of "Stabilizes the combined technical score"; the trust section prints the security module's own "n/8 security headers" count; a poor DOM size alone reads "high browser load from DOM size" instead of "page becomes usable late"; the performance section names the viewport the performance score belongs to, next to the Desktop/Mobile gauges (Refs #952-4).
- **Performance:** total blocking time without long tasks is `0` instead of `-0` (the empty float sum is negative zero), so reports print "0ms" (Refs #952-4).
- **PDF:** duplicates and empty values in the German report (Refs #952): repeated manual-check rows are grouped by criterion and hint with a count ("1.4.3 · Manuelle Prüfung · 4×"); action-plan card titles stay short (a whole sentence moves into the card body); module recommendations without impact data are a compact list instead of bare cards; the heuristic disclaimer is one note per AI-visibility section instead of the key of every row; rows without a value (evidence field names, "Seitentitel —", "Website —") are omitted through one helper; the lead sentence of the Sichtbarkeit chapter is no longer repeated; the print-layout hint names its cause instead of "wirkt riskant".
- **PDF:** no Rust debug output in report text (`Other("Service")` is now `Service`, also in the batch schema-type counts); "Search Experience" and "Quick Win" are German in the German report; the journey/SEO page-type labels say what they classify ("SEO-Seitentyp", "Journey-Einordnung", "Inhaltstyp"); the HTML-conformance table shows the localized rule family instead of the raw checker id (the id stays in the JSON).
- **UX:** the missing-imprint finding no longer states "legally required in DACH" for every site; the text names provider details neutrally.
- **PDF:** the German performance strip prints "7.594" DOM nodes, not "7,594" (the thousands dot was read as a decimal point); the page-health DOM finding names "HTML elements" so it no longer looks like a second count of the "DOM nodes" figure; the management risk "Vertrauen & Marke" is "Markenwirkung (aus Barrierefreiheit abgeleitet)" and no longer clashes with the measured trust-signal score (Refs #952-4).
- **PDF:** the three page-type rows say what they are ("SEO-Seitentyp", "Seitentyp im Schema-Abgleich", "Schema.org-Inhaltstyp"); a missing Twitter Card or Open Graph set shows "fehlt" instead of an empty detail; "Schema.org" shows "keine" instead of 0; the appendix lists finding titles instead of internal rule ids (Refs #952-6, #952-7).
- **Report:** singular/plural in signal details ("1 Entität", "1 Liste", "1 Beziehung", "1 Problem") in German and English (Refs #952-8).
- **PDF:** numbers and plurals in German text follow one convention: thousands grouped ("7.594", also in the tech-complexity sentences), decimal comma for CLS, vitals and CO2e, and counts select singular and plural ("Minifizierung von 1 Datei", "1 weiterer Befund", "1 Cookie") through Fluent plural selectors; `I18n::count_with` keeps a count numeric next to text placeholders.

## [2.0.1] - 2026-11-04


### Changed

- **Library users:** some public structs gained fields (`MetaValidation.kind`/`values`, `HeadingIssue.long_heading`, `OccurrenceDetail.text`, `ScreenReaderSummary`/`SrAuditReport` `localized_texts`, `ActionItem.hint`, `RoadmapItemData.hint`). Code that builds them with struct literals must add the fields.
- **Security:** the `module_scores` band in JSON now follows the finding-corrected wording band instead of the bare score band (see Fixed).

### Fixed

- **PDF:** HTML-conformance findings read in the run language: the validator's English prose and parser noise (`{http://www.w3.org/1999/xhtml}span at 190:12271`) is mapped by rule id and shape to a German sentence (`Unerwartetes Element <span> an dieser Stelle.`), anything unmapped falls back to the localized rule-family title. The position shows as "Zeile 190, Spalte 12271", "Element-Typen" lists the named elements instead of line numbers, and the rule key no longer appears as "Node". JSON keeps the checker's text (Refs #902).
- **PDF:** German reports no longer show English labels for finding categories (HTML-Konformität, Barrierefreiheit, Sicherheit), UX and journey dimensions (Klarheit der Handlungsaufforderungen, Einstiegsklarheit, ...), interactive-finding categories (Linktext), metric labels (Probleme, Touch-Targets, Sicherheits-Header, Blockierende Skripte), screenshot alt texts, the AI policy line (`KI-Training blockiert (konservativ)`), cache reasons inside German sentences and severities in tables. Evidence rows name their source ("JSON-LD", "Accessibility-Tree") and never print internal identifiers such as `structured_data.rich_snippets` (Refs #902).
- **PDF:** a finding outside the WCAG engine no longer prints its description twice; the action plan card of an HTML-conformance family shows the title as title and the fix hint as body; no empty brackets or dangling " — " in labels (criterion-less rows in the appendix, the audit-data row of SEO, which now also carries its interpretation) (Refs #902).
- **PDF:** German numbers use the decimal comma throughout (one formatter, `i18n::number`), singular and plural agree ("1 Linktext kommt", "Es wurde 1 Vorkommen erkannt", "1 Problemgruppe") through Fluent plural selectors (`I18n::count`), the score-derivation table is titled "Wie sich der kombinierte technische Wert zusammensetzt", the self-test hint is no longer shown on the content-model finding, and line breaks inside a heading no longer glue its words together (`Webseiten & Webanwendungen`). The hreflang and robots signals in the SEO profile say what they found instead of an empty or contradictory detail (Refs #902).
- **Audit quality:** an unanswered side check (other host variant, certificate details) no longer turns a fully measured page into a `partial` audit with a provisional rating (Refs #895). It stays a failed subcheck plus an `audit_flags` entry `side_check_unanswered` naming the check; lost page measurements still qualify the audit. See `docs/OUTPUT_CONTRACT.md`.
- **PDF:** the cover sentence now names the tier of the accessibility score it quotes and uses the certificate bands (90/75/60/40) for single and batch audits, so it can no longer read "stable" next to the certificate SEHR GUT. It used to pick the tier from the weighted technical value (Refs #896). New tier "stabil" for the certificate band STABIL; the band GUT now reads "gut".
- **Security:** the certificate details (protocol, cipher, subject, issuer, expiry, chain) were missing on nearly every run: the collector took only the first security-state event of the navigation, which carries no certificate yet. It now waits, within the same 750 ms bound, for the event that does.
- **PDF:** the "5 key measures" list no longer labels HTML-conformance, security and SEO findings "Accessibility" with an empty text; the action plan skips findings without a written recommendation instead of printing a card with an empty title.
- **PDF:** German cover sentence for the top tier no longer reads "eine manuelle Prüfung ersetzt dieser Wert nicht" (now "dieser Wert ersetzt keine manuelle Prüfung").
- **PDF:** the Security card explains a wording band below the band of its number (for example 95 with an open high-severity finding reads "Verbesserungswürdig") in one sentence under the card; the score is unchanged (Refs #896).
- **Report:** the German PDF no longer shows English sentences and titles for findings outside the WCAG engine (SEO meta, page health, technical SEO, mobile, security, UX, journey, dark mode, screen reader and more; Refs #898). Wording comes from each module's text function in the run language; JSON stays canonical English.
- **PDF:** the cover sentence of the top tier no longer says "no structural problem, the rest is polish" while a medium, high or critical finding is open; the wording follows the highest open severity, DE and EN (Refs #899). `interpretation.verdict_key` gains the values `verdict-tier-excellent-medium`, `-high` and `-critical`.
- **PDF:** HTML-conformance findings now enter the action plan and the "5 key measures" list: every checker rule id belongs to a written recommendation family (title and concrete fix hint, DE and EN), findings of one family collapse into one action, and a contract test enumerates all rule ids of the pinned `html-conform` version (Refs #899).
- **PDF:** the state label next to the certificate ("Strong / Stable foundation / Unstable / Critical") uses the certificate bands 90/75/60/40 as its score part, so the two can no longer name contradicting tiers (it used 88/70/50 before); open critical/high findings can only lower the label. `warn_below_score` (default 70) stays a documented verdict policy value and does not name a tier (Refs #899).
- **PDF:** the "Automatically checked" criteria in the WCAG coverage section are coloured from the run's own per-criterion state (the source of the principle ratios): a violated criterion is red, one that did not pass amber, only a passed one green, and a legend says so (Refs #902-1).
- **Security:** the band printed next to the Security score in the module table and overview and stored in the JSON `module_scores`/`detail.modules.security` `band` now follows the finding-corrected wording band instead of the bare score band, so "95 (Verbesserungswürdig)", the overview colour and JSON no longer name three different bands (Refs #902-2). JSON value change only, no field change.
- **PDF:** the "Security level" driver sentence and the "Header n/m" tile count the same eight core headers (`SecurityHeaders::core_presence`; the two CORS response headers are no gap) and no longer say "headers fully set" next to open findings or missing headers (Refs #902-3).
- **Screen reader:** the heading quality score counts a heading that anchors a document-level order problem (first heading not H1, H1 after H2/H3) as not good, from the same function that raises the reading-order issue, so it cannot read 100 next to that finding (Refs #902-4).
- **PDF:** the BFSG callout of the reading-order section no longer says "no violations" while a confirmed WCAG finding with BFSG/EAA relevance "Mittel"/"Hoch" is open; and a recommendation card says "may be legally relevant under BFSG/EAA" only when the finding's own relevance is medium or high, not from its severity alone (Refs #902-5).
- **PDF:** the tech-complexity driver classifies on the DOM node count it prints, so a 7,000-node page is no longer "Gering" (Refs #902-6); the HTML hub page type reads "Hub / Portal" in the SEO profile like in the journey section (Refs #902-7).
- **PDF:** the action plan carries a card for every measure of the "5 key measures" list: a good site no longer cuts them from its two-item plan, and security, mobile, performance and SEO measures get a card in a new "Other modules" group (Refs #902-8).
- **PDF:** a short note under "Problem clusters" explains that a cluster needs two findings, so the shorter table next to the category overview is no longer unexplained (Refs #902-9).
- **PDF:** the per-viewport occurrence sentence counts desktop occurrences over the same violations the desktop score uses (including the shared page rules that run on the mobile pass), so "1 on desktop and 2 on mobile" no longer sits next to equal scores (Refs #902-11).

## [2.0.0] - 2026-11-04

### Added

- **Privacy:** PDF report (Refs #872): the single-page report gets a chapter "Privacy indicators — first visit" (checks with their result, providers contacted before any consent choice with category, stated seat and request count, indicators with confidence class and evidence such as cookie names), and the batch report an aggregate section (indicators and recurring providers by affected pages, check results across pages, one compact row per page; no per-page sections). The scope (phase A, no interaction) is stated, wording is descriptive with no legal verdict, and parts that were not measured read "not measured", never clean. DE and EN; JSON unchanged.
- **Privacy:** new module `privacy` (opt-in `--privacy-check`, not part of `--full`; Refs #871): after the audit one more visit in a clean browser context is classified with `web-checks` 0.6.1 into six technical checks (tracking requests, non-essential cookies/storage, visitor-IP transfer to fonts/CDN/embeds, third-country provider hint, no consent platform despite trackers, privacy policy/imprint link missing or without target). Findings carry a confidence class (`evidence`, `indication`, `manual-check`); there is no compliance score and no legal verdict. Every check reports `found`, `not_found`, `not_applicable` or `not_measured`; a failed or partial capture reads `not_measured`, never clean. Result in `detail.modules.privacy`; findings also appear in `findings[]` under the domain `privacy` (score-neutral, indications as review items); the first-visit capture additionally records consent-platform traces and the anchors of the document (collector `privacy.first_visit` method version 2). Phase A only (no interaction); linked policy pages are not fetched.
- **Privacy:** `privacy::collect_first_visit` captures what a first visit leaves behind in a clean browser context (no stored consent, no interaction, no Do-Not-Track / Global Privacy Control): every request (URL, host, resource type, initiator), all cookies of the context (attributes, never values) and the `localStorage` / `sessionStorage` keys of every frame origin, as raw canonical English data under the new collector `privacy.first_visit`. A page that cannot be loaded or a part that cannot be read is a failed or partial collection, never an empty capture. Library API only; findings and report follow (Refs #870, #875).
- **CI:** new job `macos-managed-browser-smoke` installs Chrome for Testing on macOS arm64 with `auditmysite browser ensure --yes` (system browsers moved away, temp `HOME`), audits a local fixture with it and checks `measurement_profile.browser` (`chrome_for_testing`, origin `managed`, installed version). Upstream publishes no checksums, so only TLS and archive structure are verified (Refs #855, #856).
- **CI:** the full QA runs the real-Chrome browser detection, failover and pool tests (#854, #856) on the Ubuntu runner.
- **CI:** the native smoke CLI audit starts its fixture server detached (PowerShell `Start-Process` on Windows), waits until it answers (30 s bound) and prints the server log on failure; the Windows leg had intermittently seen `ERR_CONNECTION_REFUSED` (Refs #856).
- **CI:** new full-QA job `native-browser-smoke` (and thereby a release gate) runs the browser detection and pool tests plus a CLI audit of a local fixture natively on macOS arm64, Linux x64, Linux arm64 and Windows x64 (Edge), checks that `measurement_profile.browser` names that platform and browser, and writes OS/arch, browser version and commit to the job summary (Refs #854, #856). The process helpers of the two test files now also run on Windows.
- **Browser:** on Windows the browser version is read from the version folder next to `chrome.exe`/`msedge.exe` instead of starting the binary with `--version`; Edge on a hosted runner never answered and was rejected as hanging; Windows (MSVC) binaries now reserve an 8 MB main-thread stack, the 1 MB default overflowed in a debug build (Refs #854).

- **Audit contracts:** `audit_scope.measurement_profile.browser` (profile version 3) records which browser measured: product, version, origin, OS/architecture, headless mode and whether a failover happened (number of discarded candidates), without paths or launch flags. A profile without it or with a contradictory record fails as the new contract code `browser_provenance`; a replay compares the browser by identity; a batch lists every distinct browser in `summary.measurement_browsers` instead of averaging a mix away (Refs #787).
- **Browser pool:** `tests/browser_pool_test.rs` (Chrome, local fixtures) covers context isolation and disposal, permit accounting, failed and hung pages, cancellation and shutdown; `scripts/bench-pool.py` measures wall time, peak RSS and missing pages of the CLI against a local server, results and a draft for native platform smoke jobs in `docs/browser-pool.md` (Refs #856).
- **Browser:** consent-based bootstrap of a managed Chrome for Testing. An interactive terminal on macOS ARM64 or Linux (x86_64, ARM64) that finds no browser is asked once (source, destination, approximate size); non-interactive, CI and `--quiet` runs never download or ask and keep the existing error. `auditmysite browser ensure --yes` is the explicit opt-in, `browser install --offline` uses only a previously validated managed browser. Windows is never offered a download (Edge only). Linux ARM64 uses the official `linux-arm64` asset (Chrome for Testing 153.0.8001.0 and later) read from the publisher manifest (Refs #855).
- **Browser:** the installer is transactional: exclusive lock, bounded download (size, total and stall time, announced length), safe extraction (path traversal, links leaving the tree, overwrites, entry and size bounds), binary and `--version` check, headless CDP smoke test, atomic promotion with rollback; the previous installation survives any failure and leftovers of crashed runs are cleaned up or restored. `install.json` records what was verified. Upstream publishes no checksum or signature, so none is claimed (limits in `docs/chrome-dependency.md`) (Refs #855).
- **Browser:** `browser detect` and `doctor` show the selected browser, the usable alternatives and the reason for every unusable candidate; each candidate is started headless over CDP (time-bounded) before it counts as usable. Discovery has a fixed order (system install, user-level install, `PATH`), de-duplicates by canonical path and labels each source. An automatically selected browser that fails to start hands over to the next one, with every attempt kept in the error (Refs #854).
- **Validation:** The ACT harness also writes `earl.json`, an EARL JSON-LD report (`failed`, `cantTell`, `inapplicable`, `untested`; never `passed`, because passed and inapplicable cannot be told apart), rules in `docs/ACT_COVERAGE.md` (#838).
- **Validation:** `tests/act_testcases.rs` (`#[ignore]`, Chrome) runs auditmysite against the W3C ACT test cases of every `full` + `active` rule in `docs/act-mapping.json` and writes `results.json` / `report.md` with a verdict per test case and a consistency level per rule. `scripts/act-fetch.sh` downloads the pinned ACT commit into a cache and checks a content digest; nothing is copied into the repository. First run of the starter set: 100 of 118 test cases agree, deviations are listed in `docs/ACT_COVERAGE.md` (#837).
- **Docs:** `docs/act-mapping.json` maps internal rule ids to W3C ACT rule ids with a coverage level (full, partial, none, unclear), explained in `docs/ACT_COVERAGE.md` together with missing-rule candidates and a first submission set (#836). `tests/act_mapping.rs` checks that every mapped rule id exists.
- **Validation:** new contract code `viewport_score`: a dual-viewport report whose `score` exceeds the 70 % mobile / 30 % desktop accessibility value of its own `viewport_scores` is rejected (Refs #781).
- **Docs:** The README shows the audit flow and the module weights of the overall score as charts generated with chartlet (`docs/img/*.json` → `*.svg`, light and dark).
- **Validation:** `output::format_ai_json`, `terminal::render_single_report[_for]`, `terminal::render_batch_report` and `technician::finding_rows` now validate before they output and return `Result<_, ReportContractError>` (API change); a contradictory report is refused with codes and data paths, covered by `tests/validation_path_matrix.rs` (Refs #790). Evidence references and automatic rule-logic-change detection are deferred to 2.1; `EVALUATION_VERSION` stays the documented manual guard.
- **Audit contracts:** Frames are accounted for per frame: `audit_scope.frame_rules` names the rules every audited iframe must report and `frames.audited[].outcomes` holds one outcome per rule and viewport (`frame_rule_outcome_missing`, `_duplicate`, `_unexpected`, `_above_level`). `audit_scope.rule_filter` records the `[rules]` filter, so a tree or inline rule that ran although the filter removes it fails as `rule_outcome_filtered`. `audit::CONTRACT_CODES` lists every validation code and `docs/OUTPUT_CONTRACT.md` explains them (#778). `audit_scope.requested_subchecks` now lists the collections of every requested extra check (also the four DNS lookups and, with the `ai-transparency` feature, the image-URL collection), and a requested one without a record fails as `requested_subcheck_outcome`; the pipeline applies that check once the extra-reload checks have recorded. The state a result was measured in is the measurement profile (session policy, `state_id`, storage-state digest), not a separate axis.
- **Collection contract:** `tests/evaluate_site_inventory.rs` scans `src/` for every place that evaluates script in the browser and fails when a file with such a site is neither tied to inventoried collectors nor on an exemption list with a reason, or when its number of sites changes; score assertions now cover every scored module (`a_lost_scoring_collection_leaves_no_measured_score_in_any_module`), and the Chrome suite adds real failures (rejected exclusion selector, broken performance probes); each of the 17 capture entries has its own counter-case, `AddScriptToEvaluateOnNewDocument` is a scan marker, and the file-to-collector mapping is checked against the code (the collector's static is used, the file is reached by the recording code) (#777).
- **Performance:** `--perf-runs N` (1–9, default 1) measures each throttled profile N times; the median-score run is reported and `throttled_performance[].spread` holds min/median/max of LCP, TBT, CLS and score plus the runs that measured (#791). Single URL with performance checking only.
- **Audit contracts:** `audit_scope.measurement_profile.extra_checks` lists the opt-in extra checks of the run (`--check-ssr-content`, `--isolate-third-party-impact`, `--ai-transparency`, `--dns-check`); a stored run with other extra checks is another measurement (#788).
- **Findings:** A missing `<h1>` seen by SEO, UX, Journey and the accessibility journey is now one cause (`page.h1.missing`) in `findings[].contract.cause`; only the SEO finding deducts, the others are indicators/risk references. The taxonomy entry `a11y.main_heading.missing` no longer claims WCAG 1.3.1 (best practice, #779).
- **Best practices:** AngularJS advisory now cites GHSA-2vrf-hf26-jrp5 (`<= 1.8.3`, no patched release) and has a test over its existing releases; Prototype and MooTools stay unreviewed notices (#773).
- **Interactive:** Journeys that can change page or account state (`form_error_submit`, `add_to_cart`, `quantity_stepper`) run only with `--allow-state-changes` on top of `--interactive full`; without it a run only observes. The permission is stored in `audit_scope.measurement_profile` (`read_only`, `state_changing_journeys`) and in the cache key; skipped candidates report `state_change_not_allowed`.
- **Collection contract:** the `COLLECTORS` inventory now covers the capture layer (navigation snapshot, AX tree, consent, exclusion scope, frames, page stability, rule execution, one collector per journey kind). A lost capture shows up in `module_runs[].subchecks[]` instead of reading as "no redirects", "no frames" or "nothing excluded"; validation rejects collections outside the inventory or without a reason (`collector_unknown`, `collection_state_unexplained`) and `collection_gap_scored` covers every scored module (#777).
- **Replay:** `auditmysite replay <snapshot.json | cache directory | URL>` evaluates a stored snapshot without browser or network and reports it with `execution.environment.source: replay` and the verdict as exit code. `--session`, `--state-id` and `--storage-state` given to it are assertions about the stored measurement profile: a snapshot measured under another one is refused (`ReplayError::OtherMeasurement`, naming field, stored and asserted value) instead of being shown as the same measurement; `--dns-check`, `--check-ssr-content`, `--isolate-third-party-impact` and `--ai-transparency` are refused, because a replay shows the checks its run recorded. `--reuse-cache` answers through the same replay (`source: cache`); an unreadable, incomplete, version-mismatched or differently configured entry is a miss that prints its reason (`CacheMiss`), and the lossy reconstruction is no longer used for cache hits. `tests/replay_paths_test.rs` (Chrome, local fixture) checks that fresh run, cache hit and replay give one canonical model and that a single-page app whose content changes after a client-side navigation is explained by its measurement profile (`audit::profile_differences`).
- **Snapshot:** `snapshot.json` now holds the whole collected report, the document identity (requested/final URL, status, redirects), the run language and the versions it was written under (snapshot schema, fingerprint, collection contract, measurement profile, evaluation, decision contract, rule-set digest). `audit::replay` evaluates it without browser or network into the same model as the fresh run; `output::format_json_replay` exports it with `detail.module_detail: full`. Incomplete or version-mismatched snapshots are reported as such (`ReplayError`) and are a cache miss, never read under current semantics. Cache entries of earlier builds are not reused. Details: [Snapshot, replay and validation paths](https://github.com/casoon/auditmysite/blob/main/docs/OUTPUT_CONTRACT.md#snapshot-replay-and-validation-paths).
- **Validation:** `tests/validation_path_matrix.rs` checks that every fallible export entry refuses contradictory data and that unchecked `normalize()` calls in `cli`, `output` and `studio` do not grow.
- **Navigation:** `navigation.redirect_chain` lists the main document's redirects (URL and status, in order) next to `requested_url`, `final_url` and `redirect_count`.
- **Batch:** `--sample-strategy first-n|stratified` (default `first-n`) chooses how `--max-pages` picks URLs; `stratified` draws deterministically and round-robin across URL-structure groups (language prefix, first path section, non-HTML extension), so a large section cannot crowd out the rest. `sample.selection` is `stratified` and `sample.strata[]` lists candidates and picks per group; it is still a sample, not a statement about the unaudited pages.
- **Audit contracts:** `audit_scope.requested_rules` now covers the AX-tree, page and inline rules as well as the shared ones, each with the viewports it runs in (derived from the rule registrations, level and `[rules]` filter); `audit_scope.wcag_level` records the level. Validation rejects a missing outcome per viewport (`requested_rule_outcome`), a doubled one (`rule_outcome_duplicate`) and a rule that ran above the level (`rule_outcome_above_level`). A failed page-rule executor counts as one failed check, not once per concrete rule. A requested HTML content-model check whose collection delivered nothing is now an errored outcome instead of a silent gap. A rule split over two executors (`context/on-input`) keeps one outcome per viewport, and the placeholder "not yet adopted" entry no longer duplicates ids a page rule owns.
- **Audit contracts:** `audit::support_matrix` states for each opt-in extra check (`--isolate-third-party-impact`, `--check-ssr-content`, `--ai-transparency`, `--dns-check`) what it needs and what each mode (single, batch, cache, replay) does with it; `Args::validate` refuses a combination the run cannot execute, with the reason, instead of silently switching the check off (#788).
- **Performance:** `performance.score_details.partial` is `true` when not all four core metrics (LCP, FCP, CLS, TBT) were measured (#769).
- **Batch:** `summary.coverage` and `attempted_url_count` are part of the JSON schema; URLs selected but never started are counted as `not_attempted_urls` and make the batch decision `incomplete_scope` (#768).
- **JSON:** `pages[].detail.module_detail` says what `detail.modules` holds (`full`, `omitted` in a batch, `not_restored` in a cache replay), so an empty module block is not read as "nothing found".
- **Architecture:** `tests/architecture_test.rs` fails when an analysis module imports `cli`, `output` or the audit orchestration beyond a shrinking baseline.
- **Session:** `--storage-state FILE` (Playwright-style cookies and localStorage) starts every page from a declared login, consent or SPA state; `--state-id` names it. `audit_scope.measurement_profile` records the name, the file's SHA-256 and the counts — never the values — and the state is part of the cache key.
- **Session:** `--session isolated|shared` (default `isolated`) chooses whether the pages of a run share cookies and storage; isolated pages run in a browser context of their own, so audit order and repetition cannot change a result. The choice is stored in `audit_scope.measurement_profile` (`version`, `session_policy`, `read_only`, `state_changing_journeys`) and in the cache key; `--interactive basic` is a read-only run, `full` lists the journeys that can submit forms or change a cart.
- **Batch:** `summary.score_spread` (min, median, max, standard deviation, five worst pages) and `summary.selection_profile` (audited pages by page type and language, unknowns counted) accompany `average_score`; a `first_n` selection is documented as valid for the audited pages only, not as a representative sample of the site.
- **AI transparency:** `ai_transparency.coverage` counts attempted, checked and limit-skipped images and failed fetches by reason (`redirect_not_followed`, `oversized`, `timeout`, `host_not_public`, …).
- **Security:** `security.fetch` records where the analysed headers came from (`http_probe`, method, status, requested and final URL, rejected `HEAD` status); `security.document_match` records whether the probe ended on the document the browser audited.
- **Audit contracts:** A format-independent validation boundary checks normalized page and batch data before live results are returned, final runs are persisted, or CLI reports and library exports are generated. Contract failures provide stable codes and data paths; honestly qualified partial results remain usable.
- **Validation:** JSON export rejects contradictory scores, execution outcomes and missing rule findings.
- **Release:** Version 2.x requires completion of the 26 foundation-audit issues and their tracker in the 2.0 milestone. Missing issues, open prerequisites, non-completion closures and GitHub API failures block the release before artifact builds.
- **Batch:** `summary.root_causes[]` lists finding patterns that recur on two or more pages, with all URLs, occurrence count and confidence (`confirmed` same markup, `likely` same pattern above the coverage thresholds, `open` otherwise); `id` matches `findings[].patterns[].id`.
- **JSON:** Every finding carries a stable `id` (`F-` and eight hex digits) from its rule, and `patterns[]` with the element patterns of all its occurrences (normalized selector, occurrence count, `RC-` id that is the same for the same rule and pattern on every page); `pattern_count` gives the full number.
- **JSON:** Every collector (JavaScript, CDP, HTTP, DNS) reports its outcome in `module_runs[].subchecks[]` with `state` (`measured`, `empty`, `partial`, `failed`, `unsupported`, `not_applicable`), `method`, `method_version`, `reason_code` and `scoring`.
- **Findings:** Problems collected by every module now reach `pages[].findings` under one `contract` (domain, source, outcome, applicability, cause, scoring responsibility); `pages[].finding_inventory` accounts for each of them, and a lost finding fails validation. Details: [Finding contract](https://github.com/casoon/auditmysite/blob/main/docs/OUTPUT_CONTRACT.md#finding-contract).
- **SEO:** `--expect-indexable` (implied for sitemap runs) makes `noindex` a technical blocker that caps the SEO score and warns, or fails with `[verdict] fail_on_technical_blockers`; without a declared goal it is a finding to review. Details: [Indexability](https://github.com/casoon/auditmysite/blob/main/docs/OUTPUT_CONTRACT.md#indexability).
- **report-lint:** `indicator_carries_no_weight` flags a module that contributes to the overall score without a weight, or an indicator with a weight or a letter grade.
- **Heuristic signals:** Every heuristic module carries a versioned `signal_contract` stating what its score may be read as and that it is `unvalidated`; a pre-registered, blind calibration harness is in place, its reference set still empty. Details: [Calibration](https://github.com/casoon/auditmysite/blob/main/docs/calibration.md).


### Changed

- **Migration:** 2.0 is a major release with breaking JSON, Studio, summary-feed and library changes, each marked "Breaking" below and collected in one table in the [2.0 migration guide](https://github.com/casoon/auditmysite/blob/main/docs/guides/migration-2.0.md). The JSON finding and decision model (`auditmysite.decision/2`) is described in the [output contract](https://github.com/casoon/auditmysite/blob/main/docs/OUTPUT_CONTRACT.md#decision-contract); library callers use `normalize_checked` instead of `normalize`, and `audit::Baseline` is gone.
- **Privacy:** quality measurement for `--privacy-check` (Refs #873): a 30-page browser corpus in real Chrome (CI browser step), 15 hand-labelled reference pages replayed offline from sealed captures, and a manual live run (`scripts/privacy-reference.py live`); figures, method and blind spots in `docs/privacy-findings.md`. No change to findings.
- **Dependencies:** barrierlab 0.27 (`a11y-report`, `a11y-rules`, `a11y-dom`, `accname` 0.27.0) and `web-checks` 0.7.0 (Refs #779). The host demotion of best-practice findings (`demote_best_practice`, `best-practice` tag filter, convention prefixes) is gone: `a11y-rules` now reports `headings/h1-missing`, `headings/skip-level`, `landmarks/*`, `lists/empty`, `lists/role-redundant`, `aria/role-redundant`, `patterns/tooltip-unreferenced` and `zoom/viewport-*` itself as `REVIEW` with `Basis::BestPractice`. Reports, scores and JSON are unchanged: those findings stay review items with the tag `best-practice`, deduct nothing and are not counted as a WCAG failure; the data-display convention (`viz/*`, `display/*`) stays a failure under its criterion. No new JSON field.
- **Privacy:** `web-checks` 0.7.0 adds the providers Fathom Analytics, Carbon Ads and Mapp Intelligence (Webtrekk); `--privacy-check` now reports them as trackers contacted before consent instead of leaving their hosts unclassified (Mapp: its cookies; its request goes to a first-party subdomain). The browser corpus gains three cases (33), the reference labels for heise.de and getbootstrap.com name the three trackers as expected findings (re-sealed), and the live run reaches 22 of 22 provider-level findings with no false positive; figures in `docs/privacy-findings.md`.
- **Dependencies:** `web-checks` 0.6.1: the Meta cookies `_fbp` / `_fbc` are classified as advertising (provider `meta-pixel`), no longer as social; the privacy corpus pins both (Refs #873).
- **SEO:** the broken-internal-link check (`seo.broken_links`) has a 20-second wall-clock budget; before, up to 50 targets in waves of 8 with 5 s each for `HEAD` and `GET` could hold an audit for over a minute when the host accepts no connection, and targets still open at the deadline count as unanswered, so a check that answered nothing is `failed` instead of "no broken links" (Refs #792)
- **CI:** every third-party GitHub Action in `ci.yml`, `release.yml` and `pages.yml` is pinned to the commit SHA of its current tag (tag as comment), the same way the already-pinned ones are; Dependabot keeps watching them (Refs #812).
- **Performance:** the HTML-conformance check (`html_conform::check`) runs on a blocking thread instead of an async worker, so a slow page no longer stalls the runtime; findings and scores are unchanged (Refs #827).
- **Pages:** the project site uses the current shared theme (0.12.6).
- **Wording:** the display texts of AI visibility, content visibility and the search experience score ("quotable"/"zitierfähig") now describe compact, self-contained sections and claim no quotability or citation; JSON field names and dimension ids are unchanged (Refs #784).
- **AI visibility:** the texts of the structure signals (article schema, short paragraphs, lists, content depth, canonical URL, publisher markup) describe the structure that is present and no longer speak of quotable content, source references or authority (#784).

- **Contributors:** PRs and main pushes use one browser-free Quick CI job with an always-reported check for prose changes. Full browser, PDF, corpus and security QA runs manually or on the exact release tag before packaging; production-feature tests include PDF and AI transparency, with PDF rendering smoke kept separate.

- **Browser:** `browser install` is idempotent: with a valid installation of the requested version it returns without network access (`--force` reinstalls); a `--version` argument is validated before it is used in a URL; the not-found error names Edge for Windows and the opt-in commands (Refs #855).
- **Browser:** Platform contract: macOS ARM64, Linux x86_64/ARM64, Windows x86_64 with Microsoft Edge only (Chrome is not discovered and an explicit Chrome path is refused with advice). Managed installs do not exist on Windows or Linux ARM64. An unusable `--browser-path` or `AUDITMYSITE_BROWSER` now fails with its reason instead of switching browsers (Refs #854).
- **Breaking, JSON/Studio contract:** the certificate moves into the decision (`auditmysite.decision/2`): `decision.certificate` is a language-free kind (`very_good` … `not_passed`), derived once from the accessibility score and the risk veto. `summary.certificate`, `pages[].certificate` and the Studio `certificate` fields are removed; snapshots of `decision/1` are cache misses. Migration table: [Decision contract](https://github.com/casoon/auditmysite/blob/main/docs/OUTPUT_CONTRACT.md#decision-contract) (Refs #781).
- **Docs:** The README is a landing page (about 210 lines instead of 890). The detail moved verbatim into docs pages: feature scope, CLI and output contract, typical workflows, report modes, comparison with other tools, batch audits, requirements, build from source, the barrierlab boundary and development. Nothing was removed; the README links to each page.
- **Tests:** The reviewed score bands of `gov.uk` (85–100), `berlin.de` (40–75) and `basf.com` (15–50) and the upper bound of `dm.de` (68) in `tests/fixtures/reference_sites.json` follow the 2.0 changes (best-practice advice no longer a failure, content-model false positives fixed); reasons in each entry's `notes`.
- **Dependencies:** `html-conform` 0.3.3 → 0.3.4 (pulls `relax-ng` 0.2.3, `xpath-eval` 0.2.3, `schematron-engine` 0.2.1). The HTML-conformance check is much faster per page (upstream measured 8–10 ms instead of 250–900 ms for the RELAX NG stage on typical pages); findings and scores are unchanged on the pages compared.
- **Transport:** The browser's navigation capture now exists before modules are derived, so SEO (`technical.https`, `no_https`), Source Quality and AI Visibility judge the served document instead of the requested URL; the security analysis is re-judged under the document's transport when the probe ended elsewhere (an `https://` entry that went through cleartext). Covers both redirect directions end to end (#775).
- **Wording:** The AI-readiness dimension is named "Compact section structure (unvalidated)" / "Kompakte Abschnittsstruktur (ungeprüft)"; it describes page structure and predicts no citation likelihood (#784).
- **Audit contracts:** `ExpectedProfile` can assert `extra_checks`; the unused `Support::NotRun` state of the support matrix is removed (#788). `extra_checks` is documented in `OUTPUT_CONTRACT.md` and the JSON schema.
- **Batch:** The presentation model carries no stand-in 0 for an unmeasured average (#768); validation rejects a stratified sample whose strata do not add up to the audited URLs (`sample_strata`, #791).
- **DNS:** A resolver that cannot be built records all four checks as failed (`dns_resolver_unavailable`) instead of leaving no trace (#776).
- **Tests:** `state_changes_test` and the new `perf_runs_browser` run in the E2E job and `release-check.sh` (#787, #791); demotion tests cover every shared best-practice id (#779); terminal and batch preservation tests (#780).
- **Docs:** README and `docs/calibration.md` state that no heuristic signal is validated in 2.0 (`signal_contract.validation.status = "unvalidated"`) and that its score is not evidence of AI citation, visibility, user quality or source truth; the reference-set labelling follows after 2.0.
- **Migration:** the infallible `audit::normalize` is `#[deprecated]` with `normalize_checked` as the 2.0 path; the CLI no longer calls it (#790).
- **Snapshot:** the `rule_set` digest covers AX-tree, page and inline rules as well as the shared rules, and the content fingerprint (version 4) includes contrast violations and the mobile, design-quality and dark-mode measurements, so a style-only change is detected (#790). Older cache entries are misses.
- **Architecture:** `WcagLevel` moved to `wcag::level` (still exported from `cli`); the backward-import baseline shrinks from 32 to 3 entries (#790).
- **Transport:** `document_is_https()` (used by AI visibility and source quality) now also reads `navigation.redirect_chain`: a navigation that dropped from `https://` to `http://` on the way is not secure even if it ends on `https://` (#775).
- **Transport:** Source Quality's HTTPS signal and AI Visibility's citation input judge TLS from the document the browser was served (`final_url`), not the requested URL; an `http://` entry that redirects to `https://` counts as secure, an `https://` entry that ends on `http://` does not.
- **WCAG:** A shared-library finding tagged `best-practice` without a criterion (missing `h1`, skipped heading level, landmark and redundant-role advice, …) is reported as a review hint, no longer as a confirmed WCAG 1.3.1 failure that lowers the score; a page with only an `h2` no longer fails 1.3.1.
- **Batch:** A batch in which no URL produced a report has no average: `summary.accessibility_score` and `summary.overall_score` are `null` (schema: `integer | null`), not `0`; the denominator is `summary.coverage.succeeded` (#768).
- **JSON:** A module with a partial or missing measurement no longer repeats its subset score as the page or summary `<module>_score` (`null`); it stays in `module_scores` (marked `partial`) and in the module detail. CLS-only performance used to read 100 (#769).
- **CLI:** `--ai-transparency` with a batch input (`--sitemap`, `--url-file`, `--crawl`) is refused instead of printing a note and doing nothing (#788).
- **Batch:** `summary.coverage` counts discovered, selected, attempted, succeeded, blocked and failed URLs separately; `average_score` and `url_count` stay over succeeded URLs. A batch with failed or blocked URLs is never `Complete` or PASS (verdict `warn` with `incomplete_scope`), and a batch where no URL produced a report is `fail` (exit code 2).
- **Audit scope:** `--isolate-third-party-impact` and `--check-ssr-content` now also run in batch mode (sitemap, URL file, crawl). They are listed in `scope.requested_subchecks`, and a requested isolation pass that cannot run records `not_applicable` or `failed` in `module_runs[].subchecks[]` instead of leaving no trace.
- **Findings:** `confidence` and `verification` follow from detection method and the finding's own evidence (new `assurance`), not from rule-id substrings: UX/Journey findings and unlocated WCAG findings ask for review, measured contrast failures are confirmed. Details: [Finding assurance](https://github.com/casoon/auditmysite/blob/main/docs/OUTPUT_CONTRACT.md#finding-assurance).
- **AI Visibility:** The disclaimer and signal texts no longer imply citation likelihood or trust effects: the score counts structural signals and is not externally validated. The PDF labels every heuristic estimate as not externally validated.
- **Decision:** Breaking: one versioned decision under the stored `[verdict]` profile is shown by terminal, JSON, summary feed, Studio, PDF, batch counts and exit code alike; before, only the exit code honoured a custom profile. JSON `verdict`/`verdict_reasons` become `decision`. Details: [Decision contract](https://github.com/casoon/auditmysite/blob/main/docs/OUTPUT_CONTRACT.md#decision-contract).
- **JSON:** Breaking: `summary.score` (alias of `overall_score`) is removed; `report-lint` flags it as `score_alias_removed`. Batch `summary.verdict_key` is renamed `score_band_key` (a narrative band, not the decision); batch `total_violations` and `violated_rule_count` count WCAG only, like the single report.
- **Summary feed:** Breaking: `score` is replaced by `accessibilityScore` and `overallScore`; `grade`, `label` and `medalColor` are bands of the accessibility score (the grade used to be banded from the overall score); `verdict` and `verdictReasons` are added; `ruleTypes` counts WCAG rules.
- **Studio:** Breaking: the response and history entries carry `decision`; `executive_summary.verdict` is renamed `score_band_sentence`.
- **DNS:** CAA and DNSKEY are looked up on the host and its parent domains; `caa_present`, `dnssec_detected` and `mx_present` are `null` when the resolver gave no answer.
- **Performance:** Each core metric (`performance.lcp`, `fcp`, `cls`, `tbt`) and sub-analysis reports its collection state; a throttled profile without all four core metrics has no score (`score: null`) and is not adopted as the canonical measurement.
- **Performance:** LCP is the last candidate before the read, also one painted after `load`; TBT counts long tasks over FCP→TTI (Lighthouse window) instead of up to load + 100 ms. TTI is the end of the last long task before the first 5 s quiet window.
- **Scoring:** A module that lost a collection its score depends on is shown as partial and no longer counts toward the overall score; derived indicators are not computed over a failed module.
- **Scoring:** The overall score always uses the published module weights, including dual-viewport audits. Incomplete performance measurements and unchecked HTML conformance do not contribute; estimated Speed Index remains diagnostic. Principle coverage uses execution records instead of assuming every catalogued criterion passed.
- **Security:** Security-only audits also collect the JavaScript library checks. The known Handlebars advisory range includes versions below 4.7.10 and describes conditional exploitability.
- **Security:** Library advisory boundaries follow the current advisories: Lodash below 4.18.0, Underscore below 1.13.8, Bootstrap before 4.0.0 (end of life) and 4.x below 4.3.1, and every AngularJS version (end of life).
- **Accessibility:** Breaking: the 2.1.2 keyboard-trap check runs under its finding id `keyboard-trap`; `[rules] disabled = ["keyboard"]` no longer matches it. Its page-wide note appears only on pages with something focusable, the 2.5.2 pointer note only on pages with something a pointer can operate.
- **Accessibility:** Contrast and link-colour checks, and the open-popover check, also judge content in same-origin frames. An open popover or menu without a name is listed for review instead of reported as a violation.
- **CLI:** After the audited pages, the batch progress bar shows the sitemap check as its own stage instead of resting on the last page count.
- **Libraries:** Affected library versions come from a versioned advisory table, now the data file `src/best_practices/advisories.json` (schema version, per-entry id, CVE aliases, affected ranges, fixed version, source URL and review date; update process in `docs/advisory-data.md`). The file is validated when loaded: unknown fields, duplicate ids, unchecked libraries, inverted or overlapping ranges, non-HTTPS sources and malformed dates are rejected. `vulnerable[]` entries list the matching `advisories[]`; `detected[].version_parsed` marks versions that could not be read, which are neither flagged nor cleared.
- **Libraries:** `advisories[].review_status` is `reviewed` or `unreviewed`; ranges carried over without a source check (parts of jQuery, Bootstrap tooltip XSS, Prototype, MooTools) are reported as unreviewed and marked as such in the PDF. `exploitability` is `unconfirmed` or, when only end-of-maintenance notices matched, `not_applicable`; there is no `confirmed` state.
- **Dependencies:** `runemark` 0.9.
- **Dependencies:** `renderreport` 0.7.1.
- **Dependencies:** `a11y-rules`, `a11y-report`, `a11y-dom`, `accname` 0.26.1; `web-checks` 0.5.1; `html-conform` 0.3.3.
- **Accessibility:** Best-practice rules such as a missing `h1` or landmark rules no longer fail a WCAG criterion, and checks whose markup alone does not prove a violation (e.g. a referenced duplicate ID or positive `tabindex`) are listed for review; for 2.4.1 a `main` landmark or skip link counts as bypass.
- **JSON:** Breaking: `top_actions[].root_cause` (free text that called anything with 10 occurrences or two pages a "likely shared component") is replaced by `finding_id` and, in batch reports, `root_cause_id` pointing into `summary.root_causes`.
- **Mobile:** A disabled zoom (`user-scalable=no`) is still listed but no longer lowers the mobile score; it counts under accessibility (WCAG 1.4.4), where the same condition is already a finding.
- **PDF:** The cover shows the six modules that make up the overall score in one row (SEO and HTML conformance included) and, below them in neutral grey, the derived indicators (Search Experience, UX, Journey) marked as not part of the overall score; the Search Experience composite no longer stands in for the SEO score.
- **PDF:** The batch top-actions table shows the WCAG level instead of an expected-impact sentence that repeated the reach column, and gives the action title and reach more width.
- **PDF:** The batch report builds its template causes and the cause column of the top actions from `root_causes`: the action names the element (`a.mainnav-toggle: recurring, identical markup not established (20 pages)`), and patterns without enough evidence read "cause open" instead of a template claim.
- **Project site:** The start page opens with a readable excerpt of the recorded single-page audit (64 columns, with a 50-column scene on phones) under a shorter title; theme 0.8.3.
- **JSON:** Breaking: accessibility statements no longer claim conformance. `interpretation.accessibility_claim` gives result, scope and open manual review; `screen_reader.bfsg_compliance.verdict` is `no_violations_found`/`violations_found`/`incomplete` instead of `compliant`/`non_compliant`; both state `conformance` and `legal_applicability` as `not_determined`.
- **Reports:** Risk rationales name controls without an accessible name and controls not operable by keyboard separately (`risk.keyboard_blocking_issues`), and neither they nor the verdict reasons state any longer that nameless controls cannot be operated or that tasks cannot be completed.
- **Reports:** The expected impact of an action states the occurrences it addresses instead of "Fixes N occurrences; expected score impact: high", which no simulation backed.
- **Project site:** The start page now carries a release teaser, an FAQ and an overview of the common CLI flags (theme 0.11.1).
- **Reports:** "Source quality" is shown as "Technical preparation for machine processing", an unweighted indicator. Its score combines on-page consistency and publisher/security signals; structural signals (word count, headings, structured data, metadata) are listed as observed values without a rating. `source_quality.substance.score` is deprecated and removed in 2.0.
- **Reports:** Consistency compares what a page can contradict on its own — declared language vs. `og:locale`, `<title>` vs. `og:title`, structured data vs. visible content — and weighs only the checks that applied.
- **Reports:** The trust signal lists contact, imprint and privacy links that were not detected instead of reusing the UX trust score.
- **SEO:** A missing `lang` attribute or page title is marked as also counted under accessibility (WCAG 3.1.1 / 2.4.2).
- **Contributors:** Every active detector has an executable contract in `tests/fixtures/rule_contracts/` (cases including not-applicable and technical errors, variant matrix, targeted mutations); `cargo test` fails for a rule without one. Corpus comparisons are strict, and `scripts/mutation-check.py` proves test strength before a release. CI runs the WCAG corpus in three parallel shards (`CORPUS_SHARD=k/n`).

### Removed

- **Browser:** the hard-coded fallback version `131.0.6778.108`, the unconditional `linux64` asset on Linux, the delete-then-write replacement of a working install, and the blanket removal of the macOS quarantine attribute (Refs #855).
- **JSON:** The `tbt_zero_heavy_page` measurement warning. A static page on a slow network has a late LCP and no long tasks; TBT 0 is a valid measurement there.
- **Library:** Breaking: the unfinished `audit::Baseline` API (`Baseline`, `BaselineDiff`, `BaselineViolation`, `WaivedViolation`). It was not wired into the CLI and identified findings by criterion and AX node id; a baseline comparison will build on the stable finding and pattern ids.
- **JSON:** Breaking: `summary.template_clusters`, `summary.top_recurring_rules` and `internal_comparison.root_causes`. Recurring element patterns are `summary.root_causes` with their evidence grade; the former lists either duplicated it or called anything on two pages a "likely template or component".

### Fixed

- **Privacy:** when the audited URL redirects from a provider's host (e.g. `hotjar.com` → `contentsquare.com`), the entry hop is no longer reported as a tracking request of the page; the main frame's navigation chain (entry URL and redirect hops) is never third-party, child-frame documents still are (Refs #873).
- **Site:** project page dependencies updated to Astro 7.4.5 with `pnpm.overrides` for `undici`, `source-map-js` and `fast-uri`; `pnpm audit` and `osv-scanner` report no known vulnerabilities (Refs #812).
- **Browser pool:** an `acquire` abandoned while its page was being created (caller timeout, aborted task) no longer leaves the pool one slot smaller for the rest of the run; page creation runs in its own task and an unclaimed page goes back to the pool (Refs #856).
- **Accessibility:** A page without `lang` that embeds an iframe without `lang` no longer fails the whole audit with `rule_findings_preserved at rule_outcomes[html-has-lang]`: `document/lang-missing` and `html-has-lang` now both resolve to the language finding.
- **Libraries:** The five unreviewed advisories (jQuery ×2, Bootstrap tooltip, Prototype, MooTools) are checked against NVD, GitHub advisories and project sources (#773). Legacy jQuery XSS is now CVE-2015-9251, fixed in 3.0.0 (not 1.12.0/2.2.0: that backport was reverted), severity medium; CVE-2020-11023 starts at 1.0.3.
- **Accessibility:** `principle_coverage` no longer counts shared rules above the audited WCAG level (`above_wcag_level`, e.g. AAA criteria in an AA run) as not passed; they leave the denominator. Rules switched off by a rule filter still count as unchecked (#778).
- **Batch:** a batch in which no URL was measured has no grade, certificate or score band (JSON `summary.grade` and `summary.certificate` are `null`, the verdict text is empty, the terminal shows `–`) and produces no PDF, instead of an F computed from a stand-in 0 (#768).
- **Schema:** `navigation` and its `redirect_chain` are described in `docs/json-report.schema.json` (#775); `summary.grade` and `summary.certificate` may be `null`.
- **Docs:** `viewport_scores.weighted_overall` is labelled as the 70/30 viewport blend, not a published module weight and not `overall_score` (#771); the AI-visibility module text no longer claims content is "cited" (#784).
- **Tests:** negative and infinite Web Vitals are not measurements (#769); the Hickory error mapping and the image-fetch page counters are tested (#776, #789); the terminal renders the stored decision (#781); `batch_failed_urls_cli` and `session_policy_test` run in the browser CI job and in `release-check.sh` (#768, #787).
- **Cache:** The content fingerprint ignores browser-assigned ids (DOM backend node ids), so two measurements of an unchanged page hash equal; fingerprint version 3.
- **Findings:** an HTML-conformance result marked as not checked no longer produces findings; "not measured" stays distinct from "measured" (#780).
- **Exclusion:** a selector count that the browser did not answer was read as "nothing matched"; it is now a failed `accessibility.exclusion_scope` collection. A live-region observation that could not be read no longer counts as "nothing was announced" in the form-error and add-to-cart journeys (#777).
- **Navigation:** a missing navigation timing entry is no longer recorded as zero redirects; the collection records `main_document_status` and `redirect_count` as gaps (#777).
- **Score:** HTML Conformance is shown as `partial` and leaves the overall score when its document collection was lost in one viewport (#777).
- **Security:** `security.document_match` compares the port as well as scheme and host, so a probe that ended on another port than the audited page no longer counts as the same document.
- **Cache:** The content fingerprint covers every AX node (role, name, value, properties) and the page-describing SEO parts instead of the node count and 100 ids, so a changed label on an unchanged tree shape is detected; measured timings no longer enter it. Entries record the fingerprint version and older ones are not compared.
- **Audit quality:** Each requested shared rule needs an execution outcome (`audit_scope.requested_rules`); a missing one fails validation. An errored rule check is counted once (`failed_rule_checks`), no longer again as a partial accessibility module, and the counter must match the outcomes.
- **Coverage:** The PDF principle coverage is derived from the rules that ran, like the JSON, instead of from the static catalog: an empty run is no longer 100 %, rules that errored, were disabled or lacked a capability count as not passed, and rules without anything to check on the page leave the denominator.
- **Browser:** A run that was killed from outside (SIGKILL, a supervisor or test timeout) no longer leaves its headless Chrome and profile directory behind for good: the next run ends a Chrome still holding an orphaned `auditmysite-chrome-*` profile and removes the profile.
- **AI visibility:** The batch result aggregates overall score, dimension scores and signals over the same page set instead of taking the first page's details; signals are majority outcomes with an `example_url` for their values, and the result no longer depends on page order (#785).
- **AI transparency:** An image fetch that redirects is counted as failed instead of being dropped silently, and a page whose image fetches all failed reports the check as failed rather than "no AI-generated images".
- **Accessibility:** The 1.3.4 orientation check could never fire, because the computed `transform` is a matrix; it now reads the rotation and names `html` or `body`.
- **Accessibility:** Overflow at 320 px caused only by content 1.4.10 exempts (data tables, images, media, frames) no longer fails reflow.
- **Accessibility:** The 3.3.8 paste-blocking check, `html-has-lang` and the cross-origin frame note also find their elements in open shadow roots and same-origin frames; `html-has-lang` always records whether it ran.
- **Accessibility:** A select named like a navigation control inside a form with its own submit control is no longer flagged under 3.2.2; unrendered videos are not checked for captions.
- **Accessibility:** An overlay painted below a focused control no longer counts as obscuring it (2.4.12), and attribute errors inside tables or lists are no longer reported as content-model violations.
- **Accessibility:** A finding without selector that both viewports report counts once instead of once per pass.
- **Accessibility:** `role="list"` that one viewport needs (its markers hidden only there) is no longer reported as redundant; the finding stands only when both viewports report it.
- **Accessibility:** The stylesheet rules (justified text, line height, focus outline, motion) also see declarations inside `@media` queries that apply at the audited width.
- **Accessibility:** Content behind an open modal dialog is no longer reported as outside every landmark, while content in plain containers still is.
- **Accessibility:** A document too deeply nested for the HTML conformance check marks the content-model rule as not run instead of passing it.
- **Security:** HSTS preload eligibility is judged over HTTPS only; directives are read case-insensitively and with quoted values. A missing `object-src` respects the `default-src` fallback.
- **Security:** A source-map page that answers with an error status, or a map probe without answer, is reported as not measured instead of "no leak".
- **Security:** A very deeply nested page no longer aborts the whole audit with a stack overflow while the source-map check reads its asset links.
- **Security:** Library versions are read from the URL path only, and plugins named after a library (jQuery UI, jquery.validate, Bootstrap Datepicker) are no longer taken for it.
- **DNS:** A lookup timeout or SERVFAIL no longer reads as a missing CAA, DNSKEY or SPF record, and an unknown MX answer leaves SPF unknown instead of "no mail".
- **Security:** A probe that times out, cannot connect or ends in an error status (e.g. a WAF 403) leaves security unmeasured instead of analysing an error page; a rejected `HEAD` falls back to `GET`, and source maps of assets that did not answer make that check partial.
- **Performance:** A failed resource or coverage read no longer counts as 0 bytes, no blocking resources or 100 % JS used (`unused_js.used_pct` is `null` without measured bytes); a throttled pass whose CPU throttling or cache disabling failed is not stored as that profile.
- **Collection:** A request or script that did not answer no longer becomes a finding (e.g. "HTTP/1.1 only", "www not consolidated", "invalid manifest", "broken link") or a clean result (e.g. "no cookies", "no console errors", 100 image-efficiency points).
- **Content visibility:** The SSR content-gap check loads the page itself instead of measuring the blank tab left after interactive journeys.
- **Accessibility:** Text spacing, reflow, page title, on-input and orientation report a technical rule failure instead of passing when the page gives no answer.
- **Audit completeness:** Stability fallbacks and visible frames that could not be inspected qualify the audit. Hidden and explicitly excluded frames remain outside the requested scope. Final single-page post-processing refreshes completeness before persistence.
- **Reports:** Different rules sharing a criterion and selector survive viewport merging. Critical accessibility limits survive viewport averaging; raw, terminal and JSON pass decisions use the canonical verdict. Failed batch URLs qualify audit completeness, and compact-export grades describe their exported score.
- **Collection:** Invalid collector responses and failed HTTP/DNS probes no longer become successful empty measurements. Missing performance observers and invalid numeric metrics remain unmeasured; SEO and security transport checks use the final response/page scheme.
- **AI transparency:** Image provenance fetches reject redirects and enforce the body-size limit while reading the response.
- **Batch:** `summary.grade` and `summary.certificate` describe the average accessibility score and are gated by the batch risk, as in the single report and the batch PDF; they followed the weighted overall score, so 49/100 accessibility read "D" / "STABIL".
- **PDF:** The batch report's scope note no longer spills onto an otherwise empty page 3; it opens the contents page, which is titled "Contents"/"Inhalt" instead of "Table of Contents".
- **PDF:** The batch action table shows the scope of change from the data (the JSON `top_actions[].complexity`) instead of a per-rule effort that could read "low" for the same row; a finding repeated on one page is no longer labelled "on 1 pages, cause open".
- **PDF:** Batch problem blocks use correct plurals ("1 affected URL"), name the reach as all audited pages, N of M pages or one page, and label the effort as a per-instance estimate.
- **PDF:** The contents page no longer lists its own heading or the cover title, and table rows no longer split across a page break.
- **Performance:** Stylesheets a page removes again while loading no longer mark the CSS coverage as partial or log a `CSS.getStyleSheetText` warning.
- **Reports:** Accessibility findings no longer lower the source-quality indicator: consistency counted unnamed controls and critical violations (the same occurrences twice), and the batch view counted accessibility score spread and pages with critical errors.
- **Reports:** Content Visibility no longer turns the Source Quality authority and substance scores into E-E-A-T and content-depth signals; it reads publisher markup, word count and headings directly.
- **Reports:** AI visibility judges structure for chunking by the main content region the page has, not by the absence of landmark findings from the accessibility result.
- **SEO:** A missing `lang` attribute or canonical URL costs points once instead of twice (meta list and technical checks), and a missing viewport no longer costs SEO points; it counts under mobile and accessibility.
- **WCAG:** A zoom limit between 200 % and 500 % (`zoom/viewport-scale-limited`) is a best practice: 1.4.4 requires 200 % and is met, so it raises no legal flag and only low BFSG relevance.

## [1.8.0] - 2026-10-24

### Added

- **WCAG:** Link purpose runs on the shared `a11y-rules` 0.24 ids `links/generic-name`, `links/url-name`, `links/single-character-name`, `links/new-window-unannounced` (3.2.5, now tests `target="_blank"`) and `links/purpose-link-only` (2.4.9); old ids resolve through `LEGACY_RULE_IDS`.
- **WCAG:** Seven manual-check hints (`manual/*`), non-text contrast of form controls (`contrast/control-*`, 1.4.11) and per-tree-scope id resolution for Shadow DOM come from `a11y-rules` 0.23.
- **Batch:** Page-type groups with an explicit page count and their most common finding, and a table of render-blocking files shared by several pages (`site_analysis.page_type_groups`, `performance.shared_blocking_resources`).
- **Batch:** The sitemap check reports the measured HTTP status distribution of every sitemap URL and groups redirects by target.
- **Batch:** Canonical targets that the sitemap check saw redirect or fail are reported as canonical conflicts.
- **Batch:** Security headers are compared across the pages: headers missing on some pages or sent with different values are listed, uniform ones summarized (`site_analysis.security.header_consistency`).


### Changed

- **WCAG:** Breaking: findings of the rules moved to `a11y-rules` (forms, landmarks, links and pointer, images and media, tables, document and language, link purpose) carry the shared ids, e.g. `links/generic-name` instead of `link-name`; `[rules]` filters with the old ids still apply.
- **WCAG:** Browser-free rules moved to the shared `a11y-rules` crate in batches B3–B7 (forms, landmarks and structure, links and pointer, images and media, tables, document and language), followed by contrast, target size, reading order, motion and stylesheet rules; deleted local rules keep their old ids resolvable.
- **WCAG:** Generic link text is a review hint instead of a violation; with surrounding context its severity is Low.
- **Scoring:** The per-viewport overall score uses the published module weights, and an unmeasured Performance module no longer counts.
- **Scoring:** The security score is built from one list of deductions; context-dependent headers (COOP, CORP, CORS) cost nothing and `frame-ancestors` replaces `X-Frame-Options`.
- **Reports:** Findings are described as having "possible legal relevance (BFSG/EAA)" rather than as legally relevant, and a failed verdict is scoped to the automated audit.
- **Reports:** UX and Journey statements say they are derived from structural signals; key terms (accessibility score, combined technical score, rule group, occurrence) are used consistently.
- **Reports:** WCAG coverage now lists 1.2.4, 1.3.3 and 2.4.5 as manual review (30 automated, 25 manual of 55 A/AA criteria).
- **PDF:** The findings matrix shows full titles in four columns, and pattern messages and the schema matrix appear in the run language.
- **JSON:** `content_topics.overlap_pairs` carries `similarity_percent` and `shared_topic_terms`; `shared_terms` is kept as a deprecated alias holding the similarity.
- **Batch:** The report states its sample and HTTP scope, compares modules by their range across pages, names its ranking criterion and starts the link graph at the homepage; orphan pages are reported as candidates.
- **Batch:** Identical titles, descriptions and H1s are reported as identical metadata, not duplicate content; a missing canonical is a hint.
- **Batch:** Topic overlap is measured on the main content and ignores site-wide terms such as brand names.
- **SEO:** Headings come from the shared `headings/*` rules and the html5ever check gave way to `html-conform`; CSP parsing uses `csp-parse`.
- **SEO:** The LocalBusiness hint appears only on location pages.
- **Dependencies:** `renderreport` 0.6.2, `a11y-*` 0.24.0, `rustls`, `rustls-webpki` and `webpki-roots` updates, `zip` 9 and `c2pa` 0.91.
- **Contributors:** `cross` in the release workflow is pinned to a reviewed commit; GitHub Actions updated.

### Fixed

- **Reports:** Best Practices and Tech Stack show a check status instead of a score of 100 when nothing was collected.
- **PDF:** No blank pages after finding cards, no headings left alone at the bottom of a page (finding titles, the content-visibility "manual review" panel), no tech-stack chapter without findings, and the batch cover note no longer overlaps the text below.
- **PDF:** The batch PDF no longer fails PDF/UA compilation when sitemap status counts are present.
- **Batch:** Render-blocking resources are counted once per file instead of once per page.
- **SEO:** Articles under news, blog or press routes (`/news/`, `/aktuelles/`, `/blog/`, `/presse/` …) count as editorial pages in the schema check instead of corporate pages that expect `Organization`/`LocalBusiness`.
- **Performance:** CSS coverage no longer reports 100 % on every page; the denominator is the style rules of the captured stylesheets.
- **Mobile:** The smallest font size only counts readable text (#740).
- **UX:** The dark-mode check counts dark-only pages as supported (#739).

### Security

- **Dependencies:** RUSTSEC-2026-0347–0349, -0367–0369, -0381 and -0382 fixed by updates; RUSTSEC-2026-0387 (`crypto-bigint` via `c2pa`, feature `ai-transparency`) is an audited exception until `c2pa` moves to `elliptic-curve` 0.14.

## [1.7.3] - 2026-10-01

### Added

- **WCAG:** Cross-site iframes are now audited too, because the audit browser starts without site isolation (#720).
- **JSON:** `exclusion.excluded_landmarks` now records landmarks left out of landmark counting by exclusions (#726).


### Changed

- **WCAG:** Breaking: ARIA and accessible-name checks now come from the shared `a11y-rules` crate instead of own rules, with new rule ids under `aria/*`, `names/*`, `dialog/*`, `popover/*` and `inert/*`; an unnamed dialog is reported only once (#691, #692).
- **Dependencies:** Shared `a11y-*` crates raised to 0.14.2, with `a11y-rules` 0.15.0 for the name rules.

### Fixed

- **WCAG:** No longer reports the text layer of figures inside hidden panels (#725), unnamed `form`/`region` elements as landmarks (#727), excluded landmarks in landmark counts (#726), or `form-no-submit` on forms that only contain toggles (#728).
- **Browser:** Single-page apps are now captured only after their first rendered content; a quiet page without content no longer counts as stable (#718).

## [1.7.2] - 2026-09-30

### Added

- **WCAG:** New rule `scrollable-region-focusable` (2.1.1) reports scrollable areas that cannot be reached by keyboard (#717).
- **WCAG:** Element rules now run inside same-process iframes, and `execution.frames` lists which frames were checked or skipped (#715).
- **WCAG:** Contrast is now measured inside Shadow DOM and over floated containers (#716).


### Changed

- **WCAG:** `title-only` and a description duplicating the name are now separate best-practice rules instead of violations (#711, #713).
- **Scoring:** `zoom/viewport-missing` now carries less weight, since desktop browsers ignore the viewport meta tag (#702).
- **Dependencies:** Shared `a11y-*` crates raised to 0.13.5.
- **Contributors:** Rustdoc lints now fail the build so broken docs cannot be published (#588, #719).

### Fixed

- **WCAG:** Target size now measures only visible, clickable targets in the settled layout and reports still-animating targets as untested (#705, #706).
- **WCAG:** Headings and `main` behind an open dialog, and a skip link behind a cookie banner, are now reported as hints instead of failures (#709).
- **WCAG:** Colour as link indicator is only checked for links in running text, and reduced-motion findings require actual movement on existing elements (#710, #712).
- **WCAG:** `title-only` now treats `label`, `value` and `alt` as name sources (#711).
- **WCAG:** `display/*` rules no longer set legal flags or a high BFSG relevance (#704).
- **Screen reader:** `--exclude-selector` and `[data-audit-exclude]` now also filter screen-reader issues, including on cache hits with `--reuse-cache` (#703, #708).

## [1.7.1] - 2026-09-30

### Added

- **WCAG:** New findings `zoom/viewport-missing` (no viewport meta tag) and `images/alt-suspicious` (file name, filler word or one or two characters as alt text, as a hint).


### Changed

- **WCAG:** Breaking: 21 rule ids are now taken from the shared `a11y-rules` 0.13.2 (for example `landmarks/main-missing`, `images/alt-missing`, `keyboard/hidden-focusable`) and the replaced own rules are removed, so no finding appears twice (#690).
- **WCAG:** Shared rules now use computed `display`/`visibility` and no longer check content hidden by CSS.
- **WCAG:** Missing banner, navigation and contentinfo landmarks and a missing skip link are now review hints instead of violations.
- **Contributors:** First step of moving the browser-free WCAG rules to barrierlab (casoon/barrierlab#13); docs site updated for 1.7.0 with recorded terminal demos.

## [1.7.0] - 2026-09-30

### Added

- **CLI:** Technician mode `--technician` writes one JSON per page plus `index.json` and `findings.jsonl` for working through findings, with path filters `--include-path`/`--exclude-path`.
- **CLI:** `--display calm|text|visual|all` audits each display mode of the `data-display` convention (#653).
- **CLI:** Intentional bad examples can be excluded with `data-audit-exclude`, `--exclude-selector` or `exclude_selectors` in `auditmysite.toml`; exclusions are shown in the report (#645).
- **CLI:** `--no-screen-reader-report` and `--html-conform` can now be used on their own.


### Changed

- **Library:** Crate metadata now points `documentation` to https://casoon.github.io/auditmysite/ and `homepage` to https://auditmysite.casoon.de/.
- **Contributors:** Large modules split up (`pipeline`, `normalized`, `single_report`, `module_details`, `page_health`, batch sections) behind a golden-render harness with unchanged output, plus test hygiene and a GitHub Pages docs site.

### Fixed

- **WCAG:** Fixed false positives in 3.2.2 (only real context changes fail), 1.3.5 (a thing's name is not a person's name), treegrid rows, native value inputs and spinbutton format hints (#655-#658).
- **WCAG:** Missing page title, missing `main` landmark and `landmark-unique` are now reported once instead of twice.
- **WCAG:** Tables now look through ignored and not yet rendered rows, skip links are recognised by their target, and `role="list"` on unstyled lists is kept (#642, #644, #654, #659).
- **WCAG:** The 2.5.8/2.5.5 Equivalent exception now applies to links (#652).
- **WCAG:** Gradient or transparent text is reported as needs-review instead of 1.00:1, and `-webkit-text-fill-color` is used as the painted colour (#640).
- **WCAG:** Format-instruction and checkbox-group heuristics no longer fail correct forms, and excluded elements no longer use up capped rules' budgets (#643, #645).
- **Reports:** Cache round-trips now restore the full report and report order is deterministic.
- **PDF:** Reports with `--lang en` are now fully English, including security and mobile tables, topic words, the HTML validator title and the certificate label.
- **JSON:** HTML validation texts in `page_health` are now canonical English (#406).
- **Batch:** Pool waiting now follows `--timeout`, no pages are lost silently, failed pages are retried serially, and `--per-page-reports` writes one file per page (#651).

## [1.6.0] - 2026-09-29

### Added

- **WCAG:** Separate rule ids and explanations for empty headings, missing navigation and contentinfo landmarks, and the shared rules, instead of a generic "missing structure" bucket.
- **Journeys:** Disclosure findings from a click whose wait ended early are now marked as uncertain.
- **JSON:** `accessibility.execution.navigation.meta_refresh` now records followed meta-refresh interstitials and unfollowed refresh redirects.
- **CLI:** `accname-diff` now accepts several URLs and `--url-file` for a corpus summary, uses computed style for its own name, and reports `text_transform` as its own class.


### Changed

- **WCAG:** The audit target is now WCAG 2.2 AA; the WCAG 2.1 view stays available as an appendix.
- **WCAG:** The automation ratio is now counted honestly (30 of 55 A/AA criteria), and AAA criteria that cannot fail are no longer listed as automatically checked.
- **Journeys:** Journeys now have a 15 s budget with a hard limit per journey.
- **Scoring:** A single high Level A violation now caps the accessibility score at 89, and desktop and mobile scores use the same rules.
- **Reports:** JSON and PDF now show the same findings in the same order, with urgency first and titles from the taxonomy; batch top actions are listed once per rule across all pages.
- **Batch:** Pages are now listed in input order, and on macOS with a full browser batches with journeys run one page at a time.
- **SEO:** Meta lengths now count characters instead of bytes, and empty OpenGraph tags count as missing; meta, OpenGraph, structured data and robots.txt checks now come from the shared `web-checks` crate.
- **Browser:** An installed headless shell is now preferred, and `doctor` and the audit start warn about a full Chrome on macOS.
- **Dependencies:** `a11y-rules`, `a11y-dom`, `a11y-report` and `accname` raised to 0.12.2, `html-conform` to 0.3.1; HTML conformance values can drop due to stricter checks.
- **Contributors:** Rust toolchain pinned, crate package limited to runtime files, browser tests in the release gate, docs.rs build reproduced in CI, and a live reference set with score bands plus an axe-core comparison for score calibration.

### Removed

- **WCAG:** Criterion findings raised only because a technique was present (2.2.3, 2.2.4, 2.5.1, 2.5.4), and duplicate own checks such as `valid-lang` and the table/list checks in `info_relationships`.

### Fixed

- **WCAG:** Fixed false positives for icons in named links (1.1.1), media player controls, 1.3.5 `autocomplete`, 2.4.7 without focusable elements, `role="status"`/`alert` without a name, and target size spacing and inline exceptions.
- **WCAG:** Own page rules now use unique selectors, radio grouping is a single `form-field-group` check, and `wcag_criterion` comes from the taxonomy instead of the rule id.
- **Journeys:** Skip-link journeys now check the jump target, disclosures are limited to the controlled region, menu buttons and native `<details>` are no longer checked twice, and read errors are not findings.
- **Reports:** Desktop and mobile findings are now merged one to one, blockers count elements, and German runs show shared rule texts in German while JSON stays English.
- **Browser:** Bot walls and access-denied pages now fail the URL instead of being scored, and refresh interstitials are no longer audited as the page.
- **Browser:** Batch pages are now visible and focused via focus emulation, the stability check reports its real result, and stalled throttled passes recover.

## [1.5.1] - 2026-09-22

### Fixed

- **Library:** The docs.rs documentation is now built with all features, so optional features such as `c2pa` are documented.

## [1.5.0] - 2026-09-22

### Added

- **Journeys:** Live regions are now observed over time, so form-error and add-to-cart journeys see announcements that appear briefly or use a pre-existing live container.
- **PDF:** Verdict and overall rating are now shown, and the overall value is derived in a table that reproduces it exactly.
- **CLI:** New command `accname-diff <URL>` compares the own accessible-name computation against Chrome's native accessibility tree.


### Changed

- **JSON:** Breaking: a module's `grade` is optional and only set for modules that feed the overall score (weight above 0).
- **WCAG:** Findings, severity and evidence now come from the shared `a11y-core` crates, which replace own rules for headings, lists, tables, viewport zoom and 3.1.1 language.
- **Scoring:** Accessibility is now the headline score; derived indicators are labelled as such, and counts replace arbitrary ratios.
- **Scoring:** Every heuristic deduction now gives its reason, and coverage signals count proportionally.
- **Reports:** The accessibility breakdown is now bound to the real scorer, and risk dimensions are derived once and shown in the PDF.
- **License:** auditmysite is now licensed under MIT; earlier releases keep the license they were published under.
- **Dependencies:** `a11y-core` raised to 0.10.0 and `runemark` to 0.6.
- **Contributors:** Problem-profile cluster split out of the PDF report, one fixture server for tests, and HTML tags in doc comments written as inline code (#588).

### Fixed

- **WCAG:** `nodes_checked` no longer double-counts DOM nodes.
- **WCAG:** The accessibility tree is now iterated in document order and `StaticText` is visible to text-measuring checks, so repeated runs give the same result.
- **Journeys:** Tabs, menu, modal and SPA navigation journeys no longer report measurement artefacts, and "little text above the fold" now measures the rendered page.
- **Reports:** Explanations now resolve the axe id first, and six PDF display artefacts are fixed.
- **SEO:** The report no longer claims an expected value for the page type that was never measured.
- **Security:** The report no longer claims no issues while findings are still open.

## [1.4.0] - 2026-09-18

### Added

- **JSON:** `security.issues[].values` and `mobile.issues[].values` now carry the raw interpolated values behind each message, omitted when empty.
- **JSON:** The HTML conformance module now reports `distinct_defect_count`, and the PDF shows one findings row per cause with an occurrences column.


### Changed

- **Scoring:** Breaking: HTML conformance now counts 5% toward the overall score and SEO drops from 20% to 15%, so `overall_score` for the same page differs from 1.3.x.
- **JSON:** Breaking: `rich_snippets_potential` now names the bare schema type (`"FAQPage"` instead of `"FAQ Rich Snippet"`), and the keys in `mobile.issues[].values.small_by_context` are canonical English (`other`/`form`).
- **SEO:** Breaking: The findings `pagination_missing_rel_links` (rel=prev/next is no longer an indexing signal) and `pwa_missing_service_worker` are no longer emitted.
- **Library:** Breaking: `security::coop_corp_verification_text` is folded into `security_issue_text`, `SecurityIssue` and `MobileIssue` gained a public `values` field, and `a11y_journey::link_inventory::analyse` now takes page and fallback language instead of a locale.
- **Reports:** Findings are now split into confirmed violations, heuristic warnings and manual checks, so no summary sentence can claim "no findings" while other modules show findings; scores are still derived from confirmed violations only.
- **Reports:** BFSG statements are now scoped to technical criteria and no longer read as a legal clearance.
- **Reports:** The five key measures are now fed from every module instead of WCAG groups only, and findings that resolve into one action are collapsed.
- **PDF:** TBT is no longer presented as a Core Web Vital, thresholds read as guidelines rather than targets, internal journey ids are labelled, and the audited scope appears on the cover.
- **PDF:** Rendering now uses bundled fonts (Arimo, PT Serif, JetBrains Mono) instead of system fonts, so PDFs look the same on every machine and need a fraction of the memory.
- **Security:** Security and mobile messages are now localized in the PDF.
- **Contributors:** CI gained a RustSec `dependency-audit` job, release builds now require the quality gates and build with `--locked`, and `scripts/release-check.sh` guards product documentation against known contradictions.

### Fixed

- **WCAG:** The HTML content-model check no longer panics when the parser's byte offset lands inside a multi-byte character.
- **Journeys:** Generic link text detection now matches the whole normalized link name instead of substrings, ending false WCAG 2.4.4 failures for descriptive links containing words like "mehr", and follows the page's `<html lang>` instead of the run language.
- **Screen reader:** Reading order no longer counts `InlineTextBox` layout artifacts, removing false positives.
- **Scoring:** The HTML conformance score now charges per distinct defect instead of per occurrence, so one faulty template element no longer floors it at 0.
- **PDF:** Icon-font glyphs and other undisplayable characters from audited pages no longer abort PDF generation; the JSON keeps the original text.
- **SEO:** The breadcrumb SERP signal now uses the schema requirement validation, ending the contradiction with "required properties missing".

### Security

- **Dependencies:** `rustls`, `crossbeam-epoch`, `quinn-proto` and `lopdf` were updated for RustSec advisories; the two remaining unfixable transitive advisories are documented individually in `.cargo/audit.toml`.

## [1.3.1] - 2026-09-16


### Changed

- **Contributors:** CI and `release-check.sh` now run every detection-corpus binary even after an earlier one fails (#582), and the README documents the 1.3.0 features and renamed rule ids.

### Fixed

- **JSON:** Accessibility subcategory and security category scores now appear as `pages[].detail.accessibility_subcategory_scores` and `security_category_scores` in single reports instead of only in the PDF (#581).
- **Dependencies:** The yanked `spin` 0.9.8 was replaced by 0.9.9 (#583).

## [1.3.0] - 2026-09-15

### Added

- **WCAG:** New checks for redundant roles, links used as buttons, video captions, transcripts and native `<video controls>`, and HTML content-model violations under 1.3.1 (#579); a "Leichte Sprache" version and login functions in scope of BFSGV §19 Nr. 3 are now reported as signals.
- **Journeys:** The form-error journey now flags live regions inserted only after submit, which screen readers may not announce.
- **Screen reader:** Duplicated accessible names such as "Kontakt Kontakt" are now detected.
- **Reports:** New HTML5 conformance module (`html-conform`) runs with `--full` and gets its own JSON blob and PDF chapter (#551).
- **Reports:** New "BIK für Alle" editorial guide mapping regroups findings by the chapters editors know; always in JSON as `bik_guide`, in the PDF with `--annex bik`.
- **PDF:** Tagged, PDF/UA-1 conformant output with document language, title and bookmarks (#573).
- **PDF:** The management summary now explains score drivers, a compact findings matrix precedes the WCAG detail cards (#570), manual-review findings carry VoiceOver/NVDA self-test steps, a fixed list names criteria only manual testing can cover, and Commerce gets its own chapter.
- **JSON:** Every report now carries a `build_id` with the git short SHA, marked `-dirty` for uncommitted builds.
- **Batch:** Batch reports now show crawl depth from the internal link graph, long or looping redirect chains, assets minified on some pages only, recurring missing SEO/social tags, and sitemap URLs blocked by `robots.txt` (#536, #537, #546, #548, #549).
- **SEO:** New checks for `og:image`/`twitter:image` without alt text, fonts without preload, header/`<meta charset>` mismatch, trailing-slash and http-to-https redirects and wrong `Content-Type` headers; `--check-ssr-content` flags content missing without JavaScript (#534), and the opt-in `--ai-transparency` reads C2PA provenance of images.
- **Performance:** `--isolate-third-party-impact` measures the TBT cost of the top third-party origins (#531), and duplicate assets and duplicate JS library versions are now reported (#547).
- **Security:** New checks for HSTS preload ineligibility, no-op `Permissions-Policy` and publicly reachable source maps, plus the opt-in `--dns-check` for CAA, DNSSEC and SPF (#535, #538, #545).
- **UX:** The opt-in `--design-quality` module reports readability heuristics and alt-text quality issues without affecting scores (#528).
- **CLI:** New `--color` and `--progress` flags, terminal output via Runemark, logs on stderr so `--format json` stdout stays machine-readable, and every audit request now sends Do-Not-Track and Global Privacy Control (#529, #530).


### Changed

- **WCAG:** The rule ids `label` and `link-name` (2.4.9) were renamed to `control-missing-label` and `link-name-only`, and unrelated checks sharing a WCAG criterion are no longer merged into one finding.
- **WCAG:** Heuristic keyboard-trap, focusable-without-role and generic-link-text-with-context findings are now warnings instead of violations (#569).
- **Reports:** Modules are now classified by measurement type, Dark Mode reads as an optional feature instead of a compliance gap, single-page reports no longer claim site-wide effects, and WCAG 2.2-only criteria are labelled (#572, #575, #577).
- **Security:** Headers are grouped by risk tier, and stacked low-severity misses no longer produce "critical" band text (#578).
- **Contributors:** A WCAG detection corpus now covers all 116 rule ids against live Chrome, with corpora for security headers, vulnerable libraries and structured data, and runs in CI; the release profile uses thin LTO.

### Removed

- **CLI:** The `x86_64-apple-darwin` release binary is no longer built.

### Fixed

- **WCAG:** Rules that could never fire now detect real problems (`aria-prohibited-attr`, `aria-valid-attr`, `video-caption`, `svg-img-alt`, `aria-invalid`, title-only names), page-level violations are no longer demoted to warnings, all findings carry a `rule_id`, and contrast now samples pixels behind opacity, blend modes and images (#527, #562–#568).
- **WCAG:** `[rules] disabled`/`enabled_only` in `auditmysite.toml` now apply to every rule including contrast, reflow and page rules, and the legacy `ignore` field is honoured (#560, #561).
- **Reports:** The BFSG check no longer reports unevaluated criteria as passed, image alt counts agree across modules, explanations no longer attach to unrelated findings, and several English leaks in German reports were fixed (#571, #574).
- **PDF:** Positive dimensions are no longer listed among the top risks (#576).
- **Batch:** Batch runs no longer leak a Chrome process, a stalled page no longer hangs the batch, and progress output finishes before the report renders (#580).

## [1.2.2] - 2026-07-24


### Changed

- **Contributors:** Duplicate helpers and tautological tests were cleaned up, and the unused `tokio-test` dev dependency was removed.

### Fixed

- **WCAG:** Malformed `rgba()` colors no longer panic the contrast check, and out-of-range `aria-level` values no longer disable heading gap detection (#519, #520).
- **Scoring:** Content-on-hover (1.4.13) findings are no longer downgraded by a substring collision, and the orientation-lock finding is no longer counted under Forms (#522, #523).
- **PDF:** Low-severity findings now render in the documented blue (#526).
- **SEO:** URLs containing "zaraz" are no longer misclassified as Cloudflare Zaraz tracking (#525).
- **Performance:** Unrelated `core.min.js` bundles are no longer flagged as the core-js polyfill (#524).
- **Browser:** The browser installer now logs errors it previously reported as success (#521).

## [1.2.1] - 2026-07-20


### Changed

- **Contributors:** Shared WCAG evaluation helpers replace duplicated code, and assertion-free placeholder tests were removed (#515–#517).

### Fixed

- **WCAG:** Label-in-name (2.5.3) no longer fails labels split across elements, compound widgets with summarizing `aria-label` become warnings, and evidence text is no longer cut mid-word (#513).
- **Screen reader:** Skip links phrased like "Zum Inhalt springen" are now recognized (#513).
- **PDF:** Batch template clusters render as a list, so long selectors no longer break the page layout (#518).
- **Batch:** Sitemap diagnostics now compare against the full sitemap instead of the audited sample, ending false "linked but not in sitemap" entries (#514).

## [1.2.0] - 2026-07-17

### Added

- **CLI:** New `report-lint` subcommand checks a JSON report for inconsistent scores, grades, certificates and counts, with `--fail-on` and `--typst-source` (#507).


### Changed

- **Reports:** All score bands and metric definitions now come from one canonical metric registry, documented in `docs/OUTPUT_CONTRACT.md` (#506).
- **Contributors:** Added the report-critic skill, an output coverage matrix, a regression corpus and visual PDF regression tests, and CI now installs poppler so PDF smoke tests actually run (#508–#512).

### Fixed

- **Reports:** The source-quality heading signal now requires exactly one H1 that comes first, instead of contradicting the SEO findings.
- **PDF:** English reports no longer show German SEO details or severity labels, tech stack categories show readable names, and table row stripes are neutral gray.

## [1.1.0] - 2026-07-16

### Added

- **WCAG:** New rules for Focus Not Obscured (2.4.11/2.4.12), Pause, Stop, Hide (2.2.2), Meaningful Sequence (1.3.2), Redundant Entry (3.3.7), Target Size (2.5.8) and Text Spacing (1.4.12).
- **WCAG:** Contrast findings now also report APCA Lc as supplementary information.
- **Journeys:** New commerce journeys check add-to-cart feedback (4.1.3) and quantity-stepper keyboard operation, and the form-error journey now tests up to three forms per page and flags unmanaged focus.
- **Reports:** New EN 301 549 mapping annex, always in JSON (`en301549_annex`, batch `en301549_rollup`) and in the PDF with `--annex en301549`.
- **PDF:** Finding cards in single reports now show an element screenshot, DOM path and measured values, plus a plain-language explanation of the impact.
- **Batch:** Batch reports now identify shared template causes across pages as `template_clusters`.
- **CLI:** New `--format sarif` for GitHub Code Scanning and `--report-mode`, which exits 0 whenever the report was generated (#503).


### Changed

- **WCAG:** AAA and WCAG 2.2-only criteria now always rate as low BFSG relevance.
- **Scoring:** Single-page pass now uses the accessibility score, unmeasured performance no longer counts as 0, and batch verdicts and risk now account for blocking issues and per-page risk.
- **Contributors:** New guard tests check CDP property names and taxonomy severity collisions; architecture documentation was synced.

### Removed

- **SEO:** Commerce no longer classifies cart and checkout pages and no longer reports payment methods, free-shipping thresholds or guest checkout, since a single cold page visit cannot reach them.

### Fixed

- **WCAG:** 18 rules that read non-existent accessibility-tree properties now check the real DOM state, and findings sharing a criterion no longer escalate each other's severity.
- **Journeys:** The form-error journey never clicks purchase or booking buttons.
- **Screen reader:** Region and form landmarks are now recognized, and a collapsed disclosure menu no longer reads as missing navigation (#504, #505).
- **PDF:** Remaining localization gaps and singular/plural errors were fixed, AI visibility word counts are measured per section, and table headers stay with their rows across page breaks.

## [1.0.0] - 2026-06-28

### Added

- **WCAG:** New `form-no-submit` (3.2.2) and `presentation-semantic-children` (1.3.1) rules and granular landmark checks.
- **JSON:** `summary.score` is now available as an alias for `overall_score`, and the screen-reader summary reports `audit_quality` for suspected consent walls (#483).
- **Batch:** Batch reports now detect duplicate titles, descriptions and H1s, canonical conflicts and non-reciprocal hreflang links (#423).
- **SEO:** New shop-gated Commerce module reports product structured data completeness, page kind and links to trust pages such as Impressum, AGB and Widerruf, with a site-wide roll-up in batch reports.


### Changed

- **Scoring:** Accessibility areas no longer collapse to 0 from a few findings, well-configured pages keep a SEO baseline, and screen-reader legal flags come only from confirmed Level-A blockers (#484–#486).
- **Reports:** The diagnosis now counts occurrences, and root-cause analysis is scoped to WCAG findings.
- **PDF:** Single reports were redesigned as a product report with a cover dashboard, quality radar, one chapter per module with a key takeaway, and an action plan grouped by systemic and local problems.
- **PDF:** The performance disclaimer now explains why lab values differ from PageSpeed.
- **JSON:** JSON output is now always canonical English (#406).
- **Contributors:** `AuditReport` was grouped into domain sections, interpretation logic moved out of the builder, and CI was repaired.

### Removed

- **PDF:** The "Hebelwirkung" callouts were removed.
- **CLI:** `--semantic-eval`, the `[semantic_eval]` config section, the `semantic-eval` feature and the `advisory_findings` output were removed.

### Fixed

- **WCAG:** Lazy-load image placeholders and decorative SVG icons no longer count as missing alt text (#487), and 4.1.1 Parsing is no longer critical (#488).
- **Screen reader:** The hardcoded BFSG deadline was removed, empty and synthetic node ids are dropped, and announcement deserts map to 1.3.6 (#479–#482).
- **Reports:** A failing verdict now always gates the certificate, and plural forms are correct throughout.
- **PDF:** A custom `--logo` is shown on the cover again.
- **JSON:** Cached reports now include full module detail.

## [0.49.1] - 2026-06-15


### Changed

- **PDF:** Score gauges are now progress-arc gauges with a fixed-height label and no longer overlap the cover (renderreport 0.2.23).
- **PDF:** The cover headline now labels the finding count as accessibility-scoped (`N Accessibility-Befunde`), so the WCAG-only count no longer reads as a contradiction with other modules.
- **PDF:** Customer-facing passages are now plain language only; the technical interpretation and meta-label prefixes such as "Was das für Kunden bedeutet:" are no longer appended.
- **PDF:** Short indicator modules such as Best Practices and Tech Stack now flow after the preceding module with a light separator instead of each taking a nearly empty page.
- **PDF:** The "no issues" note for Security, SEO and Page Health now appears when a section has no significant findings (score >= 80, or no High/Critical issue for Page Health), not only when it has zero findings (#446).

### Fixed

- **PDF:** Search-experience warnings and component explanations are now re-derived in the run locale instead of leaking canonical English into German reports (#406).
- **PDF:** The "Befunde nach Ursache" divider page is no longer left mostly empty; the root-cause analysis now flows onto it.
- **PDF:** Structured-data counts are now pluralised correctly ("1 Schema" instead of "1 Schemas").
- **PDF:** HTML and selector evidence is now compacted (collapsed whitespace, `data:` URI bodies shortened), so huge tokens no longer blow up table row heights.
- **Performance:** The combined page-weight penalty is now capped at 45 points, so heavy pages with good vitals no longer collapse to a score of 0 (#461).
- **Security:** Vulnerable-library detection now distinguishes Lodash from Underscore and no longer mislabels Lodash 4.x as Underscore.

## [0.49.0] - 2026-06-14

### Fixed

- **Scoring:** Critical risk via the breadth path now triggers on `legal_flags >= 3` alone, and `driven_by`/summary now name the actual trigger (breadth vs. volume) (#457).
- **PDF:** Security, SEO and Page Health sections without findings now show a neutral "no issues found within the audited scope" line instead of staying silent (#446).
- **Performance:** DOM size is now a degressive penalty bounded at 35 points instead of a hard cap at 59, so pages with perfect vitals no longer rank below pages with poor CLS (#455).
- **Performance:** Throttled network profiles now apply the same content-weight caps as the headline score, so a slower profile no longer out-scores a faster one (#456).
- **CLI:** `--reuse-cache` now loads cached audits reliably and rebuilds the full report including UX, journey, dark mode, AI visibility, tech stack and screen-reader data; the verdict is now identical across `--format` (#404).
- **CLI:** The cache signature now includes language and semantic-eval settings, and corrupt cache entries are treated as a cache miss with a warning instead of aborting the run (#405).

## [0.48.0] - 2026-06-13


### Changed

- **Scoring:** Critical risk is now reserved for systemic legal exposure (>= 3 distinct Level A barriers with a critical occurrence, or >= 5 critical occurrences); a single isolated barrier is now High (#250).
- **Scoring:** The catastrophic accessibility band now uses a square-root curve, so sites with many critical failures keep a visible ordering instead of clustering at 4-9.
- **JSON:** Headline Core Web Vitals adopted from the throttled mobile pass are now tagged `lab_throttled_mobile` instead of `lab_headless` (#406).
- **Performance:** The DOM-node score cap now only applies to excessive DOMs (> 6000 / > 10000 nodes), so ordinary content sites no longer cluster at 59.
- **Performance:** The lab-data disclaimer now states that headline vitals use the Lighthouse mobile preset and are intentionally conservative.
- **Mobile:** The mobile score now compresses large penalties instead of collapsing to zero, keeping poor and catastrophic pages distinguishable.

### Fixed

- **JSON:** WCAG findings and SEO heading-issue findings are now canonical English in JSON, while the PDF re-derives the German texts (#406).
- **Performance:** CLS is now the maximum session window as defined by current Core Web Vitals, instead of the cumulative sum of all shifts.
- **Performance:** LCP and TBT are now bounded to the load window, so post-load paints and idle long tasks no longer inflate them.
- **Performance:** Best-practices console-error penalties now count distinct messages instead of raw occurrences.
- **Security:** A present but permissive CSP no longer scores below having no CSP at all; its penalty is now capped at the missing-CSP penalty.
- **UX:** The large-DOM finding now appears whenever its Visual-Hierarchy penalty applies, so the score no longer drops without a stated reason.

## [0.47.0] - 2026-06-13

### Added

- **Screen reader:** The screen-reader summary and risk score now appear in the JSON envelope and in a dedicated PDF section (#411).
- **Reports:** Reports now include a search experience score.
- **Reports:** Reports are now available in German and English; JSON is canonical English and only the PDF follows the run language (#406).
- **PDF:** The single report now has a gauge-based cover, a management summary page, a root-cause analysis section and a timeframe roadmap.
- **PDF:** A customer diagnosis panel, customer-impact categories per finding, recurring-pattern panels, module customer-context callouts and audit-confidence notes were added (#397–#403).


### Changed

- **WCAG:** Tab and table checks no longer overstate passes: `aria-controls` is reported as declared rather than as a valid tabpanel, and only explicit `headers` associations count (#444).
- **Scoring:** Non-contributing modules now carry `weight_pct=0` (weights previously summed to 125%), and dark mode, AI visibility, source quality and tech stack appear as graded indicators (#447).
- **PDF:** Certificate thresholds now follow the official bands (90/75/60/40) with the labels SEHR GUT/GUT/STABIL/AUSBAUFÄHIG/UNGENÜGEND (#449).
- **PDF:** Roadmap wording is now softer ("Verbesserungsfelder", "Geringer Aufwand" instead of "Maßnahmenplan", "Quick Win") (#400).
- **CLI:** Semantic evaluation is now on by default and can be disabled with `--no-semantic-eval` (#451).
- **Contributors:** Removed dead always-pass tree stubs that inflated pass counts, made module-label tests feature-aware, PDF tests now assert values instead of prose, fixed clippy errors and removed the nightly CI schedule (#443, #452).

### Fixed

- **Journeys:** The form-error-announcement journey now compares the real pre-submit URL, so a swallowed error is only flagged when no navigation occurred (#442).
- **PDF:** The batch report now honours `--lang`, and the literal `label-issue` key no longer appears in the SEO issue table.
- **Batch:** Batch audits now guard against too small sample sizes (#450).
- **Performance:** A measurement with no Web Vitals is now treated as not measured instead of scoring 0 and deflating the overall score (#448).
- **CLI:** Rebuilding a report from cache now uses the correct locale (#411).

## [0.46.3] - 2026-06-05

### Fixed

- **WCAG:** The contrast check now skips `aria-hidden="true"` subtrees and `role="presentation"`/`none` elements (#395).
- **JSON:** The JSON report schemas now include `verdict` and `verdict_reasons`.

## [0.46.2] - 2026-06-05


### Changed

- **Contributors:** Fixed clippy and compile failures in rules and test fixtures.

### Fixed

- **WCAG:** The accordion pattern now treats `<summary>` (`DisclosureTriangle`) as a button-like trigger and skips the `<details>` container, removing false positives (#394).

## [0.46.1] - 2026-06-05

### Added

- **CLI:** A pass/warn/fail verdict now sets exit codes 0/1/2, configurable via `[verdict]` in `auditmysite.toml`; `verdict` and `verdict_reasons` were added to all JSON outputs, and runtime errors now exit 3 (was 2) (#390).


### Changed

- **Contributors:** Added a parity-check script against axe-core and pa11y and updated the README feature scope (frame scan, 100+ rules).

### Fixed

- **WCAG:** The 1.4.13 taxonomy title typo "Inzugängliche" is now "Unzugängliche".
- **WCAG:** SVG `suggested_code` now shows both the decorative (`aria-hidden`) and the informative (`role=img` + title) option (#393).
- **SEO:** LocalBusiness schema detection no longer picks the wrong schema and falls back to raw JSON when needed (#390, #391).
- **UX:** Dark mode detection now recognises class-based patterns such as `html.dark` and `[data-theme=dark]` (#392).

## [0.45.3] - 2026-06-03

### Added

- **WCAG:** Same-origin iframes are now scanned for image-alt, button-name, link-name, label, duplicate-id and html-has-lang, with composite selectors such as `iframe#widget [frame] img` (#381).
- **WCAG:** New `aria_valid_attr_value` rule (4.1.2, Level A) validates boolean, tristate, token-list and ID-ref ARIA attributes (#389).

### Fixed

- **WCAG:** The duplicate-id check now runs at Level A instead of only at AAA (#388).
- **WCAG:** The contrast check now walks all text nodes instead of a fixed selector list, bringing detection closer to axe-core (#387).

## [0.45.1] - 2026-06-03

### Added

- **Performance:** The performance score now applies penalties and hard caps for critical page weight, JS size, request count and DOM complexity, and the PDF explains the capping in restructured Vitals/Resources/Bottlenecks subsections.


### Changed

- **Batch:** Failed URLs now appear immediately in the progress output, and timeouts are no longer retried.
- **Dependencies:** renderreport was updated to 0.2.22, picking up the Typst 0.13 keyword-quoting fix; the unused `fluent-syntax` dependency was removed.
- **Contributors:** Split several high-complexity functions, added a `cargo-machete` CI check, removed stale axe-core parity references and compare scripts, and updated the batch JSON schema and PDF tests (#382–#386).

### Fixed

- **Batch:** Hung pages no longer stall a batch indefinitely; each attempt and each page reset now has a timeout.

## [0.45.0] - 2026-05-30

### Added

- **PDF:** The executive summary now explains the score driver and the WCAG coverage scope, including a dedicated note for 100/100 reports (#369, #372, #379).
- **JSON:** Findings now carry `confidence`, `false_positive_risk`, `verification`, `complexity`, `complexity_reason`, `expected_impact`, `bfsg_relevance` and a `remediation_priority` decoupled from severity (#370–#377).
- **JSON:** The summary now includes `wcag_coverage`, `accessibility_score_breakdown`, `management_risks` and `top_actions` (#369, #372, #378, #380).
- **Batch:** Batch JSON now includes `internal_comparison` with module extremes, outlier URLs and root causes (#375).


### Changed

- **Reports:** Time-based effort labels were replaced by complexity levels (#374).

## [0.44.0] - 2026-05-30


### Changed

- **PDF:** Assessment labels now follow the score band ("Gute Basis" no longer appears below 60), filler words were removed, and the verdict tier now drops when legal flags exist (#355, #356).
- **PDF:** The performance interpretation now names the weak metrics and contrasts them with CLS/TBT (#367).
- **PDF:** "Next steps" now come before the technical module details, and heading levels and section titles were made distinct (#361–#363).
- **Dependencies:** renderreport was updated to 0.2.20, so breakable tables now span pages after keep-with-next headings (#366).
- **Contributors:** Fixed lints surfaced by clippy 1.95.

### Fixed

- **PDF:** Raw rule identifiers such as `aria_hidden_focus` now resolve to localized fix texts, and mobile and journey categories are now localized (#357, #358).
- **PDF:** Repeated journey findings are now deduplicated, and diagnosis callouts no longer repeat their title (#358, #359).
- **PDF:** The appendix "Vollständige Fundstellen" header now only appears when violations exist, and the first criticality tier now stays on the divider page (#364, #365).

## [0.43.0] - 2026-05-30


### Changed

- **PDF:** The content-depth label now marks its 300-word threshold as a guideline, and the SEO interpretation notes when strong technical SEO meets weak content depth (#3, #4).
- **PDF:** The mobile touch-target sentence now notes when the issue is locally limited, so a high score with many small targets reads consistently (#8).
- **Contributors:** Introduced `AuditContext` and pluggable snapshot dispatch so `NormalizedReport` is a pure serializable type (#351–#354).

### Fixed

- **PDF:** Empty pages caused by double page breaks no longer appear (renderreport 0.2.19).

## [0.42.0] - 2026-05-29


### Changed

- **CLI:** A failing audit module now logs a warning instead of aborting the whole audit (#341).
- **Contributors:** Wired `AuditCatalog` into the pipeline, added a `ReportRenderer` trait skeleton, and added integration tests for browser pool, batch errors, consent and screenshots plus unit tests for Lighthouse scoring curves (#339–#348).

### Fixed

- **Screen reader:** The landmark score now requires all four landmarks (banner, navigation, contentinfo, main), and each missing one is now flagged (#350).
- **Screen reader:** Links and buttons whose name contains icon-font characters, and headings that do not start with H1 or place H1 after H2/H3, are now flagged (#350).

## [0.41.0] - 2026-05-29

### Added

- **JSON:** Reports now include an `interpretation` block with pre-computed DE/EN assessment texts (#336).
- **Batch:** The batch summary now includes `top_recurring_rules`, `violated_rule_count`, `legal_flags` and `risk` (#337).


### Changed

- **Contributors:** Moved all modules onto a catalog-driven pipeline, replaced inline page-rule calls with a table-driven catalog, turned builders into pure mappers, and added per-module fixture tests; audit output is unchanged (#330–#335, #338).

## [0.40.1] - 2026-05-29


### Changed

- **Scoring:** `blocking_issues` now counts only Medium and higher findings, so low-severity advisories no longer raise the risk level.
- **Contributors:** README corrections and a clippy fix in the screen-reader analyzer.

### Removed

- **Reports:** The report history feature and its `history.json` sidecar were removed.
- **CLI:** The `--compare` mode was removed.

### Fixed

- **WCAG:** The accordion pattern no longer reports a false `aria-controls` violation on collapsed triggers whose target panel is hidden.

## [0.40.0] - 2026-05-29

### Added

- **Screen reader:** New screen-reader module builds the reading sequence from the accessibility tree, renders announcements, provides virtual navigation lists (headings, landmarks, links, forms, tables) and detects issues from the reading sequence (#323–#326).
- **Screen reader:** Findings are now mapped from WCAG via EN 301 549 to BFSG paragraphs, and the screen-reader audit is exported as JSON (#327, #328).

## [0.39.2] - 2026-05-28

### Fixed

- **Reports:** Several consistency issues between report values were fixed.

## [0.39.1] - 2026-05-28

### Added

- **Reports:** The rule `seo.headings.skipped_level` now has its own explanation in German and English.


### Changed

- **Contributors:** `ARCHITECTURE.md`, `CHANGELOG.md` and `reports/README.md` were removed from the repository.

### Fixed

- **Journeys:** A missing `<main>` in the mobile accessibility tree is now reported as low-severity friction with a reduced penalty when the element exists in the DOM but a consent overlay hides it, instead of contradicting the passing `landmark-main-present` check.
- **JSON:** Recurring-rule aggregation now uses the finding severity instead of a rule-registry lookup.
- **CLI:** `--request-mode` now reaches the run, so the request-mode prompt is skipped as intended.

## [0.39.0] - 2026-05-28

### Added

- **Browser:** Interactive runs now ask whether the browser should identify as a normal browser or as the `auditmysite/<version>` bot; `--request-mode browser|bot` sets this for scripted and CI use, which gets audits past bot checkpoints such as Vercel's Security Checkpoint.

## [0.38.0] - 2026-05-28

### Added

- **JSON:** `PageEntry` now carries flat per-module score fields. (#309)

### Fixed

- **Scoring:** The Low risk summary now mentions high-severity interactive findings. (#311)
- **JSON:** Single-page reports now populate `top_recurring_rules`. (#308)
- **JSON:** `affected_selectors` now also includes plain tag selectors. (#310)

## [0.37.0] - 2026-05-28


### Changed

- **Journeys:** Journey detection and reporting were expanded.
- **Scoring:** `interactive_critical_issues` now feed into the risk assessment score and level.
- **Reports:** The executive summary and the single-page report were improved.
- **CLI:** Additional pipeline and config options are now available.

## [0.36.0] - 2026-05-28

### Added

- **Journeys:** The new Accessibility Journey layer drives the page with real keyboard and pointer input via `--interactive off|basic|full` (default `off`, also `[interactive]` in `auditmysite.toml`) and records a reproducible tab-walk trace. (#292)
- **Journeys:** Interactive findings now cover hidden focusable elements, missing focus indicators, reverse tab-order jumps, and the patterns skip link, modal, disclosure, accordion, tabs and menu. (#296)
- **Journeys:** Form error announcement, SPA navigation (title, H1 and focus after client-side routing) and a link inventory (generic or duplicate link texts, heading skips, missing H1, unlabelled landmarks) are now checked.
- **PDF:** Single-page reports now include an Accessibility Journey detail section.
- **Batch:** Batch PDF reports now include an aggregated interactive journey section.
- **CLI:** `--semantic-eval` adds advisory findings from a semantic AI evaluation, and `--export-snapshot` exports the AX tree and journey trace as YAML.


### Changed

- **Journeys:** Generic link-text stopwords now come from the locale files, with German and English always merged so bilingual sites stay covered. (#299)
- **Contributors:** README documentation for the journey layer and semantic evaluation, integration-test fixes, clippy fixes and formatting. (#300)

### Fixed

- **WCAG:** Empty links are no longer reported twice under 2.4.4 and 4.1.2, which had inflated `severity_counts`.
- **Journeys:** Public-sector pages are now recognised by keywords such as Rathaus or Bürgeramt, and the hub threshold was lowered from 80 to 40 links.
- **Reports:** Heading findings now carry a proper technical-impact text instead of the raw analyzer message.
- **JSON:** `accessibility_journey`, `interactive_findings` and `advisory_findings` now appear in the JSON output.
- **SEO:** `soft_404_status` is now only set for a confirmed soft 404, not for real 404 or 301 responses.
- **Performance:** Fonts loaded via `@font-face` are no longer counted as CSS, and CSS coverage now reports 0 % instead of 100 % when nothing was measured.
- **UX:** Contact information in headings and static text is now detected, not only in links.

## [0.35.0] - 2026-05-27

### Added

- **PDF:** A measurement-limitations callout now explains these warnings and names the gap between desktop and LhMobile score when it is 15 points or more. (#289)
- **JSON:** The summary now contains `lh_mobile_score`, `ux_score` and `journey_score`.
- **Performance:** Implausible headless measurements (TBT 0 on heavy pages, SI/TTI falling back to LCP, INP not measurable, LCP not captured under throttling) are now detected as `measurement_warnings`. (#291)
- **Security:** Missing `Permissions-Policy`, COOP and CORP headers are now reported as low-severity issues.


### Changed

- **Scoring:** Any critical finding now caps the overall score at 49 instead of 94/96.
- **Contributors:** The redundant release build was removed from the CI workflow.

## [0.34.0] - 2026-05-26

### Added

- **PDF:** Technical SEO issues now appear in the PDF report.
- **Batch:** Batch audits now detect orphan pages not linked from any audited page and conflicting `@id` entities in the schema graph across pages.
- **SEO:** New checks for missing SRI `integrity` on external scripts and stylesheets, synchronous scripts in `<head>`, broken fragment anchors, generic link texts and internal links with query parameters.
- **SEO:** `hreflang` is now validated for `x-default` and self-reference, and noindex pages listed in the sitemap are flagged.


### Changed

- **Contributors:** Clippy fixes and a missing test fixture field.

## [0.33.0] - 2026-05-26

### Added

- **WCAG:** `landmark-banner-present` and `landmark-main-present` (1.3.1) now fire when the banner or main landmark is missing entirely.
- **SEO:** `images_without_srcset` flags `<img>` elements outside `<picture>` without `srcset`.
- **SEO:** JSON-LD types such as Article, Product, Event, Recipe and Review are now checked for required properties per Google's rich-result spec, including items nested in `@graph`.


### Changed

- **Contributors:** Release artifacts in CI are now kept for one day only.

## [0.32.0] - 2026-05-24

### Added

- **JSON:** Summary and page entries now state `severity_counts_scope` (`wcag_only`). (#274)


### Changed

- **PDF:** Remaining hard-coded report texts (history trend, structural cause, module names, metrics) are now localized. (#258)
- **Performance:** Speed Index now counts towards the performance score at 10 % instead of being measured but ignored. (#271)

### Fixed

- **WCAG:** The frame-title check now skips visually hidden iframes. (#267)
- **WCAG:** Raw-URL link text is no longer flagged under 2.4.4 when the surrounding context describes the link. (#269)
- **SEO:** FAQ and question headings now get the 100-character limit before the level-based 70-character cap applies. (#268)
- **Performance:** `load_time` and `domContentLoaded` are now only recorded when the navigation event fired, TTI is no longer reported below LCP, and CLS and long-task entries are no longer double-counted. (#270, #272, #273)

## [0.31.0] - 2026-05-23


### Changed

- **Batch:** Recurring-rule severity in batch reports now comes from the taxonomy base severity instead of the highest per-finding severity. (#279)

### Fixed

- **WCAG:** Screen-reader-only, off-screen and zero-size text no longer produces `contrast.weak` false positives. (#280)
- **WCAG:** The 1.4.13 title and description now match what the check actually tests. (#278)
- **WCAG:** The umbrella rules `structure.missing` and `name_role.missing` no longer carry an incorrect axe id. (#277)
- **WCAG:** `aria_hidden_focus.invalid` and `aria_prohibited_attr.invalid` now have their own explanations instead of colliding with other 4.1.2 texts. (#275)
- **Reports:** Findings without fix guidance no longer emit empty strings, and 1.4.10 Reflow now has an explanation. (#276)

## [0.30.0] - 2026-05-23


### Changed

- **WCAG:** A raw URL used as link text is now a warning instead of a violation.
- **Batch:** Batch PDF report texts are now localized in German and English.
- **SEO:** FAQ headings may now be up to 100 characters long.
- **Contributors:** Clippy fixes for Rust 1.95.

### Fixed

- **WCAG:** The frame-title check no longer flags hidden, `aria-hidden` or 0×0 px iframes.

## [0.29.0] - 2026-05-22

### Added

- **WCAG:** The rule taxonomy now maps more than 20 additional criteria, including 1.2.1, 1.2.2, 2.2.x, 2.4.8/2.4.9, 2.5.x, 3.1.x, 3.3.x and 4.1.1.
- **JSON:** Tech stack and pattern analysis are now part of the JSON output.

### Fixed

- **WCAG:** Semi-transparent foreground and background colors are now composited over white before the contrast ratio is calculated.

## [0.28.0] - 2026-05-22

### Added

- **WCAG:** Text on images and gradients is now checked by sampling screenshot pixels, and confirmed violations are separated from manual-review cases. (#264)


### Changed

- **PDF:** Module details and action texts now come from Fluent locale files instead of inline language checks. (#258)
- **Contributors:** New contrast test fixtures.

### Fixed

- **WCAG:** Contrast now resolves `rgba` and `opacity` foreground and background colors correctly in the browser. (#266)
- **PDF:** The empty "SEO & Sichtbarkeit" section header page is gone.

## [0.27.0] - 2026-05-21


### Changed

- **Contributors:** First release in this repository with a clean repository root; earlier history is archived in branch `archive/main-history`.
