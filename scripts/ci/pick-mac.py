#!/usr/bin/env python3
"""Says which Mac a pull request's job should run on: "ours" or "github".

Ours is the quicker one, but there is one machine for matty and gpuicn, which
takes two jobs at a time and can be away. So it is GitHub's turn when three jobs
wait for ours already, or when one has waited for five minutes.

    GH_TOKEN=... scripts/ci/pick-mac.py

What cannot be asked counts as nobody waiting."""
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import json
import subprocess
import sys

OURS = "karya-ci-macos"
MOST = 3
LONGEST = 5 * 60


def ask(path):
    done = subprocess.run(["gh", "api", path], capture_output=True, text=True)
    if done.returncode:
        print(f"::warning::GitHub did not answer {path}: {done.stderr.strip()}", file=sys.stderr)
        return {}
    return json.loads(done.stdout)


def waits(now, ask=ask):
    """How many seconds each job that wants our Mac has waited."""
    # A run counts as queued while one of its jobs is.
    runs = [f"repos/{repository}/actions/runs/{run['id']}/jobs?per_page=100"
            for repository in ("karyalabs/matty", "karyalabs/gpuicn")
            for run in ask(f"repos/{repository}/actions/runs?status=queued&per_page=30").get("workflow_runs", [])]
    with ThreadPoolExecutor(8) as pool:
        jobs = [job for answer in pool.map(ask, runs) for job in answer.get("jobs", [])]
    return [(now - datetime.fromisoformat(job["created_at"].replace("Z", "+00:00"))).total_seconds()
            for job in jobs if job["status"] == "queued" and OURS in job["labels"]]


def pick(seconds):
    return "github" if len(seconds) >= MOST or max(seconds, default=0) >= LONGEST else "ours"


if __name__ == "__main__":
    seconds = waits(datetime.now(timezone.utc))
    print(f"Jobs that wait for our Mac: {len(seconds)}, for up to {max(seconds, default=0) / 60:.0f} minutes",
          file=sys.stderr)
    print(pick(seconds))
