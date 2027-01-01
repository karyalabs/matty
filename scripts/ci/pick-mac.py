#!/usr/bin/env python3
"""Says which Mac a pull request's job should run on: "ours" or "github",
whichever should be done first.

Ours is the quicker one, but there is one machine for matty and gpuicn, which
takes two jobs at a time and can be away for a while. GitHub gives us five Macs.

    GH_TOKEN=... scripts/ci/pick-mac.py

What cannot be asked counts as nobody waiting."""
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import json
import subprocess
import sys

OURS = "karya-ci-macos"
GITHUBS = "macos-15"
# Minutes of matty's macos job, and how many run at a time.
WORK = {OURS: 4, GITHUBS: 12}
PLACES = {OURS: 2, GITHUBS: 5}
# When a job has waited this many minutes for ours, ours may be away, which so
# far took it ten more.
AWAY_AFTER, AWAY = 5, 10


def ask(path):
    done = subprocess.run(["gh", "api", path], capture_output=True, text=True)
    if done.returncode:
        print(f"::warning::GitHub did not answer {path}: {done.stderr.strip()}", file=sys.stderr)
        return {}
    return json.loads(done.stdout)


def waits(now, ask=ask):
    """How many minutes each waiting job has waited, for each kind of Mac."""
    # A run counts as queued while one of its jobs is.
    runs = [f"repos/{repository}/actions/runs/{run['id']}/jobs?per_page=100"
            for repository in ("karyalabs/matty", "karyalabs/gpuicn")
            for run in ask(f"repos/{repository}/actions/runs?status=queued&per_page=30").get("workflow_runs", [])]
    with ThreadPoolExecutor(8) as pool:
        jobs = [job for answer in pool.map(ask, runs) for job in answer.get("jobs", [])]
    return {mac: [(now - datetime.fromisoformat(job["created_at"].replace("Z", "+00:00"))).total_seconds() / 60
                  for job in jobs if job["status"] == "queued" and mac in job["labels"]]
            for mac in WORK}


def minutes(mac, waited):
    """How long a new job would take from now on."""
    away = AWAY if mac == OURS and max(waited, default=0) >= AWAY_AFTER else 0
    return away + len(waited) * WORK[mac] / PLACES[mac] + WORK[mac]


def pick(waiting):
    return "github" if minutes(GITHUBS, waiting[GITHUBS]) < minutes(OURS, waiting[OURS]) else "ours"


if __name__ == "__main__":
    waiting = waits(datetime.now(timezone.utc))
    for mac, waited in waiting.items():
        print(f"{mac}: {len(waited)} wait, for up to {max(waited, default=0):.0f} minutes; "
              f"a new job would take about {minutes(mac, waited):.0f}", file=sys.stderr)
    print(pick(waiting))
