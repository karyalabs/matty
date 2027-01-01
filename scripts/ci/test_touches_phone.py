#!/usr/bin/env python3
"""Tests scripts/ci/touches-phone.py on this repository. Run:
python3 -B scripts/ci/test_touches_phone.py"""

import json
import pathlib
import re
import runpy
import subprocess
import unittest

HERE = pathlib.Path(__file__).parent
SCRIPT = runpy.run_path(str(HERE / "touches-phone.py"))


class TouchesPhone(unittest.TestCase):
    def test_finds_the_crates_cargo_finds(self):
        """Cargo's own answer, so an odd way to write a dependency shows."""
        out = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--locked", "--no-deps"],
            cwd=HERE, check=True, capture_output=True, text=True,
        ).stdout
        packages = {p["name"]: p for p in json.loads(out)["packages"]}
        found, todo = set(), ["matty-mobile"]
        while todo:
            name = todo.pop()
            if name in found or name not in packages:
                continue
            found.add(name)
            todo += [
                d["name"] for d in packages[name]["dependencies"]
                if d["kind"] != "dev" or name == "matty-mobile"
            ]
        self.assertEqual(SCRIPT["crates"](), found)
        self.assertLessEqual({"matty-model", "matty-sync", "matty-api"}, found)

    def test_everything_named_exists(self):
        for start in SCRIPT["ALSO"]:
            self.assertTrue((SCRIPT["ROOT"] / start).exists(), start)

    def test_says_what_reaches_the_app(self):
        touches = SCRIPT["touches"]
        for file in (
            "crates/matty-model/src/links.rs", "crates/matty-sync/src/load.rs",
            "apps/mobile/lib/main.dart", "scripts/mobile-sizes.py", "Cargo.lock",
        ):
            self.assertTrue(touches(["docs/CI.md", file]), file)
        for file in ("crates/matty-app/src/channel.rs", "site/build.mjs", "README.md", ""):
            self.assertFalse(touches([file]), file)

    def test_says_what_changes_the_android_libraries(self):
        touches = SCRIPT["touches_libraries"]
        for file in (
            "apps/mobile/pubspec.yaml", "apps/mobile/pubspec.lock", "scripts/mobile",
            ".github/actions/flutter/action.yml", "apps/mobile/pubspec_overrides.yaml",
            "Cargo.lock",
        ):
            self.assertTrue(touches(["docs/CI.md", file]), file)
            self.assertTrue(SCRIPT["touches"]([file]), file)
        for file in ("apps/mobile/lib/main.dart", "crates/matty-sync/src/load.rs", ""):
            self.assertFalse(touches([file]), file)
        # Every Gradle file and every list of plugins, also one added later.
        files = subprocess.run(
            ["git", "ls-files"], cwd=SCRIPT["ROOT"], check=True, capture_output=True, text=True,
        ).stdout.split("\n")
        for file in files:
            if re.search(r"gradle|(^|/)pubspec", file, re.I):
                self.assertTrue(touches([file]), file)

    def test_a_merge_runs_them_for_the_same_files(self):
        text = (SCRIPT["ROOT"] / ".github/workflows/mobile.yml").read_text()
        block = re.search(r"    paths:\n((?:      - '.*'\n)+)", text).group(1)
        paths = re.findall(r"'(.*)'", block)
        for start in (*SCRIPT["ALSO"], *(f"crates/{name}/" for name in SCRIPT["crates"]())):
            runs = False
            for path in paths:
                name = path.lstrip("!").rstrip("*")
                if start.startswith(name):
                    # The last one that fits decides.
                    runs = not path.startswith("!")
            self.assertTrue(runs, f"mobile.yml does not run for {start}")


if __name__ == "__main__":
    unittest.main()
