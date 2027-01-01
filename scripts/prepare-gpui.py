#!/usr/bin/env python3
"""Materialize Matty's pinned GPUI in one shallow fetch, and the crates.io
crates Matty patches (gpui-base, cosmic-text, fontdb, syntect, onig_sys,
wgpu-hal and markdown), and unpack Karya PDF, which shows PDFs. Warm runs work
offline."""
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
# The crates.io crates with patches in patches/<name>: GPUI Kit's text crate,
# where Kit has no option for what Matty needs, the text library GPUI uses on
# Linux and the web, what finds the fonts for it, the code highlighter, the
# regular expression library it runs on, what talks to the graphics driver on
# Linux and the web, and what reads Markdown. The [patch] in Cargo.toml drops each
# from Cargo.lock, so the checksum of the version Matty patches is kept here.
CRATES = {
    "cosmic-text": {
        "0.19.0": "be17b688510d934ce13f48a2beba700e11583e281e0fda99c22bb256a14eda73",
    },
    "fontdb": {
        "0.24.0": "2660c5e9157bf76d2db1294e4a9feba604ef610819a3b591088d0d8392a3290f",
    },
    "gpui-base": {
        "1.1.0": "3de2f30a2c48143ede7656e7aab45684e39734f2f9eb087f4df2c71ac520c594",
    },
    "markdown": {
        "1.0.0": "a5cab8f2cadc416a82d2e783a1946388b31654d391d1c7d92cc1f03e295b1deb",
    },
    "onig_sys": {
        "69.9.3": "1e68317604e77e53b85896388e1a803c1d21b74c899ec9e5e1112db90735edd7",
    },
    "syntect": {
        "5.3.0": "656b45c05d95a5704399aeef6bd0ddec7b2b3531b7c9e900abbf7c4d2190c925",
    },
    "wgpu-hal": {
        "31.0.1": "97ba5a341557bbb85a670e1f710ea500d069013d4add5b23eea7548a3755e2db",
    },
}
# Karya PDF's Rust crates, as source, with the crate they change
# (hayro-interpret). Cargo.toml depends on them by path.
KARYA_PDF = {
    "version": "0.0.8",
    "url": "https://github.com/karyalabs/blood-pdf/releases/download/rust-v0.0.8/karya-pdf-rust-0.0.8.tar.xz",
    "sha256": "8ef43824c28e68afb6a20f19b73afef1ed64449d65546ec3e83d0dbe20db678b",
}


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


def shipped(tree):
    """Whether `tree` is one a commit of Matty asked for, on any branch. A
    clean vendor/gpui that holds it has nothing of its own to lose."""
    return bool(git(ROOT, "log", "--all", "-1", "--format=%h", f"-S{tree}", "--",
                    "patches/gpui/series.json"))


def edits(repo):
    """The files in vendor/gpui that differ from its index."""
    changed = git(repo, "diff", "--name-only").splitlines()
    return changed + git(repo, "ls-files", "--others", "--exclude-standard").splitlines()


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
        if subprocess.run(["git", "-C", repo, "cat-file", "-e", spec["commit"]],
                          stderr=subprocess.DEVNULL).returncode:
            git(repo, "fetch", "-q", "--depth=1", "--no-tags", spec["upstream"], spec["commit"])
        # Use a private index, including on warm runs. Never patch a developer's edits.
        env = dict(os.environ, GIT_INDEX_FILE=str(Path(tmp) / "index"))
        git(repo, "read-tree", spec["commit"], env=env)
        git(repo, "apply", "--cached", "--whitespace=error", *files, env=env)
        tree = git(repo, "write-tree", env=env)
        if tree != spec["tree"]:
            raise SystemExit(f"Unexpected patched GPUI tree {tree}, expected {spec['tree']}")
        if repo == TARGET:
            held = git(repo, "write-tree")
            if changed := edits(repo):
                raise SystemExit(
                    f"GPUI changed: {repo} has edits in {', '.join(changed[:5])}"
                    f"{' and more' if len(changed) > 5 else ''}.\n"
                    "Save them as a patch (.agents/skills/patch-gpui/SKILL.md), or undo them with\n"
                    f"  git -C {repo} checkout . && git -C {repo} clean -fd\n"
                    "and run this script again.")
            if held != tree:
                if not shipped(held):
                    raise SystemExit(f"GPUI changed: {repo} holds patches that no commit here has. "
                                     "Move it aside and run this script again.")
                # A pull or another branch moved the pin or the patches. Only
                # the files that differ are written, so Cargo builds only them.
                git(repo, "read-tree", "-m", "-u", held, tree)
                git(repo, "update-ref", "HEAD", spec["commit"])
                print("GPUI moved from", held)
        else:
            git(repo, "update-ref", "HEAD", spec["commit"])
            git(repo, "read-tree", tree)
            git(repo, "checkout-index", "--all", "--index")
            keep_times(repo, "gpui", tree)
            repo.rename(TARGET)
    # matty-app's build script compares this with series.json, and says so when
    # a pull moved the patches and this script has not run since.
    held = TARGET / ".git" / "matty-tree"
    if not held.exists() or held.read_text() != tree:
        held.write_text(tree)
    print("GPUI", tree)


def download(url, sha256, name):
    """The file at `url`, checked against `sha256`. A copy stays in
    target/downloads: CI clears vendor/ before each job but keeps target/."""
    kept = ROOT / "target/downloads" / url.rsplit("/", 1)[1]
    try:
        data = kept.read_bytes()
        if hashlib.sha256(data).hexdigest() == sha256:
            return data
    except OSError:
        pass  # Not kept, or not readable: get it again.
    # Without a timeout, one dead address of the server costs 75 seconds
    # before the next is tried.
    data = urllib.request.urlopen(url, timeout=15).read()
    if hashlib.sha256(data).hexdigest() != sha256:
        raise SystemExit(f"{name} does not match its pinned checksum")
    try:
        kept.parent.mkdir(parents=True, exist_ok=True)
        kept.write_bytes(data)
    except OSError as error:
        print(f"Could not keep {kept.name} for the next run: {error}")
    return data


def extract(data, folder):
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        try:
            archive.extractall(folder, filter="data")
        except TypeError:  # Python before 3.12
            archive.extractall(folder)


def prepare_karya_pdf():
    """Unpack Karya PDF as pinned above, unless it is there already."""
    target = ROOT / "vendor/karya-pdf"
    stamp_file = target / ".matty-stamp"
    version, stamp = KARYA_PDF["version"], KARYA_PDF["sha256"]
    if not (stamp_file.exists() and stamp_file.read_text() == stamp):
        data = download(KARYA_PDF["url"], stamp, f"Karya PDF {version}")
        with tempfile.TemporaryDirectory(dir=target.parent) as tmp:
            extract(data, tmp)
            source = Path(tmp) / f"karya-pdf-{version}"
            # It has a style of its own, and `cargo fmt --all` goes into path
            # dependencies.
            (source / "rustfmt.toml").write_text("disable_all_formatting = true\n")
            (source / ".matty-stamp").write_text(stamp)
            if target.exists():
                shutil.rmtree(target)
            keep_times(source, "karya-pdf", stamp)
            source.rename(target)
    print("Karya PDF", version)


def prepare_crate(name, checksums):
    """Unpack crate `name` at the version Cargo.lock pins, check it, then
    apply patches/`name` in order. A stamp of the crate and the patches
    lets a warm run skip the download."""
    target = ROOT / "vendor" / name
    lock = (ROOT / "Cargo.lock").read_text()
    # The oldest, where the lockfile has several.
    version = lock.split(f'name = "{name}"\nversion = "', 1)[1].split('"', 1)[0]
    patches = sorted((ROOT / "patches" / name).glob("*.patch"))
    stamp = hashlib.sha256(version.encode())
    for patch in patches:
        stamp.update(patch.read_bytes())
    stamp = stamp.hexdigest()
    stamp_file = target / ".matty-stamp"
    if stamp_file.exists() and stamp_file.read_text() == stamp:
        print(name, version, "patched")
        return
    url = f"https://static.crates.io/crates/{name}/{name}-{version}.crate"
    data = download(url, checksums.get(version), f"{name} {version}")
    target.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target.parent) as tmp:
        extract(data, tmp)
        source = Path(tmp) / f"{name}-{version}"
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
        if target.exists():
            shutil.rmtree(target)
        keep_times(source, name, stamp)
        source.rename(target)
    print(name, version, "patched")


if __name__ == "__main__":
    prepare()
    for name, checksums in CRATES.items():
        prepare_crate(name, checksums)
    prepare_karya_pdf()
