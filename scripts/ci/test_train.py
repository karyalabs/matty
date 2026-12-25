"""Offline release boundary tests. No credentials, network or real refs."""
import json
import os
import re
import tomllib
import unittest
from pathlib import Path
from unittest.mock import patch

import train
import train_files

ROOT = Path(__file__).resolve().parents[2]


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        self.plan = dict(base="m", upstream="g", matty="1.0.0-rc.3", gpuicn="0.15.2",
                         notes="Release notes", date="2026-12-16")
        self.merged = {}
        self.published = set()
        self.pending = []
        for name in ("gpuicn", "matty", "pin"):
            self.enterContext(patch.object(train.train_files, name, return_value={}))
        self.enterContext(patch.object(train, "stage", self.stage))
        self.enterContext(patch.object(train, "published", lambda r, v, s: s in self.published))
        self.request = self.enterContext(patch.object(train, "request", side_effect=AssertionError))
        self.enterContext(patch.object(train, "crate_checksum", return_value="a" * 64))

    def stage(self, plan, stage, repo, base, files, title):
        if stage not in self.merged:
            self.pending.append((stage, base))
        return self.merged.get(stage)

    def test_duplicate_events_never_advance_past_an_unverified_stage(self):
        for step, base in (("gpuicn", "g"), ("pin", "m"), ("matty", "pin")):
            for _ in range(2):
                self.assertFalse(train.reconcile(self.plan))
                self.assertEqual(self.pending.pop(), (step, base))
            self.merged[step] = step
            if step != "pin":
                self.assertFalse(train.reconcile(self.plan))
                self.assertEqual(self.pending, [])
                self.published.add(step)
        self.assertTrue(train.reconcile(self.plan))
        self.assertEqual(self.pending, [])

    def test_stale_or_wrong_approval_cannot_write(self):
        event = {"sender": {"id": train.OWNER}, "inputs": {"operation": "approve", "digest": "stale"}}
        with patch.dict(os.environ, GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_EVENT_PATH="offline",
                        GITHUB_RUN_ATTEMPT="1"), patch.object(train.Path, "read_text", return_value=json.dumps(event)), \
                patch.object(train, "branch", return_value=None), patch.object(train, "report"), \
                patch.object(train, "proposal", return_value=self.plan), patch.object(train, "save") as save:
            with self.assertRaisesRegex(RuntimeError, "Stale approval"):
                train.main()
            save.assert_not_called()
            self.assertEqual(self.pending, [])

    def test_matty_only_skips_library_and_pin(self):
        self.assertFalse(train.reconcile(dict(self.plan, gpuicn="")))
        self.assertEqual(self.pending, [("matty", "m")])


class FilesTests(unittest.TestCase):
    def test_a_matty_release_bumps_every_crate_of_the_workspace(self):
        def read(path):
            text = (ROOT / path).read_text()
            # The train takes its notes from the plan and wants this section empty.
            return re.sub(r"(?s)(## \[Unreleased\]\n\n).*?(?=## \[)", r"\1", text, count=1)

        files = train_files.matty(read, "999.0.0", "Notes", "2026-12-24")
        crates = {tomllib.loads(path.read_text())["package"]["name"]
                  for folder in ("crates", "spikes") for path in ROOT.glob(f"{folder}/*/Cargo.toml")}
        bumped = {package["name"] for package in tomllib.loads(files["Cargo.lock"])["package"]
                  if package["version"] == "999.0.0"}
        self.assertEqual(bumped, crates)

    def test_a_gpuicn_pin_moves_the_component_source_too(self):
        files = train_files.pin(lambda path: (ROOT / path).read_text(), "999.0.0", "a" * 64, "2026-12-24")
        config = tomllib.loads(files["crates/matty-app/gpuicn.toml"])
        self.assertIn("/gpuicn/v999.0.0/", config["registry"])


if __name__ == "__main__":
    unittest.main()
