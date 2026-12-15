//! Release contract tests.
//!
//! These tests keep the installer and release workflow aligned so published
//! artifacts can actually be installed.

use std::path::PathBuf;

fn read_repo_file(path: &str) -> String {
    let full_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&full_path)
        .unwrap_or_else(|e| panic!("Failed to read {}: {}", full_path.display(), e))
}

/// Release archives come from dist (`dist-workspace.toml`, which generates
/// `release.yml`): `auditmysite-<target>.tar.gz` (`.zip` on Windows) with a
/// `.sha256` beside it. The GitHub Action and the container image download
/// exactly those names, so a change on one side breaks the other.
#[test]
fn test_installers_and_dist_agree_on_archive_and_checksum_names() {
    let dist = read_repo_file("dist-workspace.toml");
    let release_yml = read_repo_file(".github/workflows/release.yml");
    let action = read_repo_file("scripts/action-install.sh");
    let dockerfile = read_repo_file("Dockerfile");

    assert!(dist.contains("unix-archive = \".tar.gz\""), "{dist}");
    for target in [
        "aarch64-apple-darwin",
        "x86_64-apple-darwin",
        "aarch64-unknown-linux-musl",
        "x86_64-unknown-linux-musl",
        "aarch64-pc-windows-msvc",
        "x86_64-pc-windows-msvc",
    ] {
        assert!(
            dist.contains(&format!("\"{target}\"")),
            "dist target {target}"
        );
    }
    assert!(
        release_yml.contains("dist build"),
        "release.yml must be the workflow dist generates"
    );

    assert!(action.contains("archive_name=\"${BINARY_NAME}-${platform}.${ext}\""));
    assert!(action.contains("\"$base_url/$archive_name.sha256\""));
    // Releases before dist keep installing through the old names.
    assert!(action.contains("archive_name=\"${BINARY_NAME}-${version}-${legacy_platform}.${ext}\""));

    assert!(dockerfile.contains("archive=\"auditmysite-${target}.tar.gz\""));
    assert!(dockerfile.contains("\"${url}.sha256\""));
    assert!(dockerfile.contains("x86_64-unknown-linux-musl"));
}

/// The old install.sh link keeps working: it hands over to the installer
/// that every release ships.
#[test]
fn test_install_sh_forwards_to_the_release_installer() {
    let install_sh = read_repo_file("install.sh");
    assert!(install_sh.contains("releases/latest/download/auditmysite-installer.sh"));
    assert!(install_sh.contains("AUDITMYSITE_UNMANAGED_INSTALL"));
}

#[test]
fn test_readme_documents_the_installers() {
    let readme = read_repo_file("README.md");

    assert!(readme.contains("releases/latest/download/auditmysite-installer.sh | sh"));
    assert!(readme.contains("releases/latest/download/auditmysite-installer.ps1 | iex"));
    assert!(readme.contains(".sha256"));
}

#[test]
fn test_release_build_requires_quality_gates_to_pass_first() {
    // A version tag must not be able to produce release binaries without the
    // same commit having passed fmt/clippy/tests/dependency-audit first. The
    // gates live in release-gates.yml, which dist calls as a plan job; every
    // build job needs it. Text-based, not a real YAML parse.
    let release_yml = read_repo_file(".github/workflows/release.yml");
    let gates_yml = read_repo_file(".github/workflows/release-gates.yml");
    let ci_yml = read_repo_file(".github/workflows/ci.yml");
    let dist = read_repo_file("dist-workspace.toml");

    assert!(dist.contains("plan-jobs = [\"./release-gates\"]"), "{dist}");
    assert!(
        gates_yml.contains("uses: ./.github/workflows/ci.yml"),
        "release gates must call the full CI workflow"
    );
    assert!(
        ci_yml.contains("workflow_call:"),
        "ci.yml must declare workflow_call so release-gates.yml can call it"
    );
    assert!(release_yml.contains("/.github/workflows/release-gates.yml"));

    let build = workflow_job_body(&release_yml, "build-local-artifacts");
    assert!(
        build.contains("- custom-release-gates"),
        "the build jobs must depend on the release gates"
    );
    // Global artifacts and the release itself come after the local builds.
    assert!(workflow_job_body(&release_yml, "build-global-artifacts")
        .contains("- build-local-artifacts"));
    assert!(workflow_job_body(&release_yml, "host").contains("- build-local-artifacts"));
}

#[test]
fn test_release_build_uses_locked_lockfile() {
    // Release binaries must be built from the exact checked-in Cargo.lock,
    // not a silently re-resolved one. dist calls cargo without --locked, so
    // every build job checks the lockfile first (github-build-setup).
    let dist = read_repo_file("dist-workspace.toml");
    let setup = read_repo_file(".github/build-setup.yml");
    let release_yml = read_repo_file(".github/workflows/release.yml");
    assert!(dist.contains("github-build-setup = \"../build-setup.yml\""));
    assert!(setup.contains("cargo metadata --locked"));
    let build = workflow_job_body(&release_yml, "build-local-artifacts");
    assert!(build.contains("cargo metadata --locked"), "{build}");
}

#[test]
fn test_release_and_pre_push_use_shared_version_check() {
    let pre_push = read_repo_file("scripts/pre-push-check.sh");
    let gates_yml = read_repo_file(".github/workflows/release-gates.yml");
    let version_check = read_repo_file("scripts/check-version-match.sh");

    assert!(
        pre_push.contains("./scripts/check-version-match.sh")
            || pre_push.contains("\"$REPO_ROOT/scripts/check-version-match.sh\""),
        "pre-push must run the shared version check"
    );
    assert!(
        gates_yml.contains("./scripts/check-version-match.sh"),
        "release gates must run the shared version check"
    );
    assert!(
        version_check
            .contains("Tag version $tag_name does not match Cargo.toml version $CARGO_VERSION"),
        "shared version check must fail clearly on mismatched versions"
    );
}

/// The crate is published only by the release workflow, through crates.io
/// Trusted Publishing: after the GitHub release (a dist publish job), behind
/// the reviewer of the `crates-io` environment (who checks the docs.rs
/// sandbox job first, #588), from the checked-in lockfile, with a short-lived
/// OIDC token and no stored registry secret.
#[test]
fn crate_is_published_by_the_release_workflow_through_trusted_publishing() {
    let release_yml = read_repo_file(".github/workflows/release.yml");
    let caller = workflow_job_body(&release_yml, "custom-publish-crate");
    assert!(caller.contains("- host"), "{caller}");
    assert!(caller.contains("\"id-token\": \"write\""), "{caller}");

    let publish_yml = read_repo_file(".github/workflows/publish-crate.yml");
    let publish = workflow_job_body(&publish_yml, "publish-crate");
    assert!(publish.contains("environment: crates-io"), "{publish}");
    assert!(publish.contains("id-token: write"), "{publish}");
    assert!(
        publish.contains("rust-lang/crates-io-auth-action@"),
        "{publish}"
    );
    assert!(publish.contains("cargo publish --locked"), "{publish}");
    for workflow in [&release_yml, &publish_yml] {
        assert!(
            !workflow.contains("secrets.CARGO_REGISTRY_TOKEN"),
            "no stored registry token"
        );
    }
    assert_eq!(
        publish_yml.matches("cargo publish").count(),
        1,
        "one publish step"
    );
    assert!(!release_yml.contains("cargo publish"));
}

/// Body of a top-level job in a workflow file: from `  <name>:` up to the
/// next top-level job (or the end of the file).
fn workflow_job_body<'a>(workflow: &'a str, job: &str) -> &'a str {
    let header = format!("\n  {job}:\n");
    let start = workflow
        .find(&header)
        .unwrap_or_else(|| panic!("workflow must have a top-level `{job}:` job"))
        + header.len();
    let rest = &workflow[start..];
    let end = rest
        .match_indices("\n  ")
        .find(|(i, _)| {
            let line = &rest[i + 3..];
            !line.starts_with(' ') && !line.starts_with('#')
        })
        .map_or(rest.len(), |(i, _)| i);
    &rest[..end]
}

/// The job-level `if:` condition, if the job has one.
fn job_condition(job_body: &str) -> Option<&str> {
    job_body
        .lines()
        .find_map(|line| line.strip_prefix("    if:"))
        .map(str::trim)
}

#[test]
fn test_release_quality_gate_runs_browser_tests_but_not_coverage() {
    // Release.yml calls ci.yml
    // as its quality gate, so every CI job that can skip itself can also skip
    // the release gate. In a called workflow the `github` context is the
    // caller's (`event_name == 'push'`, `ref == 'refs/tags/v*'`), so a guard
    // on `event_name` does not tell the release call apart — the only safe
    // contract for `browser-smoke` is to have no job-level condition at all.
    let ci_yml = read_repo_file(".github/workflows/ci.yml");

    let browser_smoke = workflow_job_body(&ci_yml, "browser-smoke");
    assert!(
        browser_smoke.contains("--test integration_test"),
        "`browser-smoke` must run the Chrome integration tests"
    );
    // The WCAG corpus runs sharded in its own job; every shard must run it.
    let corpus = workflow_job_body(&ci_yml, "detection-corpus");
    assert!(
        corpus.contains("--test detection_corpus_test")
            && corpus.contains("shard: [1, 2, 3]")
            && corpus.contains("CORPUS_SHARD: ${{ matrix.shard }}/3"),
        "`detection-corpus` must run every shard of the WCAG detection corpus"
    );
    for (job, body) in [
        ("browser-smoke", browser_smoke),
        ("detection-corpus", corpus),
    ] {
        assert_eq!(
            job_condition(body),
            None,
            "`{job}` must not carry a job-level `if:` — it would be able to \
             skip the browser tests for the tagged release commit"
        );
    }

    // Coverage is a measurement, not a release gate: it is no job of the
    // full QA (where it set the wall time of the pre-tag dispatch) but its own
    // workflow, started by hand only.
    assert!(
        !ci_yml.contains("\n  coverage:\n") && !ci_yml.contains("cargo tarpaulin"),
        "coverage must not run inside the full QA"
    );
    let coverage_yml = read_repo_file(".github/workflows/coverage.yml");
    let triggers = coverage_yml.split("permissions:").next().unwrap();
    assert!(triggers.contains("workflow_dispatch:"));
    assert!(!triggers.contains("push:") && !triggers.contains("pull_request:"));
    assert!(!triggers.contains("schedule:") && !triggers.contains("workflow_call:"));
    assert!(workflow_job_body(&coverage_yml, "coverage").contains("timeout-minutes:"));
}

/// The tag run skips the full QA only on proof: `qa-proof` found a green
/// dispatch of every job on the same code. Any failed job fails the gate
/// workflow, and the builds need it, so they never start without either a
/// passing `quality-gates` or that proof.
#[test]
fn release_skips_quality_gates_only_with_a_green_full_qa_dispatch() {
    let gates_yml = read_repo_file(".github/workflows/release-gates.yml");
    let proof = workflow_job_body(&gates_yml, "qa-proof");
    assert!(proof.contains("python3 scripts/check-mutation-coverage.py --full"));
    assert!(proof.contains("actions: read") && proof.contains("timeout-minutes:"));
    assert!(!proof.contains("continue-on-error"));

    let gates = workflow_job_body(&gates_yml, "quality-gates");
    assert!(gates.contains("needs: [qa-proof]"));
    assert_eq!(
        job_condition(gates),
        Some("${{ !cancelled() && needs.qa-proof.outputs.covered != 'true' }}")
    );

    // A failed job fails the whole gate workflow, so nothing may soften one.
    assert!(!gates_yml.contains("continue-on-error"));

    let script = std::process::Command::new("python3")
        .arg("scripts/test_check_mutation_coverage.py")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Python 3 is required for release gate tests");
    assert!(
        script.status.success(),
        "{}",
        String::from_utf8_lossy(&script.stderr)
    );
}

#[test]
fn release_requires_complete_detector_contracts_and_mutation_check() {
    // The contract gate runs in every plain `cargo test` (never ignored), so
    // CI's test jobs and the local release check enforce it alike.
    let gate = read_repo_file("tests/rule_contract_gate.rs");
    let body = gate
        .split("fn every_active_detector_has_a_complete_contract")
        .next()
        .expect("contract gate missing");
    let attributes = body.rsplit("#[test]").next().unwrap_or_default();
    assert!(
        !attributes.contains("#[ignore"),
        "the contract gate must not be ignored"
    );
    assert!(gate.contains("deferred entries never pass the gate"));

    let local = read_repo_file("scripts/release-check.sh");
    assert!(local.contains("cargo test --test rule_contract_gate"));
    assert!(local.contains("scripts/mutation-check.py"));

    let ci = read_repo_file(".github/workflows/ci.yml");
    let mutation = workflow_job_body(&ci, "mutation-check");
    assert!(mutation.contains("python3 scripts/mutation-check.py"));
    assert!(mutation.contains("timeout-minutes"));
    // The tag run may skip the shards only through the coverage job, which
    // falls back to running them (the gate is never skipped without evidence).
    assert!(mutation.contains("needs: [mutation-coverage]"));
    assert!(mutation.contains("needs.mutation-coverage.outputs.covered != 'true'"));
    assert!(mutation.contains("--shard ${{ matrix.shard }}/16"));
    let coverage = workflow_job_body(&ci, "mutation-coverage");
    assert!(coverage.contains("python3 scripts/check-mutation-coverage.py"));
    assert!(coverage.contains("actions: read"));
}

#[test]
fn release_requires_completed_v2_milestone_before_build() {
    let workflow = read_repo_file(".github/workflows/release-gates.yml");
    let verify = workflow_job_body(&workflow, "verify-version");
    assert!(verify.contains("check-v2-readiness.py --version \"$GITHUB_REF_NAME\""));
    assert!(!verify.contains("continue-on-error"));
    assert!(workflow_job_body(
        &read_repo_file(".github/workflows/release.yml"),
        "build-local-artifacts"
    )
    .contains("- custom-release-gates"));
    assert!(read_repo_file("scripts/release-check.sh").contains("check-v2-readiness.py"));
    let result = std::process::Command::new("python3")
        .arg("scripts/test_check_v2_readiness.py")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Python 3.11+ is required for release gate tests");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn quick_ci_always_reports_and_runs_the_browser_free_test_set_once() {
    let quick = read_repo_file(".github/workflows/quick-ci.yml");
    let triggers = quick.split("permissions:").next().unwrap();
    assert!(triggers.contains("pull_request:") && triggers.contains("push:"));
    assert!(!triggers.contains("paths-ignore:") && !triggers.contains("paths:"));
    assert!(quick.contains("name: Quick checks"));
    assert!(quick.contains("cancel-in-progress: true"));
    assert!(quick.contains("contents: read"));
    let job = workflow_job_body(&quick, "quick");
    assert_eq!(job_condition(job), None);
    assert!(job.contains("timeout-minutes:"));
    assert!(job.contains("cargo fmt --all -- --check"));
    assert!(job.contains("cargo clippy --locked --all-targets --no-default-features"));
    assert_eq!(job.matches("cargo test ").count(), 1);
    assert!(job.contains("cargo test --locked --no-default-features --"));
    for expensive in [
        "cargo install",
        "setup-chrome@",
        "--features pdf",
        "--ignored",
    ] {
        assert!(!job.contains(expensive), "quick CI contains {expensive}");
    }
    assert!(job.contains("bash scripts/quick-ci-scope.sh"));
    assert!(job.contains("python3 scripts/test_quick_ci_scope.py"));
    // Lint and unit tests of the embedded JavaScript run inside this job (#941).
    assert!(job.contains("bash scripts/check-js.sh"));
}

#[test]
fn full_qa_only_runs_on_call_or_dispatch_and_cannot_publish() {
    let full = read_repo_file(".github/workflows/ci.yml");
    let triggers = full.split("permissions:").next().unwrap();
    assert!(triggers.contains("workflow_call:") && triggers.contains("workflow_dispatch:"));
    assert!(!triggers.contains("  push:") && !triggers.contains("  pull_request:"));
    assert!(full.contains("contents: read"));
    assert!(full.contains("group: full-qa-${{ github.run_id }}-${{ github.run_attempt }}"));
    assert!(full.contains("cancel-in-progress: false"));
    let executable = full
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    for publishing in ["contents: write", "action-gh-release@", "cargo publish"] {
        assert!(
            !executable.contains(publishing),
            "manual QA can publish: {publishing}"
        );
    }
    let all_features = workflow_job_body(&full, "check-all-features");
    assert!(all_features.contains("cargo test --features pdf,experimental --"));
    assert!(workflow_job_body(&full, "dependency-audit").contains("cargo audit"));
    assert!(workflow_job_body(&full, "pdf-smoke").contains("--features pdf_test"));
    for job in [
        "check",
        "check-all-features",
        "pdf-smoke",
        "docs-rs",
        "format",
        "unused-deps",
        "dependency-audit",
        "integration-mocked",
        "browser-smoke",
        "detection-corpus",
        "mutation-coverage",
        "mutation-check",
    ] {
        assert!(
            workflow_job_body(&full, job).contains("timeout-minutes:"),
            "{job}"
        );
    }
    // Dispatch does not trigger release.yml, even when its selected ref is a
    // tag; neither does a pull request (pr-run-mode = "skip").
    let release = read_repo_file(".github/workflows/release.yml");
    let release_triggers = release
        .split("\njobs:")
        .next()
        .unwrap()
        .split("\non:")
        .nth(1)
        .unwrap();
    assert!(release_triggers.contains("tags:"));
    assert!(!release_triggers.contains("workflow_dispatch:"));
    assert!(!release_triggers.contains("pull_request:"));
}
