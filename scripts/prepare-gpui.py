#!/usr/bin/env python3
"""Materialize Matty's pinned GPUI in one shallow fetch. Warm runs work offline."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
PATCHES = ROOT / "patches/gpui"
TARGET = ROOT / "vendor/gpui"


def git(folder, *args, env=None):
    return subprocess.check_output(
        ["git", "-C", folder, "-c", "core.autocrlf=false", *args], env=env, text=True
    ).strip()


def prepare():
    spec = json.loads((PATCHES / "series.json").read_text())
    files = [PATCHES / name for name in spec["patches"]]
    TARGET.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=TARGET.parent) as tmp:
        repo = TARGET if TARGET.exists() else Path(tmp) / "source"
        if repo == TARGET:
            if repo.is_symlink() or not (repo / ".git").is_dir():
                raise SystemExit(f"Move the existing {repo} aside before preparing GPUI")
        else:
            repo.mkdir()
            git(repo, "init", "-q")
            git(repo, "fetch", "--depth=1", "--no-tags", spec["upstream"], spec["commit"])
            git(repo, "update-ref", "HEAD", spec["commit"])
        # Use a private index, including on warm runs. Never patch a developer's edits.
        env = dict(os.environ, GIT_INDEX_FILE=str(Path(tmp) / "index"))
        git(repo, "read-tree", spec["commit"], env=env)
        git(repo, "apply", "--cached", "--whitespace=error", *files, env=env)
        tree = git(repo, "write-tree", env=env)
        if tree != spec["tree"]:
            raise SystemExit(f"Unexpected patched GPUI tree {tree}, expected {spec['tree']}")
        if repo == TARGET:
            if (git(repo, "write-tree") != tree or git(repo, "diff", "--name-only") or
                    git(repo, "ls-files", "--others", "--exclude-standard")):
                raise SystemExit(f"GPUI changed. Move {repo} aside and run this script again.")
        else:
            git(repo, "read-tree", tree)
            git(repo, "checkout-index", "--all", "--index")
            repo.rename(TARGET)
    print("GPUI", tree)


if __name__ == "__main__":
    prepare()
