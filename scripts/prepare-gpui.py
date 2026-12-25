#!/usr/bin/env python3
"""Materialize Matty's pinned GPUI in one shallow fetch, and GPUI Kit's
gpui-base crate with Matty's patches. Warm runs work offline."""
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
from time import time_ns
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
PATCHES = ROOT / "patches/gpui"
TARGET = ROOT / "vendor/gpui"
# GPUI Kit's text crate, patched where Kit has no option for what Matty needs.
BASE_PATCHES = ROOT / "patches/gpui-base"
BASE_TARGET = ROOT / "vendor/gpui-base"


def git(folder, *args, env=None):
    return subprocess.check_output(
        ["git", "-C", folder, "-c", "core.autocrlf=false", *args], env=env, text=True
    ).strip()


def keep_times(folder, name, content):
    """Give the freshly written vendor/`name` the file times it had before, if
    `content` is what it held last. CI clears vendor/ before each job but
    keeps target/, and cargo goes by file times: new ones made it build GPUI,
    and all that uses it, on every run. On GitHub's machines the times are in
    MATTY_VENDOR_TIMES (.github/actions/build-cache)."""
    times = Path(os.environ.get("MATTY_VENDOR_TIMES") or ROOT / "target")
    stamp_file = times / f"{name}.times"
    try:
        kept, time = stamp_file.read_text().split()
        time = int(time)
    except (OSError, ValueError):
        kept, time = None, 0
    if kept != content:
        time = time_ns()
        stamp_file.parent.mkdir(parents=True, exist_ok=True)
        stamp_file.write_text(f"{content} {time}")
    for parent, folders, files in os.walk(folder):
        if ".git" in folders:
            folders.remove(".git")
        for file in (Path(parent) / file for file in files):
            if not file.is_symlink():
                os.utime(file, ns=(time, time))


def prepare():
    spec = json.loads((PATCHES / "series.json").read_text())
    files = [PATCHES / name for name in spec["patches"]]
    TARGET.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=TARGET.parent) as tmp:
        repo = TARGET if TARGET.exists() else Path(tmp) / "source"
        if repo == TARGET:
            if repo.is_symlink() or not (repo / ".git").is_dir():
                raise SystemExit(f"Move the existing {repo} aside before preparing GPUI")
            if subprocess.run(["git", "-C", repo, "cat-file", "-e", spec["commit"]],
                              stderr=subprocess.DEVNULL).returncode:
                raise SystemExit(f"GPUI's pinned commit changed. Move {repo} aside and run this script again.")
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
            keep_times(repo, "gpui", tree)
            repo.rename(TARGET)
    print("GPUI", tree)


def prepare_base():
    """Unpack gpui-base at the version and checksum Cargo.lock pins, then
    apply patches/gpui-base in order. A stamp of the crate and the patches
    lets a warm run skip the download."""
    lock = (ROOT / "Cargo.lock").read_text()
    version = lock.split('name = "gpui-base"\nversion = "', 1)[1].split('"', 1)[0]
    patches = sorted(BASE_PATCHES.glob("*.patch"))
    stamp = hashlib.sha256(version.encode())
    for patch in patches:
        stamp.update(patch.read_bytes())
    stamp = stamp.hexdigest()
    stamp_file = BASE_TARGET / ".matty-stamp"
    if stamp_file.exists() and stamp_file.read_text() == stamp:
        print("gpui-base", version, "patched")
        return
    url = f"https://static.crates.io/crates/gpui-base/gpui-base-{version}.crate"
    data = urllib.request.urlopen(url).read()
    checksum = MATTY_BASE_CHECKSUMS.get(version)
    if hashlib.sha256(data).hexdigest() != checksum:
        raise SystemExit(f"gpui-base {version} does not match its pinned checksum")
    BASE_TARGET.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=BASE_TARGET.parent) as tmp:
        with tarfile.open(fileobj=io.BytesIO(data)) as crate:
            try:
                crate.extractall(tmp, filter="data")
            except TypeError:  # Python before 3.12
                crate.extractall(tmp)
        source = Path(tmp) / f"gpui-base-{version}"
        # Outside any repository: inside Matty's, `git apply` would read the
        # paths as the repository's and skip them without an error.
        env = dict(os.environ, GIT_CEILING_DIRECTORIES=str(Path(tmp)))
        for patch in patches:
            subprocess.check_call(
                ["git", "-c", "core.autocrlf=false", "apply", str(patch)],
                cwd=source,
                env=env,
            )
            subprocess.check_call(
                ["git", "apply", "--reverse", "--check", str(patch)], cwd=source, env=env
            )
        (source / ".matty-stamp").write_text(stamp)
        if BASE_TARGET.exists():
            shutil.rmtree(BASE_TARGET)
        keep_times(source, "gpui-base", stamp)
        source.rename(BASE_TARGET)
    print("gpui-base", version, "patched")


# The crates.io checksum of each gpui-base version Matty patches: the
# [patch] in Cargo.toml drops it from Cargo.lock, so it is kept here.
MATTY_BASE_CHECKSUMS = {
    "1.1.0": "3de2f30a2c48143ede7656e7aab45684e39734f2f9eb087f4df2c71ac520c594",
}


if __name__ == "__main__":
    prepare()
    prepare_base()
