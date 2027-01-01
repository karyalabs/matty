#!/usr/bin/env python3
"""Fails when a Rust file in crates/ belongs to no program or library.

Cargo says nothing about a file that no `mod` names. Its tests never run, its
code is never compiled, and every check stays green. That happens with a new
file in tests/suite, or when git joins two changes to one list of modules."""

import pathlib
import re
import sys

ROOT = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).parent.parent)
# Cargo finds these by itself.
ROOTS = ("lib.rs", "main.rs", "build.rs")
ROOT_FOLDERS = ("bin", "examples", "benches", "tests")
MOD = re.compile(r'^\s*(?:#\[path\s*=\s*"([^"]+)"\]\s*)?(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;', re.M)
INCLUDE = re.compile(r'include!\(\s*"([^"]+\.rs)"')


def cargo_finds(path):
    return path.name in ROOTS or path.parent.name in ROOT_FOLDERS


files = sorted(p.resolve() for p in (ROOT / "crates").glob("**/*.rs") if "target" not in p.parts)
named = set()
for path in files:
    text = path.read_text()
    owns_folder = path.name == "mod.rs" or cargo_finds(path)
    folder = path.parent if owns_folder else path.with_suffix("")
    for at, name in MOD.findall(text):
        # A #[path] starts from the file's own folder.
        found = [path.parent / at] if at else [folder / f"{name}.rs", folder / name / "mod.rs"]
        named.update(f.resolve() for f in found)
    named.update((path.parent / at).resolve() for at in INCLUDE.findall(text))

orphans = [p for p in files if p not in named and not cargo_finds(p)]
for path in orphans:
    print(f"::error::{path.relative_to(ROOT.resolve())} is never compiled: no `mod` names it")
if not files:
    sys.exit("No Rust files found: is this the right folder?")
sys.exit(1 if orphans else print(f"ok: all {len(files)} Rust files are compiled"))
