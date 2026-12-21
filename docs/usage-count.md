# The anonymous usage count

Matty counts how many copies of it are in use, so the project knows whether
it is being used, on which platforms, and how fast people move to new
versions. GitHub's download counters can't tell that: they count every
retry, mirror and bot, and say nothing about whether an install is still
used a month later.

The count is built so that it can't identify anyone, even if the project
wanted to. It is on by default, says so in the app before the first count,
and is one switch to turn off.

## What is sent

At most once a UTC day, while Matty runs, it sends one request:

```
POST https://karyalabs.dev/matty/api/ping?v=1.0.1&os=linux&signed_in=1&week=1
```

| Field | Meaning |
| --- | --- |
| `v` | Matty's version. |
| `os` | `macos`, `windows`, `linux`, `web` or `ios`. |
| `signed_in` | Present when at least one Mattermost server is signed in, so an install that was only tried out can be told from one in use. |
| `new` | Present on an install's first count ever. |
| `week` | Present on its first count this week (weeks start on Monday, UTC). |
| `month` | Present on its first count this calendar month (UTC). |

That is the whole request. It has no body, no cookies and no identifier:
not an account, not a server address, not a random install ID. The User-Agent
is just `Matty` (a browser sends its own). Nothing about your messages,
channels, teams or people is ever sent.

Without an ID, the flags do the counting. Each install remembers two dates,
the first and the last day it counted itself, and works out the flags from
them. The Worker adds the flags to that day's totals, so:

- daily active installs = the day's count;
- weekly active installs = the week's `week` flags;
- monthly active installs = the month's `month` flags;
- new installs = the `new` flags.

Fedora counts its installed systems the same way (`countme`).

An install that updated from a version before the count is not counted as
new. Matty on the web keeps its dates in the browser's storage, so a cleared
browser counts as a new install.

## What is kept

The site's Cloudflare Worker (`site/worker.js`) adds each request to one row
per day, platform, version and signed-in, in a Durable Object. It does not
read or store the IP address, the User-Agent, or anything else about the
request, and keeps no logs. The totals are public at
[karyalabs.dev/matty/stats](https://karyalabs.dev/matty/stats#usage), as
`/matty/api/usage` (JSON).

Cloudflare carries the request and handles it under
[its own privacy policy](https://www.cloudflare.com/privacypolicy/).

## When nothing is sent

- **Settings › General › Privacy › Send an anonymous usage count** is off.
  The notice that shows once on first launch also has a **Turn off** button.
- `MATTY_NO_USAGE_COUNT` is set to anything other than empty or `0` in
  Matty's environment, or `DO_NOT_TRACK` is (the
  [Console Do Not Track](https://consoledonottrack.com) convention). The
  switch then shows as off and says which variable turned it off. An IT
  department can set either for everyone, for example in
  `/etc/environment` on Linux, as a system environment variable on Windows,
  or with `launchctl setenv` on macOS.
- The notice hasn't shown yet, or showed less than an hour ago. Matty saves
  the time it showed, so quitting and reopening doesn't shorten that hour.
- Debug builds, `MATTY_PREVIEW` runs, `matty --offline` and the web demo.

A count that fails (no network, a firewall) is not queued; it is tried again
an hour later, and a missed day only makes the count smaller.

## Where the code is

- `crates/matty-update/src/usage.rs`: the request, the flags, the dates and
  the hour after the notice.
- `crates/matty-app/src/usage.rs`: when it is sent, the notice.
- `site/worker.js` (`UsageCounter`) and `site/public/stats.js`: the counter
  and the public page.
