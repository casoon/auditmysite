# Monolith Quality Plan (`auditmysite`)

Status: **Active** (created 2026-12-04)

`auditmysite` is intentionally maintained as a **single-crate monolith**. This plan does not split the repository into a Cargo workspace. Instead, it establishes strict internal layering and file-size hygiene inside the single crate so the ~213k LOC codebase stays fast to navigate, safe to refactor, and free of circular module dependencies.

## Ground Rules (Mandatory for Every Work Package)

1. **Zero behaviour change:** No JSON schema changes, no CLI flag changes, no score/verdict/finding-id changes, no PDF wording changes.
2. **Preserve re-exports:** When splitting a `.rs` file into a directory module (`foo.rs` → `foo/mod.rs` + submodules), keep all existing `pub` and `pub(crate)` exports identical at `foo::*`.
3. **One work package = one PR / branch:** Never mix file splits with backward-import refactors in the same commit.
4. **Update `docs/ARCHITECTURE.md`:** Whenever a module is added, split, or moved, update `docs/ARCHITECTURE.md` in the same commit (per `CLAUDE.md`).
5. **No barrierlab patches:** Never commit `.cargo/config.toml` or a patched `Cargo.lock`.
6. **Required verification before commit/push:**
   ```bash
   cargo fmt --all --check
   cargo check --all-features
   cargo test --lib
   cargo test --test architecture_test
   cargo test --test taxonomy_catalogue
   cargo doc --all-features --no-deps
   ```
   (Run with `RUSTDOCFLAGS="-D warnings"` for `cargo doc`.)

---

## Work Packages

### WP1 — Split `src/audit/normalized.rs` (4,354 LOC)

**Goal:** Turn `src/audit/normalized.rs` into a cohesive directory module `src/audit/normalized/` with no file exceeding ~1,200 LOC.

- **Suggested layout:**
  - `src/audit/normalized/mod.rs` — core `NormalizedReport` / `NormalizedFinding` structs, constructors, re-exports.
  - `src/audit/normalized/findings.rs` — finding normalization, grouping, legal-flag / occurrence helpers.
  - `src/audit/normalized/scores.rs` — score derivation, breakdown, viewport blending helpers.
  - `src/audit/normalized/tests.rs` — unit tests (`#[cfg(test)]`).
- **Done when:** All callers compile unchanged, `cargo test --lib` and `cargo check --all-features` pass, no single file in `src/audit/normalized/` exceeds 1,500 LOC.

### WP2 — Split `src/accessibility/dom_document.rs` (4,082 LOC)

**Goal:** Turn `src/accessibility/dom_document.rs` into `src/accessibility/dom_document/` separated by responsibility.

- **Suggested layout:**
  - `src/accessibility/dom_document/mod.rs` — `CdpDocument` struct and `a11y_dom::Document` trait impl.
  - `src/accessibility/dom_document/snapshot.rs` — CDP DOMSnapshot parsing and node/tree construction.
  - `src/accessibility/dom_document/rendering.rs` — `a11y_dom::Rendering` impl (computed styles, layout, probes, backdrop).
  - `src/accessibility/dom_document/tests.rs` — unit tests (`#[cfg(test)]`).
- **Done when:** All callers and `a11y-corpus` tests pass unchanged; no single file exceeds 1,500 LOC.

### WP3 — Split `src/audit/pipeline/mod.rs` (3,458 LOC)

**Goal:** Extract distinct concerns from `src/audit/pipeline/mod.rs` into sibling files inside the existing `src/audit/pipeline/` directory.

- **Suggested layout:**
  - `src/audit/pipeline/config.rs` — `PipelineConfig`, `Default`, and `with_*` builders.
  - `src/audit/pipeline/run_rules.rs` — rule execution orchestration (shared rules, tree rules, page rules, inline rules).
  - `src/audit/pipeline/viewport.rs` — desktop/mobile viewport pass execution and dark-scheme pass wiring.
  - `src/audit/pipeline/mod.rs` — top-level `run_single_audit` / `audit_page` entry points and re-exports.
- **Done when:** `default_is_the_default_cli_run` and `cargo test --all-features --lib` pass; `mod.rs` is under 1,200 LOC.

### WP4 — Extract Cycle-Free Collection & Contract Types (`backward_imports.txt` Wave 1)

**Goal:** Remove the root cause of ~40% of the upward imports in `tests/fixtures/architecture/backward_imports.txt`.

- **Why:** Analysis modules (`performance/`, `best_practices/`, `seo/`, `mobile/`, `privacy/`, `tech_stack/`, `patterns/`) import `crate::audit::collection::{Collected, CollectionLog, ...}` and `crate::audit::module::AuditModule` — while `crate::audit` imports all of them back.
- **Steps:**
  1. Inspect what symbols analysis modules actually import from `crate::audit::*`.
  2. Move pure, leaf value types (such as `Collected`, `CollectionState`, `CollectionLog`, `CollectorSpec`, and shared finding/contract enums that do not depend on `AuditReport`) into `src/model/` (or a new leaf module `src/contracts/` that imports only `src/model/`).
  3. Re-export them from `crate::audit::*` so external/internal callers keep working, then switch analysis modules to import from `crate::model` / `crate::contracts`.
  4. Update `tests/fixtures/architecture/backward_imports.txt` to the new lower counts (remove lines that reach 0).
- **Done when:** `cargo test --test architecture_test` passes with `performance/*` and `best_practices/*` at 0 upward imports.

### WP5 — Break the Three Largest Upward-Import Clusters (`backward_imports.txt` Wave 2)

**Goal:** Eliminate upward `crate::audit` imports in the three heaviest files:
1. `src/seo/technical.rs` (36 imports)
2. `src/a11y_journey/mod.rs` (29 imports)
3. `src/security/mod.rs` (25 imports)

- **Steps:**
  - Work one module per commit (`seo`, then `a11y_journey`, then `security`).
  - Pass required context/types via function parameters or leaf types from WP4 instead of reaching up into `crate::audit`.
  - Lower or remove the corresponding lines in `tests/fixtures/architecture/backward_imports.txt` in each commit.
- **Done when:** All three files are removed from `tests/fixtures/architecture/backward_imports.txt` and `cargo test --test architecture_test` is green.

### WP6 — Drain Remaining Upward Imports to Zero & Hygiene Cleanup

**Goal:** Bring `tests/fixtures/architecture/backward_imports.txt` to 0 entries and enforce zero upward imports in `tests/architecture_test.rs`.

- **Steps:**
  1. Clear the remaining small files (`seo/*`, `privacy/*`, `mobile/*`, `wcag/*`, `patterns/*`, `page_flow/*`, `tech_stack/*`, and `#[cfg(feature = "experimental")]` modules).
  2. Verify both default features and `--all-features` (including `--features experimental,mcp,dev-tools`).
  3. Add `.serena/` to `.gitignore`.
- **Done when:** `tests/fixtures/architecture/backward_imports.txt` has 0 file entries and `cargo test --all-features --test architecture_test` passes.
