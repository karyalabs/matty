"""Pure release metadata edits. read(path) supplies text from one immutable tree."""

import datetime
import re
import tomllib


def _version(value, stable=False):
    core, _, pre = value.partition("-")
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", core):
        raise ValueError(f"Invalid version: {value}")
    identifiers = []
    if core != value:
        if stable or not re.fullmatch(r"[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*", pre):
            raise ValueError(f"Invalid prerelease: {value}")
        for part in pre.split("."):
            if part.isdigit() and len(part) > 1 and part.startswith("0"):
                raise ValueError(f"Leading zero in prerelease: {value}")
            identifiers.append((0, int(part)) if part.isdigit() else (1, part))
    return tuple(map(int, core.split("."))), not pre, identifiers


def _increase(old, new, stable=False):
    if _version(new, stable) <= _version(old, stable):
        raise ValueError(f"Expected a newer version than {old}, got {new}")


def _date(value):
    return datetime.date.fromisoformat(str(value)).isoformat()


def _once(text, before, after):
    if text.count(before) != 1:
        raise ValueError(f"Expected exactly one occurrence of {before!r}")
    return text.replace(before, after)


def _workspace(read, version, names, stable=False):
    manifest = read("Cargo.toml")
    old = tomllib.loads(manifest)["workspace"]["package"]["version"]
    _increase(old, version, stable)
    before, after = f'version = "{old}"', f'version = "{version}"'
    manifest = _once(manifest, f"\n{before}\n", f"\n{after}\n")
    lock = read("Cargo.lock")
    for package in tomllib.loads(lock)["package"]:
        name = package["name"]
        if "source" in package or name not in names:
            continue
        prefix = f'[[package]]\nname = "{name}"\n'
        lock = _once(lock, prefix + before + "\n", prefix + after + "\n")
        names.remove(name)
    if names:
        raise ValueError(f"Missing workspace packages: {sorted(names)}")
    return old, {"Cargo.toml": manifest, "Cargo.lock": lock}


# Keep these references aligned with gpuicn's scripts/release-version.py.
_REFERENCES = {
    "site/Cargo.toml": ['\nversion = "{}"'],
    "README.md": ["cargo install gpuicn-cli --version {} --locked", "gpuicn v{} targets", "\n| {} | "],
    "crates/ui/README.md": [
        "cargo install gpuicn-cli --version {} --locked", 'gpuicn = "={}"', "\n| {} | ",
    ],
    "docs/registry.md": [
        "cargo install gpuicn-cli --version {} --locked", "gpuicn v{} supports", "karyalabs/gpuicn/v{}/",
    ],
    "web/src/lib/release.ts": ['export const release = "v{}"'],
}


def gpuicn(read, version):
    old, files = _workspace(read, version, {"gpuicn", "gpuicn-cli", "gpuicn-showcase"}, stable=True)
    for path, references in _REFERENCES.items():
        text = read(path)
        for reference in references:
            before = reference.format(old)
            if before not in text:
                raise ValueError(f"Missing {before!r} in {path}")
            text = text.replace(before, reference.format(version))
        files[path] = text

    registry = read("registry.toml")
    stamped = re.sub(r'^since = "next"$', f'since = "{version}"', registry, flags=re.M)
    if stamped != registry:
        files["registry.toml"] = stamped

    log = read("CHANGELOG.md")
    entry = re.search(r"^## Unreleased\n(.*?)(?=^## )", log, re.M | re.S)
    if not entry or not entry[1].strip() or not log[entry.end():].startswith(f"## {old}\n"):
        raise ValueError("Expected gpuicn Unreleased notes followed by the current release")
    notes = entry[1].strip()
    files["CHANGELOG.md"] = _once(log, "## Unreleased\n", f"## {version}\n")
    files[f"docs/releases/v{version}.md"] = f"# gpuicn v{version}\n\n{notes}\n"
    return files


def pin(read, version, checksum, date):
    if not re.fullmatch("[0-9a-f]{64}", checksum):
        raise ValueError("Expected the published crate SHA-256 digest")
    manifest = read("Cargo.toml")
    requirement = tomllib.loads(manifest)["workspace"]["dependencies"]["gpuicn"]
    old = requirement.removeprefix("=")
    _increase(old, version, stable=True)
    manifest = _once(manifest, f'\ngpuicn = "={old}"\n', f'\ngpuicn = "={version}"\n')

    lock = read("Cargo.lock")
    source = 'source = "registry+https://github.com/rust-lang/crates.io-index"'
    prefix = f'[[package]]\nname = "gpuicn"\nversion = "{old}"\n{source}\nchecksum = "'
    match = re.search(re.escape(prefix) + r'[0-9a-f]{64}"\n', lock)
    if not match:
        raise ValueError("Missing locked crates.io gpuicn package")
    lock = _once(lock, match[0], prefix.replace(old, version) + checksum + '"\n')

    config = _once(read("crates/matty-app/gpuicn.toml"), f"/gpuicn/v{old}/", f"/gpuicn/v{version}/")

    docs = read("docs/PINS.md")
    rows = [line for line in docs.splitlines() if line.startswith("| gpuicn | ")]
    if len(rows) != 1:
        raise ValueError("Expected a single gpuicn pin")
    row = rows[0]
    new = _once(row, f'`={old}` (tag `v{old}`)', f'`={version}` (tag `v{version}`)')
    new = new.rsplit(" | ", 1)[0] + f" | {_date(date)}, release automation |"
    return {"Cargo.toml": manifest, "Cargo.lock": lock, "crates/matty-app/gpuicn.toml": config,
            "docs/PINS.md": _once(docs, row, new)}


def matty(read, version, notes, date):
    # Every workspace crate, so a new crate needs no edit here. GPUI's
    # path dependencies have no source either, and keep their own versions.
    crates = {
        package["name"] for package in tomllib.loads(read("Cargo.lock"))["package"]
        if "source" not in package and re.fullmatch("matty(-.+)?|spike-s1", package["name"])
    }
    old, files = _workspace(read, version, crates)
    if not notes.strip() or re.search(r"^#{1,2} ", notes, re.M):
        raise ValueError("Provide release notes without a version heading")
    log = read("CHANGELOG.md")
    header = "## [Unreleased]\n\n"
    log = _once(log, header + f"## [{old}]",
                header + f"## [{version}] - {_date(date)}\n\n{notes.strip()}\n\n## [{old}]")
    repo = "https://github.com/karyalabs/matty"
    files["CHANGELOG.md"] = _once(
        log, f"[Unreleased]: {repo}/compare/v{old}...HEAD",
        f"[Unreleased]: {repo}/compare/v{version}...HEAD\n[{version}]: {repo}/releases/tag/v{version}",
    )
    return files
