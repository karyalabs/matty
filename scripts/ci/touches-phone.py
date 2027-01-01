#!/usr/bin/env python3
"""Says whether a change can reach the phone app: "true" or "false".

    git diff --name-only --no-renames HEAD^1 HEAD | scripts/ci/touches-phone.py

With --libraries, whether it can change which Java libraries the Android app
has (gradle.lockfile): those come from its plugins, its Gradle files and Flutter.

The phone app is Dart over crates/matty-mobile, which is built from most of the
plain-Rust crates. Which ones is read from their Cargo.toml files, so a new
dependency needs no change here."""

import pathlib
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2]

# What the app, its bridge and its tests are built from, next to the crates.
ALSO = (
    "apps/mobile/",
    "patches/",
    "scripts/ci/touches-phone.py",
    "scripts/mobile",
    "scripts/prepare-gpui.py",
    "crates/matty-web/demo/",
    ".github/actions/flutter/",
    ".github/workflows/check.yml",
    ".github/workflows/mobile.yml",
    ".github/workflows/phone-check.yml",
    "Cargo.lock",
    "Cargo.toml",
    "rust-toolchain.toml",
)

LIBRARIES = (
    "apps/mobile/android/",
    "apps/mobile/pubspec",
    "scripts/ci/touches-phone.py",
    "scripts/mobile",
    ".github/actions/flutter/",
    ".github/workflows/check.yml",
    ".github/workflows/phone-check.yml",
    # build.gradle.kts reads the version of a library from it.
    "Cargo.lock",
)


def crates(root=ROOT, first="matty-mobile"):
    """`first` and every workspace crate it is built from, tests included."""
    found, todo = set(), [first]
    while todo:
        name = todo.pop()
        manifest = root / "crates" / name / "Cargo.toml"
        if name in found or not manifest.exists():
            continue
        found.add(name)
        data = tomllib.loads(manifest.read_text())
        for table in [data, *data.get("target", {}).values()]:
            for kind in ("dependencies", "build-dependencies", "dev-dependencies"):
                # Only the first crate's tests run here.
                if kind != "dev-dependencies" or name == first:
                    todo += table.get(kind, {})
    return found


def touches_libraries(files):
    return any(file.startswith(LIBRARIES) for file in files)


def touches(files, root=ROOT):
    starts = (*ALSO, *(f"crates/{name}/" for name in crates(root)))
    return any(file.startswith(starts) for file in files)


if __name__ == "__main__":
    files = sys.stdin.read().split("\n")
    found = touches_libraries(files) if "--libraries" in sys.argv[1:] else touches(files)
    print("true" if found else "false")
