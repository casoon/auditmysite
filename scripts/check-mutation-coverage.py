#!/usr/bin/env python3
"""Tell the tag run whether a pre-tag full QA dispatch already proved this code.

The release process dispatches the full QA (`ci.yml`) on the candidate before
the tag, so the tag run would repeat the same jobs on the same code. This script
finds a successful `ci.yml` dispatch whose commit differs from the tagged one
only in files no job reads (CHANGELOG, README, CLAUDE.md). Two questions, one
per caller:

* default (`ci.yml`, job `mutation-coverage`): did that dispatch pass every
  detector mutation shard? Then the tag run skips the shards.
* `--full` (`release.yml`, job `qa-proof`): did that dispatch pass every job,
  docs.rs sandbox parity included, within the last `--max-age-hours`? Then the
  tag run skips the whole `quality-gates` call and that dispatch is the gate.

It writes `covered=true` to `$GITHUB_OUTPUT` then, plus `run_url`; in every
other case, and on every error, `covered=false`, and the tag run runs the jobs
itself. It never blocks a release: a missing or unreadable QA only costs time.
"""

import argparse
from datetime import datetime, timedelta, timezone
import json
import os
import re
import subprocess
import sys
from urllib.request import Request, urlopen

# Files that may differ between the QA'd commit and the tag. Everything else
# (sources, tests, fixtures, Cargo files, scripts, workflows) invalidates the QA.
# Because `.github/workflows/ci.yml` is not in this list, the dispatch ran
# exactly the job set the tagged ci.yml defines.
ALLOWED_CHANGES = ("CHANGELOG.md", "README.md", "CLAUDE.md")
MUTATION_JOB = re.compile(r"Detector mutation check (\d+)/(\d+)$")
# Jobs of ci.yml that only run on a tag and are therefore skipped in a dispatch.
TAG_ONLY_JOBS = ("Detector mutation coverage",)


def complete_and_green(jobs):
    """True when the run's mutation jobs cover shards 1..N exactly once and all succeeded."""
    found = {}
    for job in jobs:
        match = MUTATION_JOB.search(job.get("name", ""))
        if not match:
            continue
        k, n = int(match.group(1)), int(match.group(2))
        if job.get("conclusion") != "success" or found.setdefault(n, {}).get(k):
            return False
        found[n][k] = True
    return len(found) == 1 and all(
        set(shards) == set(range(1, n + 1)) for n, shards in found.items()
    )


def every_job_green(jobs):
    """True when every job of the run succeeded, the tag-only ones aside, and the
    mutation shards are complete. A job that failed under `continue-on-error`
    (docs.rs sandbox parity) still has the conclusion `failure` and is no proof."""
    for job in jobs:
        if job.get("name", "").endswith(TAG_ONLY_JOBS):
            continue
        if job.get("conclusion") != "success":
            return False
    return complete_and_green(jobs)


def recent(run, max_age, now=None):
    created = datetime.fromisoformat(run["created_at"].replace("Z", "+00:00"))
    return (now or datetime.now(timezone.utc)) - created <= max_age


def only_allowed(paths):
    return all(path in ALLOWED_CHANGES for path in paths)


def api(path):
    headers = {"Accept": "application/vnd.github+json", "User-Agent": "auditmysite-release-check"}
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    if token:
        headers["Authorization"] = f"Bearer {token}"
    with urlopen(Request(f"https://api.github.com/{path}", headers=headers), timeout=20) as response:
        return json.load(response)


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def changed_files(qa_sha):
    git("fetch", "--no-tags", "--depth=1", "origin", qa_sha)
    return git("diff", "--name-only", qa_sha, "HEAD").split()


def find_covering_run(repo, workflow, limit, accept, max_age=None):
    runs = api(
        f"repos/{repo}/actions/workflows/{workflow}/runs"
        f"?event=workflow_dispatch&status=success&per_page={limit}"
    )["workflow_runs"]
    for run in runs:
        if max_age is not None and not recent(run, max_age):
            print(f"run {run['id']} ({run['head_sha'][:9]}): older than {max_age}")
            continue
        try:
            jobs = api(f"repos/{repo}/actions/runs/{run['id']}/jobs?per_page=100")["jobs"]
            if not accept(jobs):
                continue
            changed = changed_files(run["head_sha"])
        except Exception as error:  # an unreadable run is simply not evidence
            print(f"run {run.get('id')}: skipped ({error})")
            continue
        if only_allowed(changed):
            return run, changed
        print(f"run {run['id']} ({run['head_sha'][:9]}): code differs from the tag: "
              + ", ".join(changed[:5]) + (" …" if len(changed) > 5 else ""))
    return None, []


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY"))
    parser.add_argument("--workflow", default="ci.yml")
    parser.add_argument("--limit", type=int, default=20)
    parser.add_argument("--full", action="store_true",
                        help="require every job of the dispatch green, not only the mutation shards")
    parser.add_argument("--max-age-hours", type=int, default=72,
                        help="with --full: the dispatch must have started within this many hours")
    args = parser.parse_args()

    if args.full:
        accept, max_age = every_job_green, timedelta(hours=args.max_age_hours)
        what, fallback = "every job", "the full quality gates run in this tag run"
    else:
        accept, max_age = complete_and_green, None
        what, fallback = "every mutation shard", "the mutation shards run in this tag run"

    covered, run_url = False, ""
    try:
        run, changed = find_covering_run(args.repo, args.workflow, args.limit, accept, max_age)
        if run:
            covered, run_url = True, run.get("html_url", "")
            message = (f"covered: run {run['id']} on {run['head_sha'][:9]} passed {what}; "
                       f"changes since: {', '.join(changed) or 'none'}. {run_url}")
        else:
            message = f"not covered: no successful QA dispatch with {what} green on this code; {fallback}"
    except Exception as error:
        message = f"not covered: {error}; {fallback}"
    print(message)

    output = os.environ.get("GITHUB_OUTPUT")
    if output:
        with open(output, "a") as handle:
            handle.write(f"covered={'true' if covered else 'false'}\nrun_url={run_url}\n")
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a") as handle:
            handle.write(message + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
