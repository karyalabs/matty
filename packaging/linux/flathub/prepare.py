"""Assemble a reviewable Flathub candidate from HEAD and flatpak-cargo-generator."""

import datetime
import json
import os
from pathlib import Path
import re
import runpy
import shlex
import subprocess
import tomllib

import yaml

linux = Path("packaging/linux")
out = Path("target/flathub")
app = "dev.karyalabs.Matty"
version = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
commit = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
source = {"type": "git", "url": "https://github.com/karyalabs/matty.git", "commit": commit}
if os.getenv("RELEASE_TAG"):
    tag = os.environ["RELEASE_TAG"]
    if not re.fullmatch(r"v\d+\.\d+\.\d+", tag) or tag != f"v{version}" or commit != os.environ["GITHUB_SHA"]:
        raise SystemExit("Expected a stable release tag matching the workspace version and event commit")
    source["tag"] = tag
    date = datetime.date.fromisoformat(os.environ["PUBLISHED_AT"][:10])
else:
    timestamp = subprocess.check_output(["git", "show", "-s", "--format=%ct", "HEAD"])
    date = datetime.datetime.fromtimestamp(int(timestamp), datetime.timezone.utc).date()

# The generator can skip a crate with a missing checksum. Compare every
# registry archive and git checkout with Cargo.lock before handing off.
packages = tomllib.loads(Path("Cargo.lock").read_text())["package"]
sources = json.loads((out / "cargo-sources.json").read_text())
archives = {s["url"].split("/")[-1]: s["sha256"] for s in sources if s["type"] == "archive"}
git = {(s["url"], s["commit"]) for s in sources if s["type"] == "git"}
locked_archives = {}
locked_git = set()
for package in packages:
    origin = package.get("source")
    if origin == "registry+https://github.com/rust-lang/crates.io-index":
        locked_archives[f"{package['name']}-{package['version']}.crate"] = package["checksum"]
    elif origin and origin.startswith("git+https://"):
        repo, rev = origin[4:].split("#")
        locked_git.add((repo.split("?")[0], rev))
    elif origin:
        raise SystemExit(f"Unsupported Cargo source {origin}")
if archives != locked_archives or git != locked_git:
    raise SystemExit("Generated Cargo sources differ from Cargo.lock")

# Keep runtime, permission grants and install locations in sync with
# packaging/linux/flatpak. Nothing reads target/release from the host.
manifest = yaml.safe_load((linux / "flatpak" / f"{app}.yml").read_text())
manifest["sdk-extensions"] = ["org.freedesktop.Sdk.Extension.rust-stable"]
module, = manifest["modules"]
module["build-options"] = {
    "append-path": "/usr/lib/sdk/rust-stable/bin",
    "env": {"CARGO_HOME": "/run/build/matty/cargo", "CARGO_NET_OFFLINE": "true"},
}
metadata = f"{app}.metainfo.xml"
contents, count = re.subn(
    r'<release version="[^"]*" date="[^"]*"/>',
    f'<release version="{version}" date="{date}"/>',
    (linux / metadata).read_text(),
)
if count != 1:
    raise SystemExit("Expected a single release in Matty's AppStream template")
(out / metadata).write_text(contents)
# Path dependencies are absent from flatpak-cargo-generator's archive list.
series = json.loads(Path("patches/gpui/series.json").read_text())
gpui = {"type": "git", "url": series["upstream"], "commit": series["commit"], "dest": "vendor/gpui"}
patches = [f"patches/gpui/{name}" for name in series["patches"]]
# The patched crates.io crates have no checksum in Cargo.lock either.
pins = runpy.run_path("scripts/prepare-gpui.py")
karya_pdf = {
    "type": "archive",
    "archive-type": "tar-xz",
    "url": pins["KARYA_PDF"]["url"],
    "sha256": pins["KARYA_PDF"]["sha256"],
    "dest": "vendor/karya-pdf",
}
crates, crate_patches = [], []
for name, checksums in pins["CRATES"].items():
    crate = next(p["version"] for p in packages if p["name"] == name)
    crates.append({
        "type": "archive",
        "archive-type": "tar-gzip",
        "url": f"https://static.crates.io/crates/{name}/{name}-{crate}.crate",
        "sha256": checksums[crate],
        "dest": f"vendor/{name}",
    })
    files = [str(p) for p in sorted(Path(f"patches/{name}").glob("*.patch"))]
    crate_patches.append(f"git apply --directory=vendor/{name} " + shlex.join(files))
module["sources"] = [source, gpui, karya_pdf, *crates, "cargo-sources.json", {"type": "file", "path": metadata}]
module["build-commands"] = [
    "git apply --directory=vendor/gpui --whitespace=error " + shlex.join(patches),
    *crate_patches,
    "cargo build --frozen --release --bin matty",
    "install -Dm755 target/release/matty /app/bin/matty",
    f"install -Dm644 {linux}/{app}.desktop /app/share/applications/{app}.desktop",
    f"install -Dm644 {linux}/{app}.svg /app/share/icons/hicolor/scalable/apps/{app}.svg",
    f"install -Dm644 {metadata} /app/share/metainfo/{metadata}",
    f"install -Dm644 -t /app/share/licenses/{app} LICENSE NOTICE "
    "crates/matty-notify/assets/sounds/LICENSE-Apache-2.0.txt crates/matty-app/assets/fonts/OFL.txt",
]
(out / f"{app}.yml").write_text(yaml.safe_dump(manifest, sort_keys=False, width=160))
print(f"Prepared {version} at {commit}, {len(git)} git sources and {len(archives)} crates")
