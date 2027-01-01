#!/usr/bin/env python3
"""Tests scripts/ci/touches-desktop.py on this repository. Run:
python3 -B scripts/ci/test_touches_desktop.py"""
from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
from pathlib import Path
import os
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
loader = SourceFileLoader("touches_desktop", str(ROOT / "scripts/ci/touches-desktop.py"))
script = module_from_spec(spec_from_loader(loader.name, loader))
loader.exec_module(script)
# A path that climbs out of a crate: "../../docs/x.md" in any spelling.
OUTSIDE = re.compile(r'"(/?(?:[\w.-]+/)*\.\./[^"\n]*)"')
# One given from the top of the repository, as in root.join("docs/x.md") or
# format!("{root}/docs/x.md").
FROM_ROOT = re.compile(r'"(?:\{\w*\}/)?((?:apps|site|server-plugin|push-relay|scripts|docs|\.agents|\.claude)(?:/[^"\n]*)?|[\w-]+\.md)"')


class TouchesDesktop(unittest.TestCase):
    def test_places_nothing_reads(self):
        self.assertFalse(script.touches([
            "apps/mobile/lib/main.dart", "site/index.html", "docs/CI.md", "README.md",
            "CHANGELOG.md", "server-plugin/main.go", "scripts/design-doc/phone.py"]))

    def test_one_other_file_is_enough(self):
        for file in ["crates/matty-app/src/a.rs", "crates/matty-mobile/src/api/a.rs", "Cargo.lock",
                     "rust-toolchain.toml", "patches/gpui/01.patch", ".github/workflows/check.yml",
                     "scripts/prepare-gpui.py", "scripts/ci/test-programs", "packaging/macos/a.icon",
                     "crates/matty-app/README.md", "docs/accessibility/contrast.md",
                     "docs/markdown-deviations.md", "something-new/a.txt", "sitemap/a", "docs"]:
            self.assertTrue(script.touches(["site/index.html", file]), file)

    def test_no_files_is_not_nothing_to_check(self):
        self.assertTrue(script.touches([]))

    def test_every_file_a_crate_reads_outside_it_counts(self):
        found = set()
        for file in [*ROOT.glob("crates/**/*.rs"), *ROOT.glob("crates/*/Cargo.toml"), ROOT / "Cargo.toml"]:
            crate = ROOT.joinpath(*file.relative_to(ROOT).parts[:2]) if file.suffix == ".rs" else file.parent
            for path in OUTSIDE.findall(file.read_text()):
                # Beside the file for include_str!, from the crate for CARGO_MANIFEST_DIR.
                for base in (file.parent, crate):
                    read = Path(os.path.normpath(base / path.lstrip("/")))
                    if read.is_relative_to(ROOT) and read.exists():
                        found.add(str(read.relative_to(ROOT)))
            for path in FROM_ROOT.findall(file.read_text()):
                # A crate's own README.md, or a file by that name in a test.
                if path != "README.md" and (ROOT / path).exists():
                    found.add(path)
        self.assertIn("docs/markdown-deviations.md", found)
        self.assertIn("docs/accessibility/contrast.md", found)
        # Whoever names a folder can read all that is in it.
        found |= {f"{path}/any" for path in found if (ROOT / path).is_dir() and path != "."}
        self.assertEqual([file for file in sorted(found) if not script.touches([file])], [])


if __name__ == "__main__":
    unittest.main()
