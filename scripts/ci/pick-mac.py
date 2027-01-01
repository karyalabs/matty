#!/usr/bin/env python3
"""Says which Mac a pull request's job should run on: "ours" or "github",
whichever should be done first.

Ours is the quicker one, but there is one machine for matty and gpuicn, which
takes two jobs at a time and can be away for a while. GitHub gives us five Macs.

    GH_TOKEN=... scripts/ci/pick-mac.py

What cannot be asked counts as nobody waiting and nothing running."""
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import json
import subprocess
import sys

OURS = "karya-ci-macos"
GITHUBS = "macos-15"
# Minutes of matty's macos job, and how many run at a time.
WORK = {OURS: 4.5, GITHUBS: 9}
PLACES = {OURS: 2, GITHUBS: 5}
# When a job has waited this many minutes for ours, ours may be away, which so
# far took it ten more.
AWAY_AFTER, AWAY = 5, 10
# GitHub answers a repository's workflows 1,000 times an hour. This asks once for
# each run there is, and leaves so many to those that report a failure.
LEAVE = 400


def ask(path):
    done = subprocess.run(["gh", "api", path], capture_output=True, text=True)
    if done.returncode:
        print(f"::warning::GitHub did not answer {path}: {done.stderr.strip()}", file=sys.stderr)
        return {}
    return json.loads(done.stdout)


def look(now, ask=ask):
    """For each kind of Mac: how many minutes each waiting job has waited, and
    how many jobs run."""
    left = ask("rate_limit").get("resources", {}).get("core", {}).get("remaining", 0)
    if left < LEAVE:
        print(f"GitHub answers only {left} more times this hour, so nothing is asked", file=sys.stderr)
        return {mac: ([], 0) for mac in WORK}
    runs = {f"repos/{repository}/actions/runs/{run['id']}/jobs?per_page=100"
            for repository in ("karyalabs/matty", "karyalabs/gpuicn")
            for status in ("queued", "in_progress")
            for run in ask(f"repos/{repository}/actions/runs?status={status}&per_page=30").get("workflow_runs", [])}
    with ThreadPoolExecutor(8) as pool:
        jobs = [job for answer in pool.map(ask, sorted(runs)) for job in answer.get("jobs", [])]

    def of(mac, status):
        return [job for job in jobs if mac in job["labels"] and job["status"] == status]
    return {mac: ([(now - datetime.fromisoformat(job["created_at"].replace("Z", "+00:00"))).total_seconds() / 60
                   for job in of(mac, "queued")], len(of(mac, "in_progress")))
            for mac in WORK}


def minutes(mac, waited, running):
    """How long a new job would take from now on."""
    places = PLACES[mac]
    if running < places and not waited:
        return WORK[mac]
    if mac == OURS:
        # Jobs wait beside a free place when one of our two runners is away.
        places = max(1, min(running, places))
    away = AWAY if mac == OURS and max(waited, default=0) >= AWAY_AFTER else 0
    # What runs is half done, on average.
    return away + (len(waited) + running / 2) * WORK[mac] / places + WORK[mac]


def pick(seen):
    return "github" if minutes(GITHUBS, *seen[GITHUBS]) < minutes(OURS, *seen[OURS]) else "ours"


if __name__ == "__main__":
    seen = look(datetime.now(timezone.utc))
    for mac, (waited, running) in seen.items():
        print(f"{mac}: {running} run, {len(waited)} wait, for up to {max(waited, default=0):.0f} minutes; "
              f"a new job would take about {minutes(mac, waited, running):.0f}", file=sys.stderr)
    print(pick(seen))
