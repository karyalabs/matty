#!/usr/bin/env python3
"""Tests scripts/ci/pick-mac.py. Run: python3 -B scripts/ci/test_pick_mac.py"""
from datetime import datetime, timezone
import pathlib
import runpy
import unittest

SCRIPT = runpy.run_path(str(pathlib.Path(__file__).with_name("pick-mac.py")))
NOW = datetime(2027, 1, 1, 3, 0, tzinfo=timezone.utc)


def github(jobs, left=900, asked=None):
    """Answers like GitHub, with every job in one run of matty that is both queued and running."""
    def ask(path):
        if asked is not None:
            asked.append(path)
        if path == "rate_limit":
            return {"resources": {"core": {"remaining": left}}}
        if "/jobs" in path:
            return {"jobs": [{"status": status, "labels": [label], "created_at": f"2027-01-01T02:{minute:02}:00Z"}
                             for status, label, minute in jobs]}
        return {"workflow_runs": [{"id": 1}]} if "karyalabs/matty/" in path else {}
    return ask


class PickMac(unittest.TestCase):
    def pick(self, *jobs):
        return SCRIPT["pick"](SCRIPT["look"](NOW, github(jobs)))

    RUNS, WAITS = ("in_progress", "karya-ci-macos", 57), ("queued", "karya-ci-macos", 58)

    def test_ours_when_it_is_free_or_soon_will_be(self):
        self.assertEqual(self.pick(), "ours")
        self.assertEqual(self.pick(self.RUNS), "ours")
        self.assertEqual(self.pick(self.RUNS, self.RUNS), "ours")

    def test_github_when_many_wait_for_ours(self):
        self.assertEqual(self.pick(*[self.RUNS] * 2, *[self.WAITS] * 2), "ours")
        self.assertEqual(self.pick(*[self.RUNS] * 2, *[self.WAITS] * 5), "github")

    def test_github_when_one_of_ours_is_away(self):
        self.assertEqual(self.pick(self.RUNS, *[self.WAITS] * 3), "github")
        self.assertEqual(self.pick(("queued", "karya-ci-macos", 54)), "github")

    def test_ours_when_githubs_are_all_taken_too(self):
        many = [self.RUNS] * 2 + [self.WAITS] * 5
        githubs = ("in_progress", "macos-15", 50)
        self.assertEqual(self.pick(*many, *[githubs] * 4), "github")
        self.assertEqual(self.pick(*many, *[githubs] * 5), "ours")

    def test_asks_nothing_when_few_answers_are_left(self):
        asked = []
        jobs = [self.RUNS, self.RUNS, self.WAITS, self.WAITS]
        self.assertEqual(SCRIPT["pick"](SCRIPT["look"](NOW, github(jobs, 399, asked))), "ours")
        self.assertEqual(asked, ["rate_limit"])

    def test_ours_when_github_does_not_answer(self):
        self.assertEqual(SCRIPT["pick"](SCRIPT["look"](NOW, lambda path: {})), "ours")


if __name__ == "__main__":
    unittest.main()
