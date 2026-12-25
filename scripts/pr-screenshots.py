#!/usr/bin/env python3
"""Publish before/after screenshots as a pull request artifact.

The images are embedded in one self-contained HTML artifact on the PR's
Artifacts tab (GitHub pull request artifacts, public preview), tied to the
PR's head commit. Nothing is pushed to any repository. Publishing again with
the same --name adds a new version of the same artifact.

    scripts/pr-screenshots.py 2185 \\
        --pair "Sidebar, light" before-light.png after-light.png \\
        --pair "Sidebar, dark" before-dark.png after-dark.png \\
        --note "Same view at 1200x800."

    scripts/pr-screenshots.py 2185 --shot "New dialog" dialog.png

Needs `gh` signed in with write access. PNG and JPEG are re-encoded as WebP
when Pillow is installed, which keeps four 2x screenshots well under the
request limit; animated GIF and WebP go in unchanged.
"""

import argparse
import base64
import html
import io
import json
import pathlib
import subprocess
import sys
import urllib.parse

REPO = "karyalabs/matty"
API_VERSION = "2026-03-10"
# Cloud sessions' proxy refuses request bodies past about 1.5 MiB.
MAX_BODY = 1_450_000
MIME = {
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".jpeg": "image/jpeg",
    ".gif": "image/gif",
    ".webp": "image/webp",
}


def data_uri(path: pathlib.Path, quality: int) -> str:
    mime = MIME.get(path.suffix.lower())
    if mime is None:
        sys.exit(f"{path}: not an image ({', '.join(MIME)})")
    raw = path.read_bytes()
    if mime in ("image/png", "image/jpeg"):
        try:
            from PIL import Image
        except ImportError:
            pass
        else:
            out = io.BytesIO()
            Image.open(path).save(out, "WEBP", quality=quality, method=6)
            if out.tell() < len(raw):
                raw, mime = out.getvalue(), "image/webp"
    return f"data:{mime};base64,{base64.b64encode(raw).decode()}"


def figure(caption: str, path: pathlib.Path, quality: int) -> str:
    alt = html.escape(caption, quote=True)
    src = data_uri(path, quality)
    return (
        f'<figure><img alt="{alt}" src="{src}">'
        f"<figcaption>{html.escape(caption)}</figcaption></figure>"
    )


def render(title: str, note: str | None, rows: list[str]) -> str:
    note_html = f"<p>{html.escape(note)}</p>" if note else ""
    return f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{html.escape(title)}</title>
<style>
:root {{ color-scheme: light dark; font: 14px/1.5 system-ui, sans-serif; }}
body {{ margin: 16px; }}
h1 {{ font-size: 18px; margin: 0 0 4px; }}
h2 {{ font-size: 15px; margin: 24px 0 8px; }}
p {{ margin: 0 0 8px; opacity: .8; }}
.pair {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(320px, 1fr)); gap: 12px; }}
figure {{ margin: 0; }}
img {{ display: block; max-width: 100%; height: auto; border: 1px solid #8884; border-radius: 6px; }}
figcaption {{ font-size: 12px; opacity: .7; margin-top: 4px; }}
</style></head>
<body><h1>{html.escape(title)}</h1>{note_html}{"".join(rows)}</body></html>
"""


def gh(*args: str, body: dict | None = None) -> dict:
    cmd = ["gh", "api", "-H", f"X-GitHub-Api-Version: {API_VERSION}", *args]
    if body is not None:
        cmd += ["--input", "-"]
    done = subprocess.run(
        cmd,
        input=json.dumps(body) if body is not None else None,
        capture_output=True,
        text=True,
    )
    if done.returncode != 0:
        sys.exit(f"gh api {' '.join(args)} failed: {done.stdout}{done.stderr}")
    return json.loads(done.stdout or "{}")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("pr", type=int, help="pull request number")
    ap.add_argument("--repo", default=REPO)
    ap.add_argument("--name", default="screenshots", help="artifact name (same name = new version)")
    ap.add_argument("--title", default="Before and after")
    ap.add_argument("--note", help="one line shown under the title")
    ap.add_argument("--pair", nargs=3, action="append", default=[], metavar=("LABEL", "BEFORE", "AFTER"))
    ap.add_argument("--shot", nargs=2, action="append", default=[], metavar=("LABEL", "IMAGE"))
    ap.add_argument("--quality", type=int, default=90, help="WebP quality for PNG/JPEG")
    ap.add_argument("--dry-run", metavar="FILE", help="write the HTML here instead of publishing")
    args = ap.parse_args()
    if not args.pair and not args.shot:
        ap.error("give at least one --pair or --shot")

    rows = []
    for label, before, after in args.pair:
        rows.append(
            f"<h2>{html.escape(label)}</h2><div class=pair>"
            + figure(f"Before: {label}", pathlib.Path(before), args.quality)
            + figure(f"After: {label}", pathlib.Path(after), args.quality)
            + "</div>"
        )
    for label, image in args.shot:
        rows.append(f"<h2>{html.escape(label)}</h2>" + figure(label, pathlib.Path(image), args.quality))
    page = render(args.title, args.note, rows)

    if args.dry_run:
        pathlib.Path(args.dry_run).write_text(page)
        print(f"wrote {args.dry_run} ({len(page):,} bytes)")
        return
    if len(page) > MAX_BODY:
        sys.exit(
            f"artifact is {len(page):,} bytes, over {MAX_BODY:,}: crop the shots, "
            "lower --quality, or split them over two --name artifacts"
        )

    head = gh(f"repos/{args.repo}/pulls/{args.pr}")["head"]["sha"]
    art = gh(
        "-X", "PUT",
        f"repos/{args.repo}/pulls/{args.pr}/artifacts/{urllib.parse.quote(args.name, safe='')}",
        body={"type": "embedded_html", "body": page, "commit_oid": head},
    )
    print(f"published artifact #{art['number']} '{art['name']}' ({len(page):,} bytes) on {head[:7]}")
    print(f"https://github.com/{args.repo}/pull/{args.pr}/artifacts")


if __name__ == "__main__":
    main()
