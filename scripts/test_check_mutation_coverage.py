"""Decision logic of the tag run's QA proof (mutation shards and full QA); no network, no git."""

from datetime import datetime, timedelta, timezone
import importlib.util
from pathlib import Path
import unittest

SPEC = importlib.util.spec_from_file_location(
    "check_mutation_coverage", Path(__file__).with_name("check-mutation-coverage.py")
)
coverage = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(coverage)


def jobs(n, conclusions=None, skip=()):
    out = [{"name": "Check & Test", "conclusion": "success"}]
    for k in range(1, n + 1):
        if k not in skip:
            out.append({"name": f"Detector mutation check {k}/{n}",
                        "conclusion": (conclusions or {}).get(k, "success")})
    return out


class CompleteAndGreenTests(unittest.TestCase):
    def test_all_shards_green(self):
        self.assertTrue(coverage.complete_and_green(jobs(8)))

    def test_called_workflow_prefix_is_accepted(self):
        prefixed = [{"name": f"Quality Gates (full CI) / {j['name']}", "conclusion": j["conclusion"]}
                    for j in jobs(4)]
        self.assertTrue(coverage.complete_and_green(prefixed))

    def test_a_failed_or_skipped_shard_is_not_coverage(self):
        self.assertFalse(coverage.complete_and_green(jobs(8, {3: "failure"})))
        self.assertFalse(coverage.complete_and_green(jobs(8, {3: "skipped"})))
        self.assertFalse(coverage.complete_and_green(jobs(8, {3: "cancelled"})))

    def test_a_missing_shard_is_not_coverage(self):
        self.assertFalse(coverage.complete_and_green(jobs(8, skip=(5,))))

    def test_a_run_without_mutation_jobs_is_not_coverage(self):
        self.assertFalse(coverage.complete_and_green([{"name": "Check & Test", "conclusion": "success"}]))

    def test_mixed_shard_counts_are_not_coverage(self):
        self.assertFalse(coverage.complete_and_green(jobs(4) + jobs(8)[1:]))


def dispatch_jobs(overrides=None):
    """The jobs of a full-QA dispatch: tag-only mutation coverage skipped, the rest green."""
    out = [{"name": name, "conclusion": "success"}
           for name in ("Check & Test", "docs.rs Build (sandbox parity)",
                        "Browser Integration Tests (E2E)")]
    out.append({"name": "Detector mutation coverage", "conclusion": "skipped"})
    out += jobs(8)[1:]
    for job in out:
        job["conclusion"] = (overrides or {}).get(job["name"], job["conclusion"])
    return out


class EveryJobGreenTests(unittest.TestCase):
    def test_a_green_dispatch_is_proof(self):
        self.assertTrue(coverage.every_job_green(dispatch_jobs()))

    def test_a_failed_job_under_continue_on_error_is_not_proof(self):
        # docs.rs is continue-on-error: the run is green, the job is not.
        jobs_ = dispatch_jobs({"docs.rs Build (sandbox parity)": "failure"})
        self.assertFalse(coverage.every_job_green(jobs_))

    def test_a_skipped_or_cancelled_gate_job_is_not_proof(self):
        for conclusion in ("skipped", "cancelled", "neutral", None):
            jobs_ = dispatch_jobs({"Browser Integration Tests (E2E)": conclusion})
            self.assertFalse(coverage.every_job_green(jobs_), conclusion)

    def test_incomplete_mutation_shards_are_not_proof(self):
        self.assertFalse(coverage.every_job_green(
            [j for j in dispatch_jobs() if j["name"] != "Detector mutation check 4/8"]))
        self.assertFalse(coverage.every_job_green(
            dispatch_jobs({"Detector mutation check 4/8": "skipped"})))


class RecentTests(unittest.TestCase):
    NOW = datetime(2026, 11, 28, 21, 0, tzinfo=timezone.utc)

    def test_within_and_beyond_the_window(self):
        day = timedelta(hours=72)
        self.assertTrue(coverage.recent({"created_at": "2026-11-28T19:43:32Z"}, day, self.NOW))
        self.assertTrue(coverage.recent({"created_at": "2026-11-25T21:00:00Z"}, day, self.NOW))
        self.assertFalse(coverage.recent({"created_at": "2026-11-25T20:59:59Z"}, day, self.NOW))


class AllowedChangesTests(unittest.TestCase):
    def test_changelog_only_is_covered(self):
        self.assertTrue(coverage.only_allowed(["CHANGELOG.md"]))
        self.assertTrue(coverage.only_allowed([]))

    def test_any_code_or_manifest_change_is_not(self):
        for path in ("src/wcag/rules/x.rs", "Cargo.toml", "Cargo.lock",
                     "tests/fixtures/rule_contracts/a.toml", "scripts/mutation-check.py",
                     ".github/workflows/ci.yml", "docs/guides/development.md"):
            self.assertFalse(coverage.only_allowed(["CHANGELOG.md", path]), path)


if __name__ == "__main__":
    unittest.main()
