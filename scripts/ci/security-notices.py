#!/usr/bin/env python3
"""Keeps one issue listing the known security flaws in what Matty, gpuicn and
gpui-icons depend on, and comments on it only when there is something new.

    scripts/ci/security-notices.py [--dry-run] FOLDER...

Each FOLDER is a checkout; every lockfile git tracks in it is looked up in the
OSV database (Rust, Go, Dart, npm and Android's Maven) with osv-scanner, which
must be on PATH, and so is every GitHub action that a workflow uses.
A flaw is "fix available" when a release that the lockfile could take has it
fixed, and "waiting" when only a newer major version does, or none. A comment
is written for a flaw that is new, and for one whose fix came out; a flaw that
is gone only leaves the list. --dry-run prints and writes nothing. Otherwise
it needs GH_TOKEN and GH_REPO.
"""
import argparse
import io
import json
import re
import subprocess
import sys
import tempfile
import tomllib
import urllib.request
import zipfile
from pathlib import Path

TITLE = "Known security flaws in dependencies"
AUTHOR = "github-actions[bot]"
STATE = re.compile(r"<!-- state (\[.*\]) -->")
LOCKFILES = ["Cargo.lock", "pubspec.lock", "go.mod", "bun.lock", "gradle.lockfile"]
USES = re.compile(r"""^\s*(?:-\s+)?(?:\{\s*)?["']?uses["']?:\s*["']?([\w.-]+/[\w.-]+)[\w./-]*@([\w./-]+)""", re.M)
OWNER = "karyalabs"
ACTION_FLAWS = "https://osv-vulnerabilities.storage.googleapis.com/GitHub%20Actions/all.zip"
FIX, WAITING, UNMAINTAINED = "fix available", "waiting", "unmaintained"
SECTIONS = {
    FIX: "Fix available: update the lockfile",
    WAITING: "Waiting: no fixed version that can be used yet",
    UNMAINTAINED: "No flaw, but nobody maintains it any more",
}
# Unmaintained crates that someone looked at, and why they can stay. A flaw
# found in one of them is listed like any other.
CAN_STAY = {
    "bincode": "syntect reads only the grammars and themes built into Matty with it.",
    "paste": "a macro that runs only while Matty is built.",
    "ttf-parser": "not built into Matty, whose lockfile only names it for a GPUI Kit backend"
    " that is off (deny.toml bans it). gpuicn and gpui-icons are tested with GPUI as published,"
    " which still reads fonts with it: the bundled ones and those on the computer.",
    "zbus_names": "part of zbus 6 now, and zbus 5 still gets fixes. It leaves when accesskit"
    " and atspi (screen readers) move to zbus 6; deny.toml keeps anything else from using it.",
    "zvariant": "as zbus_names.",
    "zvariant_derive": "as zbus_names.",
}


def tracked(folder, *names):
    """The files in the repository with one of these names, which may hold *."""
    listed = subprocess.run(
        ["git", "-C", folder, "ls-files", "-z", "--", *(f":(glob)**/{name}" for name in names)],
        check=True, capture_output=True, text=True,
    ).stdout
    return [Path(folder, name).resolve() for name in listed.split("\0") if name]


def own_crates(folder):
    """The names of the crates whose source is in this repository."""
    manifests = [tomllib.loads(file.read_text()) for file in tracked(folder, "Cargo.toml")]
    return {manifest["package"]["name"] for manifest in manifests if "package" in manifest}


def with_sources(lockfile, own, folder):
    """The lockfile to scan. osv-scanner passes over a crate without a source.
    Besides our `own` crates those are copies of crates.io crates: the ones
    under [patch.crates-io], and what comes with Karya PDF. They get their
    source back in a copy of the lockfile. The second value is what our own
    patches fix: (crate, version, advisory), from the `Fixes:` lines in
    patches/<crate>."""
    if lockfile.name != "Cargo.lock":
        return lockfile, set()
    copied = []

    def sourced(match):
        if match[2] in own:
            return match[0]
        copied.append((match[2], match[3]))
        return f'{match[1]}source = "registry+https://github.com/rust-lang/crates.io-index"\n'

    text = re.sub(
        r'(name = "([^"]+)"\nversion = "([^"]+)"\n)(?!source)', sourced, lockfile.read_text()
    )
    fixed = {
        (name, version, id)
        for name, version in copied
        for patch in lockfile.parent.glob(f"patches/{name}/*.patch")
        for id in re.findall(r"^Fixes: (\S+)$", patch.read_text(), re.M)
    }
    copy = Path(tempfile.mkdtemp(dir=folder), "Cargo.lock")
    copy.write_text(text)
    return copy, fixed


def scan(files):
    if not files:
        return []
    command = ["osv-scanner", "scan", "source", "--format", "json"]
    for file in files:
        command += ["-L", str(file)]
    run = subprocess.run(command, capture_output=True, text=True)
    # 0 is nothing found, 1 is something found; the rest are failures.
    if run.returncode not in (0, 1):
        sys.exit(f"osv-scanner failed ({run.returncode}):\n{run.stderr}")
    return json.loads(run.stdout).get("results") or []


def release_of(ref, listed):
    """The release a workflow gets with `ref`: a tag such as v4 moves with each
    one. `listed` is what `git ls-remote` prints for the action."""
    commits = {}
    for line in listed.splitlines():
        commit, name = line.split("\t")
        # An annotated tag comes twice, the second time with its commit.
        commits[name.removesuffix("^{}")] = commit
    commit = commits.get(f"refs/tags/{ref}") or commits.get(f"refs/heads/{ref}") or ref
    tags = [re.fullmatch(r"refs/tags/v?(\d+(?:\.\d+){0,2})", name) for name, at in commits.items() if at == commit]
    return max((tag[1] for tag in tags if tag), key=numbers, default=None)


def affects(flaw, name, version):
    """Whether `flaw` is in this release of the action; yes if that is unknown."""
    ranges = [
        r for a in flaw["affected"] if a["package"]["name"].lower() == name.lower()
        for r in a.get("ranges", []) if r["type"] != "GIT"
    ]
    if version is None or not ranges:
        return True
    now = numbers(version)
    for r in ranges:
        inside = False
        for event in r["events"]:
            if "introduced" in event and now >= numbers(event["introduced"]):
                inside = True
            if "fixed" in event and now >= numbers(event["fixed"]):
                inside = False
            if "last_affected" in event and now > numbers(event["last_affected"]):
                inside = False
        if inside:
            return True
    return False


def scan_actions(files):
    """What osv-scanner would say about the actions these workflows use. OSV
    lists their flaws, but does not compare their versions, and tells names in
    another case apart, which GitHub does not."""
    used, results = {}, []
    for file in files:
        used[file] = sorted({found for found in USES.findall(file.read_text()) if found[0].split("/")[0] != OWNER})
    known, releases = {}, {}
    with urllib.request.urlopen(ACTION_FLAWS, timeout=60) as answer:
        archive = zipfile.ZipFile(io.BytesIO(answer.read()))
    for file in archive.namelist():
        flaw = json.loads(archive.read(file))
        if "withdrawn" not in flaw:
            for name in {a["package"]["name"].lower() for a in flaw["affected"]}:
                known.setdefault(name, []).append(flaw)
    for name, ref in sorted({action for actions in used.values() for action in actions}):
        if name.lower() in known:
            listed = subprocess.run(
                ["git", "ls-remote", f"https://github.com/{name}"], check=True, capture_output=True, text=True
            ).stdout
            releases[name, ref] = release_of(ref, listed)
    for file, actions in used.items():
        packages = []
        for name, ref in actions:
            version = releases.get((name, ref))
            found = [flaw for flaw in known.get(name.lower(), []) if affects(flaw, name, version)]
            packages.append({
                "package": {"name": name, "version": version or ref, "ecosystem": "GitHub Actions"},
                "vulnerabilities": found,
                "groups": [{"ids": [flaw["id"]]} for flaw in found],
            })
        results.append({"source": {"path": str(file)}, "packages": packages})
    return results


def numbers(version):
    return [int(part) for part in re.findall(r"\d+", re.split(r"[-+]", version)[0])] or [0]


def usable(ecosystem, current, fixed):
    """Whether a lockfile on `current` could take `fixed` without a new major."""
    now, then = numbers(current), numbers(fixed)
    if then < now:
        return False
    if ecosystem == "Go" or now[0]:
        return now[0] == then[0]
    return now[:2] == then[:2]


def flaws(results, names, patched):
    """One entry for each flaw in each package of each lockfile, but those in
    `patched`, which our patches fix."""
    found = {}
    for result in results:
        file = names[str(Path(result["source"]["path"]).resolve())]
        for entry in result["packages"]:
            package = entry["package"]
            known = {flaw["id"]: flaw for flaw in entry["vulnerabilities"]}
            # A group is one flaw under the ids that several databases gave it.
            for group in entry["groups"]:
                group = sorted(group["ids"], key=lambda id: (not id.startswith("RUSTSEC"), id))
                if any((file, package["name"], package["version"], id) in patched for id in group):
                    continue
                affected = [
                    a for id in group for a in known[id].get("affected", [])
                    if a["package"]["name"].lower() == package["name"].lower()
                ]
                fixed = {
                    event["fixed"]
                    for a in affected for r in a.get("ranges", []) if r["type"] != "GIT"
                    for event in r["events"] if "fixed" in event
                }
                fits = [v for v in fixed if usable(package["ecosystem"], package["version"], v)]
                kinds = {(a.get("database_specific") or {}).get("informational") for a in affected}
                status = FIX if fits else UNMAINTAINED if kinds == {"unmaintained"} else WAITING
                key = "|".join([file, package["name"], group[0], package["version"].split(".")[0]])
                found[key] = {
                    "status": status, "file": file, "id": group[0],
                    "package": f"{package['name']} {package['version']}",
                    "fixed": min(fits, key=numbers) if fits else ", ".join(sorted(fixed, key=numbers)),
                    "summary": known[group[0]].get("summary") or "",
                }
    return found


def table(rows):
    """The rows as Markdown, a flaw in several lockfiles on one line."""
    merged = {}
    for row in rows:
        same = (row["package"], row["id"], row["fixed"], row["summary"])
        merged.setdefault(same, []).append(row["file"])
    lines = ["| Package | Flaw | Fixed in | Where |", "| --- | --- | --- | --- |"]
    for (package, id, fixed, summary), files in sorted(merged.items()):
        # In a code span nothing in someone else's text is a link or a mention.
        summary = re.sub(r"[`|\s]+", " ", summary).strip() or "no summary"
        lines.append(
            f"| `{package}` | [{id}](https://osv.dev/{id}) `{summary}` | {fixed or 'none'} | {', '.join(sorted(files))} |"
        )
    return "\n".join(lines)


def body(found):
    parts = [
        "Kept up to date by `.github/workflows/security.yml`, once a day. A comment"
        " below means that a flaw is new or that its fix came out."
    ]
    for status, heading in SECTIONS.items():
        rows = [row for row in found.values() if row["status"] == status]
        if rows:
            parts.append(f"## {heading}\n\n{table(rows)}")
        names = {row["package"].split()[0] for row in rows}
        if status == UNMAINTAINED and (stay := sorted(names & CAN_STAY.keys())):
            reasons = "\n".join(f"- `{name}`: {CAN_STAY[name]}" for name in stay)
            parts.append(f"Looked at, and can stay:\n\n{reasons}")
    if not found:
        parts.append("None are known today.")
    state = sorted([key, row["status"]] for key, row in found.items())
    parts.append(f"<!-- state {json.dumps(state)} -->")
    return "\n\n".join(parts) + "\n"


def news(found, before):
    """The comment to write, if there is anything to say."""
    new = [row for key, row in found.items() if key not in before]
    ready = [
        row for key, row in found.items()
        if key in before and row["status"] == FIX and before[key] != FIX
    ]
    parts = []
    if new:
        parts.append(f"New:\n\n{table(new)}")
    if ready:
        parts.append(f"A fix came out:\n\n{table(ready)}")
    return "\n\n".join(parts)


def github(method, path, **fields):
    run = subprocess.run(
        ["gh", "api", "-X", method, f"repos/{{owner}}/{{repo}}/{path}", "--input", "-"],
        input=json.dumps(fields), capture_output=True, text=True,
    )
    if run.returncode:
        sys.exit(f"{method} {path} failed: {run.stderr}")
    return json.loads(run.stdout)


def current():
    """The open issue, or None."""
    query = f"issues?state=open&creator={AUTHOR.replace('[', '%5B').replace(']', '%5D')}&per_page=100"
    run = subprocess.run(
        ["gh", "api", f"repos/{{owner}}/{{repo}}/{query}"], check=True, capture_output=True, text=True
    )
    return next((issue for issue in json.loads(run.stdout) if issue["title"] == TITLE), None)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("folders", nargs="+", metavar="FOLDER")
    parser.add_argument("--dry-run", action="store_true")
    options = parser.parse_args()
    names, patched = {}, set()
    workflows = []
    with tempfile.TemporaryDirectory() as copies:
        for folder in options.folders:
            root = Path(folder).resolve()
            locked, actions = tracked(folder, *LOCKFILES), tracked(folder, "*.yml", "*.yaml")
            actions = [file for file in actions if USES.search(file.read_text())]
            if not locked and not actions:
                sys.exit(f"No lockfiles and no workflows in {folder}")
            for file in actions:
                names[str(file)] = f"{root.name}/{file.relative_to(root)}"
            workflows += actions
            own = own_crates(folder)
            for file in locked:
                name = f"{root.name}/{file.relative_to(root)}"
                copy, fixed = with_sources(file, own, copies)
                names[str(copy.resolve())] = name
                patched |= {(name, *flaw) for flaw in fixed}
        lockfiles = [file for file in names if Path(file) not in workflows]
        found = flaws(scan(lockfiles) + scan_actions(workflows), names, patched)
    text = body(found)
    if options.dry_run:
        print(text)
        return
    issue = current()
    if issue is None:
        print(github("POST", "issues", title=TITLE, body=text)["html_url"])
        return
    state = STATE.search(issue["body"] or "")
    comment = news(found, dict(json.loads(state[1])) if state else {})
    if text.strip() != (issue["body"] or "").replace("\r\n", "\n").strip():
        github("PATCH", f"issues/{issue['number']}", body=text)
    if comment:
        github("POST", f"issues/{issue['number']}/comments", body=comment)
    print(issue["html_url"], "commented" if comment else "nothing new")


if __name__ == "__main__":
    main()
