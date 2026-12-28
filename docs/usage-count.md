# The anonymous usage count

Matty counts how many copies of it are in use, so the project knows whether
it is being used, on which platforms, and how fast people move to new
versions. GitHub's download counters can't tell that: they count every
retry, mirror and bot, and say nothing about whether an install is still
used a month later.

The count carries nothing that identifies anyone. It is on by default, is
mentioned on the welcome screen and in the release notes, and is one switch
to turn off.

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
- new installs = the `new` flags;
- installs counted so far = the `month` flags of the first month
  (December 2026), then the `new` flags of every day after it.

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

One day was corrected by hand: on 25 December 2026 about 124 of the 129
counts from Linux 1.3.0 were our own test runs. We found them by time and
address in Cloudflare's request log, which the counter itself never reads.
The stats show 5 (3 of them new, at most), and the Durable Object keeps the
row as it was counted in `usage_counted`.

Cloudflare carries the request and handles it under
[its own privacy policy](https://www.cloudflare.com/privacypolicy/).

## When nothing is sent

- **Settings › General › Privacy › Anonymous usage count** is off. Importing
  a settings file never turns it back on.
- `MATTY_NO_USAGE_COUNT` is set to anything other than empty or `0` in
  Matty's environment, or `DO_NOT_TRACK` is (the
  [Console Do Not Track](https://consoledonottrack.com) convention). The
  switch then shows as off and says which variable turned it off. An IT
  department can set either for everyone, for example in
  `/etc/environment` on Linux, as a system environment variable on Windows,
  or with `launchctl setenv` on macOS.
- `MATTY_BENCH_SESSION_FILE` or `MATTY_PERF_LOG` is set, which only our own
  test and measuring runs do. Each run often starts from a copy of a
  signed-in home, and every copy would count as a new install. A release
  from before this check needs `MATTY_NO_USAGE_COUNT=1` in such a run.
- On the web, the browser asks sites not to track: it sends
  [Global Privacy Control](https://www.w3.org/TR/gpc/)
  (`navigator.globalPrivacyControl`), or the older Do Not Track
  (`navigator.doNotTrack`), which is discontinued but which some browsers
  still offer. The switch shows as off and names the one that turned it off.
  The Worker also drops a count that arrives with either signal
  (`Sec-GPC: 1`, `DNT: 1`), from a web version that didn't check yet.
  Some browsers, such as Brave, send Global Privacy Control from the start,
  so Matty in them is never counted.
- Whoever hosts a copy of Matty on the web turned it off there for everyone
  ([self-hosting.md](self-hosting.md#settings)). The switch then shows as off
  and says so, and the welcome screen leaves the count out.
- Less than an hour has passed since the person was told: on the
  welcome screen for a new install (shown after the first sign-in),
  or, for an install that updates into counting, its first launch of the
  new version, whose release notes say so. Matty saves that time, so
  quitting and reopening doesn't shorten the hour. An install that never
  signs in never sees the welcome screen and is never counted.
- Debug builds, `MATTY_PREVIEW` runs, `matty --offline` and the web demo.

The web app and the demo also count their openings, separately and without
any of the above ([below](#openings-of-the-web-app-and-the-demo)).

A count that fails (no network, a firewall) is not queued; it is tried again
an hour later, and a missed day only makes the count smaller.

## Openings of the web app and the demo

The count above starts after signing in, so it never sees someone who tries
the demo or opens the web app without a server to use. For those, the page
(`crates/matty-web/web/index.html`) sends one request each time it opens:

```
POST https://karyalabs.dev/matty/api/open?page=demo
```

`page` is `app` or `demo`. The Worker adds one to the day's total for that
page, and keeps requests that look automated (judged from the User-Agent,
which it doesn't keep) in a total of their own. It counts openings, not
people: someone who opens the demo five times counts five times. The totals
are public as `/matty/api/opens` and on the
[stats page](https://karyalabs.dev/matty/stats#web).

Nothing is sent when the browser asks not to be tracked, when the anonymous
usage count is off in Settings, or from any other address, such as a local
or self-hosted build.

## Where the code is

- `crates/matty-update/src/usage.rs`: the request, the flags, the dates and
  the hour after being told.
- `crates/matty-app/src/usage.rs`: when it is sent; `welcome.rs` starts
  the hour.
- `site/worker.js` (`UsageCounter`) and `site/public/stats.js`: the counter
  and the public page.
