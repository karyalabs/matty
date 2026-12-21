#!/usr/bin/env python3
"""Credit each change in GitHub's generated release notes to who wrote it.

    gh api repos/OWNER/REPO/releases/generate-notes -f tag_name=v1.0.1 --jq .body |
      python3 scripts/release-credits.py OWNER/REPO

GitHub credits a pull request to whoever opened it. Claude opens its pull
requests with the owner's account, and carries contributors' commits over
when their own branch can't be updated, so the owner was credited for work
they didn't write (1.0.0). This credits the commit authors instead, in the
order they first appear; Claude's commits read as "Claude". A pull request
by a bot stays credited to the bot. Needs `gh` signed in.
"""
import re
import subprocess
import sys

LINE = re.compile(r"^(\* .+) by (@\S+(?:, @\S+)*(?: and @\S+)?) in (https://github\.com/[^/]+/[^/]+/pull/(\d+))$")
# Commits by noreply@anthropic.com belong to the "claude" account; say the
# name instead of @-mentioning that account.
CLAUDE = "claude"


def commit_authors(repo, number):
    logins = subprocess.check_output(
        ["gh", "api", "--paginate", f"repos/{repo}/pulls/{number}/commits?per_page=100",
         "--jq", ".[] | .author.login // empty"],
        text=True,
    ).split()
    return list(dict.fromkeys(logins))


def credit(authors):
    names = ["Claude" if login == CLAUDE else f"@{login}" for login in authors]
    # Contributors first, Claude last.
    names.sort(key=lambda name: name == "Claude")
    if len(names) == 1:
        return names[0]
    return ", ".join(names[:-1]) + " and " + names[-1]


def main():
    repo = sys.argv[1]
    for line in sys.stdin.read().splitlines():
        match = LINE.match(line)
        if match and "[bot]" not in match.group(2):
            authors = [login for login in commit_authors(repo, match.group(4)) if "[bot]" not in login]
            if authors:
                line = f"{match.group(1)} by {credit(authors)} in {match.group(3)}"
        print(line)


if __name__ == "__main__":
    main()
