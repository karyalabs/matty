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


if __name__ == "__main__":
    unittest.main()
