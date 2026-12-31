"""Tests which crates security-notices.py looks up, without the network.
Run: python3 -B scripts/ci/test_security_notices.py"""
import importlib.util
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("notices", Path(__file__).with_name("security-notices.py"))
notices = importlib.util.module_from_spec(spec)
spec.loader.exec_module(notices)


class SourceTests(unittest.TestCase):
    def test_every_copied_crate_is_looked_up(self):
        own = notices.own_crates(ROOT)
        with tempfile.TemporaryDirectory() as folder:
            copy, _ = notices.with_sources(ROOT / "Cargo.lock", own, folder)
            packages = tomllib.loads(copy.read_text())["package"]
        looked_up = {package["name"] for package in packages if "source" in package}
        self.assertEqual({package["name"] for package in packages} - looked_up, own)
        # A patched crate, and one that comes with Karya PDF and reads PDFs
        # out of messages.
        self.assertLessEqual({"syntect", "hayro-syntax"}, looked_up)

    def test_a_flaw_our_patch_fixes(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            (folder / "patches/copied").mkdir(parents=True)
            (folder / "patches/copied/01.patch").write_text("Fixes: RUSTSEC-2026-0001\n\ndiff\n")
            lockfile = folder / "Cargo.lock"
            lockfile.write_text('[[package]]\nname = "copied"\nversion = "1.0.0"\n')
            _, fixed = notices.with_sources(lockfile, set(), folder)
        self.assertEqual(fixed, {("copied", "1.0.0", "RUSTSEC-2026-0001")})


class ActionTests(unittest.TestCase):
    def test_a_moving_tag_is_the_release_it_points_at(self):
        listed = (
            "aaa\trefs/tags/v4\nbbb\trefs/tags/v4^{}\nbbb\trefs/tags/v4.10.0\n"
            "ccc\trefs/tags/v4.9.0\nddd\trefs/heads/main\n"
        )
        self.assertEqual(notices.release_of("v4", listed), "4.10.0")
        self.assertEqual(notices.release_of("ccc", listed), "4.9.0")
        self.assertIsNone(notices.release_of("main", listed))
        self.assertEqual(notices.release_of("v20", "eee\trefs/tags/v20\n"), "20")

    def test_only_releases_with_the_flaw(self):
        events = [{"introduced": "4.0.0"}, {"fixed": "4.1.3"}]
        commits = {"type": "GIT", "events": [{"introduced": "0"}, {"fixed": "7245906f"}]}
        ranges = [commits, {"type": "ECOSYSTEM", "events": events}]
        flaw = {"affected": [{"package": {"name": "A/b"}, "ranges": ranges}]}
        affected = [v for v in ("3.9.0", "4.0.0", "4.1.2", "4.1.3", "4.10.0", None) if notices.affects(flaw, "a/b", v)]
        self.assertEqual(affected, ["4.0.0", "4.1.2", None])

    def test_every_way_to_name_an_action(self):
        text = """
      - uses: actions/cache/restore@v4
      - name: Key
        uses: "a/b@0123abc" # v1
      -   uses: c/d@v2
      - { uses: e/f@v3 }
      - "uses": g/h@v4
      - uses: ./.github/actions/own
      # uses: not/this@v1
        """
        self.assertEqual(notices.USES.findall(text), [
            ("actions/cache", "v4"), ("a/b", "0123abc"), ("c/d", "v2"), ("e/f", "v3"), ("g/h", "v4"),
        ])


if __name__ == "__main__":
    unittest.main()
