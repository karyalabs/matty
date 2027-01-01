#!/usr/bin/env python3
"""Says whether a change can reach what check.yml's macos job builds and tests:
"true", or "false" when every file is in a place that no crate reads.

    git diff --name-only --no-renames HEAD^1 HEAD | scripts/ci/touches-desktop.py

Anything not listed here counts as "true". test_touches_desktop.py fails when a
crate starts to read a file this says "false" to."""

import re
import sys

ELSEWHERE = re.compile(r"""
    (apps/mobile        # the phone app's Dart side (mobile.yml); its Rust is in crates/
    |site               # the website (site.yml)
    |server-plugin      # Go (server-plugin.yml)
    |push-relay         # JavaScript (server-plugin.yml)
    |scripts/design-doc
    |docs
    |\.agents|\.claude
    )/.
    |[^/]+\.md$         # README.md, CHANGELOG.md, ...
""", re.X)
# Tests read these.
READ = {"docs/accessibility/contrast.md", "docs/markdown-deviations.md"}


def touches(files):
    return not files or any(file in READ or not ELSEWHERE.match(file) for file in files)


if __name__ == "__main__":
    print("true" if touches(sys.stdin.read().splitlines()) else "false")
