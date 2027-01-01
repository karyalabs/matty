#!/usr/bin/env python3
"""Tests scripts/ci/pick-mac.py. Run: python3 -B scripts/ci/test_pick_mac.py"""
from datetime import datetime, timezone
import pathlib
import runpy
import unittest

SCRIPT = runpy.run_path(str(pathlib.Path(__file__).with_name("pick-mac.py")))
NOW = datetime(2027, 1, 1, 3, 0, tzinfo=timezone.utc)


def github(jobs):
    """Answers like GitHub, with every job in one queued run of matty."""
    def ask(path):
        if "/jobs" in path:
            return {"jobs": [{"status": status, "labels": [label], "created_at": f"2027-01-01T02:{minute:02}:00Z"}
                             for status, label, minute in jobs]}
        return {"workflow_runs": [{"id": 1}]} if "karyalabs/matty/" in path else {}
    return ask


class PickMac(unittest.TestCase):
    def pick(self, *jobs):
        return SCRIPT["pick"](SCRIPT["waits"](NOW, github(jobs)))

    def test_ours_when_few_wait_and_not_for_long(self):
        self.assertEqual(self.pick(), "ours")
        self.assertEqual(self.pick(*[("queued", "karya-ci-macos", 57)] * 3), "ours")

    def test_github_when_many_wait_for_ours(self):
        self.assertEqual(self.pick(*[("queued", "karya-ci-macos", 59)] * 5), "github")

    def test_github_when_ours_does_not_come(self):
        self.assertEqual(self.pick(("queued", "karya-ci-macos", 54)), "github")

    def test_ours_when_even_more_wait_for_github(self):
        many = [("queued", "karya-ci-macos", 50)] * 4
        self.assertEqual(self.pick(*many), "github")
        self.assertEqual(self.pick(*many, *[("queued", "macos-15", 50)] * 5), "ours")

    def test_only_waiting_jobs_count(self):
        self.assertEqual(self.pick(*[("in_progress", "karya-ci-macos", 10)] * 9), "ours")

    def test_ours_when_github_does_not_answer(self):
        self.assertEqual(SCRIPT["pick"](SCRIPT["waits"](NOW, lambda path: {})), "ours")


if __name__ == "__main__":
    unittest.main()
