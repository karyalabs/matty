#!/usr/bin/env python3
"""Holds CI to scripts/ci/budgets.json: no job may get slower, and none may
check less.

    budgets.py            compare the last successful runs with the budgets
    budgets.py --tighten  also write down what got better

`seconds` is the most the middle one of a job's last runs may take, without the
time it waited for a machine. `tests` is the fewest tests its newest run may
pass, and `ignored` the most it may skip: a test program that is left out fails
nothing else. Of pull requests it is the middle one of the newest three, as a
branch may try out a job that tests less. "macos on macos-15" counts only the runs on that machine, and a job
with a matrix counts as one: the time of its slowest part, the tests of all of
them. A job of the list that no run has any more is an error too, unless it
runs `sometimes`. Raising a limit, or lowering the number of tests, is a change to
the file that a pull request has to give a reason for. Nightly runs this."""

import argparse
import datetime
import json
import os
import pathlib
import re
import statistics
import subprocess
import sys

BUDGETS = pathlib.Path(__file__).with_name("budgets.json")
REPO = os.environ.get("GITHUB_REPOSITORY", "karyalabs/matty")
RUNS = 30
ENOUGH = 5  # runs of a job, before its time says anything
COLOR = re.compile(r"\x1b\[[0-9;]*m")
RUST = re.compile(r"test result: \w+\. (\d+) passed; \d+ failed; (\d+) ignored")
# The last line of scripts/ci/test-programs, which adds up what the lines above say.
TOGETHER = re.compile(r"\d+ test programs: (\d+) tests passed, (\d+) ignored")
FLUTTER = re.compile(r"(\d+) tests? passed(?:, (\d+) skipped)?")


def gh(path, *flags):
    return subprocess.run(["gh", "api", path, *flags], check=True, capture_output=True).stdout.decode(errors="replace")


def log(job):
    path = f"repos/{REPO}/actions/jobs/{job}/logs"
    try:
        # A newer gh prints no colors without this, and an older one doesn't know it.
        return gh(path, "--allow-escape-sequences")
    except subprocess.CalledProcessError:
        return gh(path)


def jobs_of(workflow, event):
    """The jobs of each of the last successful runs, newest first."""
    runs = json.loads(gh(f"repos/{REPO}/actions/workflows/{workflow}/runs?event={event}&status=success&per_page={RUNS}"))
    return [
        json.loads(gh(f"repos/{REPO}/actions/runs/{run['id']}/jobs?per_page=100"))["jobs"]
        for run in runs["workflow_runs"]
    ]


def seconds(job):
    start, end = (datetime.datetime.fromisoformat(job[k].replace("Z", "+00:00")) for k in ("started_at", "completed_at"))
    return (end - start).total_seconds()


def parts(name, jobs):
    """The jobs of one run that the budget `name` is for, when all succeeded."""
    name, _, machine = name.partition(" on ")
    found = [
        job for job in jobs
        if (job["name"] == name or re.fullmatch(re.escape(name) + r" \(.*\)", job["name"]))
        and (not machine or machine in job["labels"])
    ]
    return found if all(job["conclusion"] == "success" for job in found) else []


def count(text):
    """The tests a log says passed and were skipped."""
    passed = ignored = 0
    for line in text.splitlines():
        line = COLOR.sub("", line)
        if found := TOGETHER.search(line):
            return int(found[1]), int(found[2])
        if found := RUST.search(line) or FLUTTER.search(line):
            passed += int(found[1])
            ignored += int(found[2] or 0)
    return passed, ignored


def compare(name, budget, done, log, newest=1):
    """What is over `budget`, and a budget that fits better. `done` are the
    parts of the job in each run where it succeeded, newest first. The tests are
    those of the middle one of the `newest`."""
    if not done:
        return ([] if budget.get("sometimes") else [f"{name}: no run has this job any more"]), budget
    wrong, better = [], dict(budget)
    if "seconds" in budget and len(done) >= ENOUGH:
        middle = round(statistics.median(max(map(seconds, run)) for run in done))
        print(f"{name}: {middle} s of {budget['seconds']} s, {len(done)} runs")
        if middle > budget["seconds"]:
            wrong.append(f"{name}: takes {middle} s, and its budget is {budget['seconds']} s")
        # Room for a busy day, or the next change would fail.
        better["seconds"] = min(budget["seconds"], round(middle * 1.3))
    if "tests" in budget:
        counts = [map(sum, zip(*(count(log(job["id"])) for job in run))) for run in done[:newest]]
        passed, ignored = map(statistics.median_low, zip(*counts))
        print(f"{name}: {passed} tests of at least {budget['tests']}, {ignored} ignored")
        if passed < budget["tests"]:
            wrong.append(f"{name}: ran {passed} tests, and at least {budget['tests']} are expected")
        if ignored > budget.get("ignored", 0):
            wrong.append(f"{name}: skipped {ignored} tests, and {budget.get('ignored', 0)} are allowed")
        better["tests"] = max(budget["tests"], int(passed * 0.99))
    return wrong, better


def main():
    args = argparse.ArgumentParser()
    args.add_argument("--tighten", action="store_true")
    args = args.parse_args()
    budgets, wrong = json.loads(BUDGETS.read_text()), []
    for key, jobs in budgets.items():
        workflow, event = key.split()
        runs = jobs_of(workflow, event)
        if not runs:
            wrong.append(f"{key}: no successful run")
            continue
        for name, budget in jobs.items():
            done = [found for run in runs if (found := parts(name, run))]
            over, jobs[name] = compare(f"{workflow} {name}", budget, done, log, 3 if event == "pull_request" else 1)
            wrong += over
    for line in wrong:
        print(f"::error::{line}")
    if args.tighten:
        rows = (
            f"  {json.dumps(key)}: {{\n"
            + ",\n".join(f"    {json.dumps(name)}: {json.dumps(budget)}" for name, budget in jobs.items())
            + "\n  }"
            for key, jobs in budgets.items()
        )
        BUDGETS.write_text("{\n" + ",\n".join(rows) + "\n}\n")
    sys.exit(bool(wrong))


if __name__ == "__main__":
    main()
