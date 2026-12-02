---
title: "Criteria of the shared rules"
description: "Which single WCAG criterion and level each shared rule reports a finding under, where it comes from and where it is checked."
---

The criterion and the level of a shared rule are not written in auditmysite. They come from
`a11y-rules` (#1119): `primary_wcag_of(id)` names the one criterion a finding is reported under
and `wcag_level_of(id)` its conformance level, derived from the criterion; `Meta.wcag` stays the
set of related criteria. `wcag::shared::criterion_of`, `level_of` and `min_level_of` read them,
and `SHARED_RULES` keeps only the id, the display name and the reference page.
`tests/rule_metadata_source.rs` checks, for every shared id, that the criterion is one of the
criteria in `Meta.wcag`, that a level exists exactly when a criterion does, and that the
taxonomy entry (`src/taxonomy/rules.rs`) says the same criterion and level.

A rule without a primary criterion is a best practice: it is reported without a criterion
(`wcag_criterion` is empty), runs at every conformance level, and its taxonomy entry carries no
criterion. These are the eight best-practice rules of `a11y-rules`: `landmarks/not-top-level`,
`landmarks/banner-duplicate`, `landmarks/contentinfo-duplicate`, `landmarks/content-outside`,
`aria/role-redundant`, `lists/role-redundant`, `patterns/tooltip-unreferenced` and
`frames/cross-origin`. They are review findings, so they never cost score points. With
`patterns/tooltip-unreferenced` no longer reported under 1.4.13, that criterion counts as manual
review.

The picks that are not self-evident:

| Id | Reported under | `Meta.wcag` | Why |
| --- | --- | --- | --- |
| `headings/empty` | 2.4.6 | 1.3.1, 2.4.1, 2.4.6 | Empty headings were always reported under 2.4.6. |
| `landmarks/main-missing` | 2.4.1 | 1.3.1, 2.4.1 | The main landmark is the bypass target, as in axe `landmark-one-main`. |
| `ids/duplicate` | 4.1.2 | 4.1.2 | WCAG 2.2 dropped 4.1.1; a duplicate id only breaks something where an IDREF points to it (axe `duplicate-id-aria`). |
| `keyboard/hidden-focusable` | 4.1.2 | 1.3.1, 4.1.2 | Same as axe `aria-hidden-focus`. |
| `zoom/viewport-*` | 1.4.4 | 1.4.4 | All viewport findings sit together under 1.4.4. |
| `headings/h1-missing` | 1.3.1 | 1.3.1, 2.4.1, 2.4.6 | The finding names 1.3.1 but is a best practice; the taxonomy entry carries no criterion on purpose (#779). |

The picks above are `a11y-rules`' own (`primary_wcag`); `frames/name-missing` is 4.1.2 and
`images/server-side-map` 2.1.1. `headings/h1-missing` is the one rule whose taxonomy entry has
no criterion although `a11y-rules` names 1.3.1 (#779); the test pins it.

Differences in behaviour from the auditmysite rules the shared rules replaced (for example
multiple `h1` is a `REVIEW`, a missing navigation/banner/contentinfo landmark is a `REVIEW`,
`heading` without `aria-level` is no finding, no cap of 250 findings per rule) are in the
rule contracts (`tests/fixtures/rule_contracts/`) and in the git history of
`src/wcag/shared.rs` before #1119, which carried the adoption notes of each rule.
