#!/usr/bin/env python3
"""List the licenses of the Rust crates inside the phone app.

    python3 scripts/mobile-licenses.py           write the list
    python3 scripts/mobile-licenses.py --check   fail when a crate is missing

The app shows the list with Flutter's own (`rustLicenses` in
apps/mobile/lib/about.dart). The texts come from the crates' sources, which
Cargo has downloaded for a build. The check compares names only, so a new
version of a crate asks for nothing.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LIST = ROOT / "apps/mobile/assets/rust_licenses.json"
TARGETS = [
    "aarch64-apple-ios",
    "aarch64-linux-android",
    "armv7-linux-androideabi",
    "x86_64-linux-android",
]
MATTY = "Matty"
EMOJI = "Mattermost's emoji list"
# For crates that leave the text out: both without whose copyright it was.
APACHE = (ROOT / "crates/matty-notify/assets/sounds/LICENSE-Apache-2.0.txt").read_text()
APACHE = APACHE[APACHE.index("Apache License"):]
MIT = (ROOT / "LICENSE").read_text().split("\n\n", 2)[2]


def cargo(*arguments):
    return subprocess.check_output(["cargo", *arguments, "--locked"], cwd=ROOT, text=True)


def shipped():
    """The crates compiled into the app: name and version."""
    crates = set()
    for target in TARGETS:
        tree = cargo("tree", "-p", "matty-mobile", "--target", target,
                     "-e", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}")
        for line in tree.splitlines():
            name, version = line.split()[:2]
            crates.add((name, version.removeprefix("v")))
    return crates


def shown(name):
    return MATTY if name.startswith("matty-") else name


def texts(package):
    """What a crate's license asks to be shown with it."""
    folder = Path(package["manifest_path"]).parent
    files = sorted(
        file for file in folder.iterdir()
        if re.match(r"(un)?licen[sc]e|copying|notice", file.name, re.I) and file.is_file()
    )
    offered = package["license"] or ""
    # Where MIT is one of the choices, its short text is enough.
    if "MIT" in re.split(r" OR |/| / ", offered):
        mit = [file for file in files if re.search(r"-MIT\b|THIRD", file.name)]
        files = mit if any("MIT" in file.name for file in mit) else files
    if files:
        return [file.read_text() for file in files]
    if "Apache-2.0" in offered:
        return [APACHE]
    if offered == "MIT":
        authors = ", ".join(package["authors"]) or f"the {package['name']} authors"
        return [f"MIT License\n\nCopyright (c) {authors}\n\n{MIT}"]
    sys.exit(f"{package['name']} has no license text")


def write():
    crates = shipped()
    packages = json.loads(cargo("metadata", "--format-version", "1"))["packages"]
    names = {}

    def add(name, text):
        text = "\n".join(line.rstrip() for line in text.strip().splitlines())
        names.setdefault(text, set()).add(name)

    add(MATTY, (ROOT / "LICENSE").read_text())
    # The one part that is no crate (NOTICE).
    add(EMOJI, "Copyright (c) 2015-present Mattermost, Inc.\n"
               "Copyright (c) 2013 Cal Henderson\n\n" + APACHE)
    for package in packages:
        # Some that are not ours are built from vendor/, with our patches.
        if (package["name"], package["version"]) in crates and shown(package["name"]) != MATTY:
            for text in texts(package):
                add(package["name"], text)
    entries = sorted(({"crates": sorted(names), "text": text} for text, names in names.items()),
                     key=lambda entry: (entry["crates"], entry["text"]))
    LIST.parent.mkdir(exist_ok=True)
    LIST.write_text(json.dumps(entries, indent=1, ensure_ascii=False) + "\n")


def check():
    listed = {name for entry in json.loads(LIST.read_text()) for name in entry["crates"]}
    now = {shown(name) for name, _ in shipped()} | {EMOJI}
    if listed != now:
        for name in sorted(now - listed):
            print(f"not listed: {name}", file=sys.stderr)
        for name in sorted(listed - now):
            print(f"no longer in the app: {name}", file=sys.stderr)
        sys.exit("Run python3 scripts/mobile-licenses.py and commit the list.")


if __name__ == "__main__":
    check() if sys.argv[1:] == ["--check"] else write()
