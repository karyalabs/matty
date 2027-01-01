"""Tests of scripts/ci/test-programs, with a stand-in for Cargo."""
import json
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest

SCRIPT = Path(__file__).with_name("test-programs")
PASSES = "echo 'running 2 tests'; echo 'test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out'"


class TestPrograms(unittest.TestCase):
    def run_with(self, programs, documents="true", build="true", limit=60):
        """Run the script in a workspace of these programs: name to shell code.
        On a busy machine even a program that only ends takes seconds."""
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            lines = []
            for name, code in programs.items():
                program = folder / name
                program.write_text(f"#!/bin/bash\n{code}\n")
                program.chmod(0o755)
                lines.append(json.dumps({
                    "reason": "compiler-artifact", "executable": str(program),
                    "manifest_path": str(folder / "Cargo.toml"), "profile": {"test": True},
                    "target": {"name": name, "kind": ["lib"]}}))
            (folder / "messages").write_text("\n".join(lines) + "\n")
            cargo = folder / "cargo"
            cargo.write_text(f"#!/bin/bash\nif [[ $2 == --doc ]]; then {documents}; exit; fi\n"
                             f"cat '{folder}/messages'; {build}\n")
            cargo.chmod(0o755)
            done = subprocess.run([SCRIPT, "--workspace"], capture_output=True, text=True,
                                  env=dict(os.environ, MATTY_TEST_LIMIT=str(limit), PATH=f"{folder}:{os.environ['PATH']}"))
            return done.returncode, done.stdout + done.stderr

    def test_builds_without_what_apples_python_adds(self):
        without_apples = runpy.run_path(str(SCRIPT))["without_apples"]
        variables = {"PATH": "/bin", "SDKROOT": "/sdk", "CPATH": "/a", "LIBRARY_PATH": "/b"}
        for python in ("/Applications/Xcode.app/Contents/Developer/usr/bin/python3",
                       "/Library/Developer/CommandLineTools/usr/bin/python3"):
            self.assertEqual(without_apples(variables, python), {"PATH": "/bin"})
        self.assertEqual(without_apples(variables, "/opt/homebrew/bin/python3"), variables)

    def test_passes_when_every_program_does(self):
        code, output = self.run_with({"one": PASSES, "two": PASSES})
        self.assertEqual(code, 0, output)
        self.assertIn("2 test programs: 4 tests passed, 0 ignored. 0 failures", output)

    def test_a_failed_test_is_red_and_shown_at_the_end(self):
        code, output = self.run_with({"good": PASSES, "bad": (
            "echo 'running 1 test'; echo; echo 'failures:'; echo; echo 'left is not right'; "
            "echo 'test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out'; exit 101")})
        self.assertEqual(code, 1)
        self.assertIn("left is not right", output.split("=" * 20)[1])
        self.assertIn(" bad ended with 101", output)

    def test_a_killed_program_is_red(self):
        code, output = self.run_with({"one": PASSES, "two": PASSES + "; kill -SEGV $$"})
        self.assertEqual(code, 1)
        self.assertIn("was killed by signal 11", output)

    def test_a_program_that_stops_early_without_an_error_is_red(self):
        code, output = self.run_with({"one": PASSES, "two": "echo 'running 2 tests'; exit 0"})
        self.assertEqual(code, 1)
        self.assertIn("did not say that all its tests ran", output)

    def test_a_program_that_hangs_is_red_and_shows_what_it_said(self):
        code, output = self.run_with({"one": PASSES, "two": "echo 'test waits has been running'; sleep 60"}, limit=2)
        self.assertEqual(code, 1)
        self.assertIn("two ran out of time after 2 s", output)
        self.assertIn("test waits has been running", output.split("=" * 20)[1])

    def test_a_process_that_a_test_left_behind_holds_nothing_up(self):
        self.assertEqual(self.run_with({"one": "sleep 120 & " + PASSES})[0], 0)

    def test_lines_of_a_program_started_by_a_test_do_not_count(self):
        inner = ("echo 'running 2 tests'; echo 'running 1 test'; "
                 "echo 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out'")
        self.assertEqual(self.run_with({"one": inner})[0], 1)
        end = "; echo 'test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out'"
        self.assertEqual(self.run_with({"one": inner + end})[0], 0)

    def test_failed_doc_tests_are_red(self):
        self.assertEqual(self.run_with({"one": PASSES}, documents="exit 101")[0], 1)

    def test_a_failed_build_is_red(self):
        self.assertEqual(self.run_with({"one": PASSES}, build="exit 101")[0], 101)

    def test_no_programs_is_red(self):
        self.assertEqual(self.run_with({})[0], 1)


if __name__ == "__main__":
    unittest.main()
