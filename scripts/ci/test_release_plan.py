#!/usr/bin/env python3
"""Tests scripts/ci/release-plan in throwaway repositories, with a stand-in
for `gh`. Run: python3 -B scripts/ci/test_release_plan.py"""

import os
import pathlib
import subprocess
import tempfile
import unittest

PLAN = pathlib.Path(__file__).with_name("release-plan")
CARGO = '[workspace.package]\nversion = "{}"\n# {}\n'


class Repo:
    """A repository whose commits each set a version, and a `gh` that says
    which tags are released."""

    def __init__(self, tmp, released=()):
        self.dir = pathlib.Path(tmp, "repo")
        self.dir.mkdir()
        self.bin = pathlib.Path(tmp, "bin")
        self.bin.mkdir()
        gh = self.bin / "gh"
        tags = " ".join(released)
        gh.write_text(
            "#!/usr/bin/env bash\n"
            f'for tag in {tags}; do [[ "$3" == "$tag" ]] && echo false && exit 0; done\n'
            "exit 1\n"
        )
        gh.chmod(0o755)
        self.git("init", "-q", "-b", "master")
        self.count = 0

    def git(self, *args):
        identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"]
        done = subprocess.run(
            ["git", *identity, *args], cwd=self.dir, check=True, capture_output=True, text=True
        )
        return done.stdout.strip()

    def commit(self, version, message="change"):
        self.count += 1
        (self.dir / "Cargo.toml").write_text(CARGO.format(version, self.count))
        self.git("add", "-A")
        self.git("commit", "-q", "-m", message)

    def plan(self, event, ref="refs/heads/master", **inputs):
        out = self.dir / "out"
        out.write_text("")
        env = {
            **os.environ,
            "PATH": f"{self.bin}{os.pathsep}{os.environ['PATH']}",
            "EVENT": event,
            "GITHUB_SHA": self.git("rev-parse", "HEAD"),
            "GITHUB_REF": ref,
            "GITHUB_OUTPUT": str(out),
            **inputs,
        }
        done = subprocess.run([str(PLAN)], cwd=self.dir, env=env, capture_output=True, text=True)
        said = dict(line.split("=", 1) for line in out.read_text().splitlines())
        return done.returncode, said, done.stdout


class ReleasePlan(unittest.TestCase):
    def repo(self, released=()):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        return Repo(tmp.name, released)

    def test_the_release_commit_publishes(self):
        repo = self.repo(released=["v1.5.0"])
        repo.commit("1.5.0")
        repo.commit("1.6.0", "Release 1.6.0")
        code, said, _ = repo.plan("push")
        self.assertEqual(code, 0)
        self.assertEqual((said["build"], said["publish"], said["tag"]), ("true", "true", "v1.6.0"))

    def test_a_later_push_releases_nothing_while_the_version_is_unreleased(self):
        repo = self.repo(released=["v1.5.0"])
        repo.commit("1.5.0")
        repo.commit("1.6.0", "Release 1.6.0")
        repo.commit("1.6.0", "Update a dependency")
        code, said, printed = repo.plan("push")
        self.assertEqual(code, 0)
        self.assertEqual((said["build"], said["publish"]), ("false", "false"))
        self.assertIn("releases nothing", printed)

    def test_a_push_after_the_release_does_nothing(self):
        repo = self.repo(released=["v1.5.0", "v1.6.0"])
        repo.commit("1.5.0")
        repo.commit("1.6.0", "Release 1.6.0")
        self.assertEqual(repo.plan("push")[1]["build"], "false")
        repo.commit("1.6.0", "Update a dependency")
        self.assertEqual(repo.plan("push")[1]["build"], "false")

    def test_a_manual_publish_is_for_the_release_commit_only(self):
        repo = self.repo(released=["v1.5.0"])
        repo.commit("1.5.0")
        repo.commit("1.6.0", "Release 1.6.0")
        code, said, _ = repo.plan("workflow_dispatch", PUBLISH="true")
        self.assertEqual((code, said["publish"]), (0, "true"))
        repo.commit("1.6.0", "Update a dependency")
        code, said, printed = repo.plan("workflow_dispatch", PUBLISH="true")
        self.assertNotEqual(code, 0)
        self.assertNotIn("publish", said)
        self.assertIn("is not the commit that set the version", printed)

    def test_a_manual_publish_needs_master_and_an_unreleased_version(self):
        repo = self.repo(released=["v1.5.0"])
        repo.commit("1.5.0")
        repo.commit("1.6.0", "Release 1.6.0")
        code, said, _ = repo.plan("workflow_dispatch", ref="refs/heads/fix", PUBLISH="true")
        self.assertNotEqual(code, 0)
        self.assertNotIn("publish", said)
        released = self.repo(released=["v1.5.0", "v1.6.0"])
        released.commit("1.5.0")
        released.commit("1.6.0", "Release 1.6.0")
        self.assertNotEqual(released.plan("workflow_dispatch", PUBLISH="true")[0], 0)

    def test_dry_runs_and_web_deploys_build_any_commit_and_publish_nothing(self):
        repo = self.repo(released=["v1.5.0"])
        repo.commit("1.5.0")
        repo.commit("1.6.0", "Release 1.6.0")
        repo.commit("1.6.0", "Update a dependency")
        for event in ("workflow_dispatch", "schedule"):
            code, said, _ = repo.plan(event)
            self.assertEqual((code, said["build"], said["publish"]), (0, "true", "false"))
        code, said, _ = repo.plan("workflow_dispatch", WEB_ONLY="true")
        self.assertEqual((said["build"], said["publish"], said["web_only"]), ("false", "false", "true"))

    def test_a_commit_without_a_readable_parent_is_no_release_commit(self):
        repo = self.repo()
        repo.commit("1.6.0", "Release 1.6.0")
        code, said, _ = repo.plan("push")
        self.assertEqual((code, said["build"], said["publish"]), (0, "false", "false"))

    def test_a_prerelease_and_a_train_plan_are_marked(self):
        repo = self.repo()
        repo.commit("1.6.0")
        repo.commit("1.7.0-beta.1", "Release\n\nTrain-Plan: abc")
        code, said, _ = repo.plan("push")
        self.assertEqual((said["publish"], said["prerelease"], said["planned"]), ("true", "true", "true"))


if __name__ == "__main__":
    unittest.main()
