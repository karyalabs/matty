#!/usr/bin/env python3
"""Fails when a Rust file in crates/ belongs to no program or library.

Cargo says nothing about a file that no `mod` names. Its tests never run, its
code is never compiled, and every check stays green. That happens with a new
file in tests/suite, or when git joins two changes to one list of modules."""

import pathlib
import re
import sys

ROOT = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).parent.parent)
# The files Cargo starts from, in a package's folder.
STARTS = re.compile(
    r"build\.rs|src/(lib|main)\.rs|(src/bin|tests|examples|benches)/([^/]+|[^/]+/main)\.rs"
)
# Only at the start of a line: "image/*" in a string begins none.
COMMENT = re.compile(r"^\s*(//[^\n]*|/\*.*?\*/)", re.S | re.M)
MOD = re.compile(r"\bmod\s+(?:r#)?(\w+)\s*([;{])")
PATH = re.compile(r'\bpath\s*=\s*"([^"]+\.rs)"')
INCLUDE = re.compile(r'include!\(\s*"([^"]+\.rs)"')

manifests = [p for p in (ROOT / "crates").glob("**/Cargo.toml") if "target" not in p.parts]
packages = {p.resolve().parent for p in manifests}
starts = {(p.parent / at).resolve() for p in manifests for at in PATH.findall(p.read_text())}


def cargo_finds(path):
    if path in starts:
        return True
    package = next((folder for folder in path.parents if folder in packages), None)
    return package and STARTS.fullmatch(path.relative_to(package).as_posix())


named = set()
files = sorted(p.resolve() for p in (ROOT / "crates").glob("**/*.rs") if "target" not in p.parts)
for path in files:
    text = COMMENT.sub("", path.read_text())
    owns_folder = path.name == "mod.rs" or cargo_finds(path)
    folder = path.parent if owns_folder else path.with_suffix("")
    mods = MOD.findall(text)
    # A module can be written inside another: `mod outer { mod inner; }`.
    folders = [folder, *(folder / name for name, end in mods if end == "{")]
    for name, end in mods:
        if end == ";":
            named.update((at / file).resolve() for at in folders for file in (f"{name}.rs", f"{name}/mod.rs"))
    # Both start from the file's own folder.
    named.update((path.parent / at).resolve() for at in PATH.findall(text) + INCLUDE.findall(text))

orphans = [p for p in files if p not in named and not cargo_finds(p)]
for path in orphans:
    print(f"::error::{path.relative_to(ROOT.resolve())} is never compiled: no `mod` names it")
if not files:
    sys.exit("No Rust files found: is this the right folder?")
sys.exit(1 if orphans else print(f"ok: all {len(files)} Rust files are compiled"))
