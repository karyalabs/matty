# Daily use on a real Mattermost team

Use this protocol for the [alpha week](https://github.com/karyalabs/matty/issues/181)
and the [beta crash watch](https://github.com/karyalabs/matty/issues/198).
The server and testers still need confirmation in
[#182](https://github.com/karyalabs/matty/issues/182). This page is a blank
record. Only actual days of use count.

## Before the first day

Get the team's approval to use its real server. Keep the address, account
details and roster private. Agree on a test channel and at least two consenting
testers who can exchange messages there. Keep the official client available
to check delivery and resume work if Matty fails.

Copy this table into the run issue. Use aliases and omit identifying details.

| Field | Record before starting |
| --- | --- |
| Server | Alias, Mattermost version, edition and sign-in method |
| People | Tester aliases and weekly triage owner |
| Build | Signed [release](https://github.com/karyalabs/matty/releases) link, channel, version, macOS version and architecture per tester |
| Window | Start date and time zone. Add the actual end date when finished |

## Each day

1. Use Matty for normal work. In the test channel, exchange a neutral
   message, a reply and a mention. Before opening the unread channel, check
   the badge against the official client for the same account. Opening it
   in either client can mark it read. Check that both agree after reading.
2. Leave a harmless draft, switch channels and return. Check it again
   after relaunch. After a reconnect, confirm the other tester sees each
   sent message once. Verify delivery before retrying an uncertain send.
3. Record one row per tester per day, including any build change. Mark
   missing checks explicitly. Report every problem, even a small one.

| Date | Tester | Build | Delivery, drafts and unreads | Crashes or gaps | Issue links |
| --- | --- | --- | --- | --- | --- |
| | | | | | |

## Report safely

Use **Help → Report a problem**. This opens the public GitHub bug form
with version, system and scrubbed diagnostics in the URL. If team policy
precludes sharing diagnostics, use the [blank bug form](https://github.com/karyalabs/matty/issues/new?template=bug.yml)
instead. Describe steps, expected and actual behavior, and frequency.
Review every field before submitting. Remove names, addresses, credentials,
message text and local paths. Never attach raw logs or workspace captures.

On desktop, a Rust panic can leave a local text report in **Help → Open
logs folder**. On next launch, **Report…** opens a prefilled form and
**Not now** dismisses the prompt. If there's no prompt, file manually.
The [local capture opt-in and minidump decision](https://github.com/karyalabs/matty/issues/182)
is still open. An injected panic belongs in an isolated debug session
([#200](https://github.com/karyalabs/matty/issues/200)), away from real work.

## Triage and finish

- **Immediately** flag a crash, lost data or incorrect unread state to the
  triage owner. Stop any risky workflow. Record the issue, affected build,
  fix, regression test and retest result in [#200](https://github.com/karyalabs/matty/issues/200).
- **Weekly** review every report, assign an owner and target M1 beta or
  later. Use `dogfood` and, as appropriate, `crash`, `data-loss` or
  `wrong-unread` labels where available. Until labels exist, track those
  categories alongside issue links in the run log.
- **Alpha** requires at least two people using the signed alpha daily for
  seven consecutive days. If data loss or wrong unreads occur, preserve
  the failed run, ship the fixes and start a fresh week. Record dates,
  versions and triage links in [#181](https://github.com/karyalabs/matty/issues/181).
- **Beta** requires 14 consecutive days of beta use with zero open crash
  issues. Check all open bug reports daily, including unlabeled ones.
  Record the count and issue links even if a crash is fixed the same day.
  Restart the count after the last open crash closes.
- On the signed beta, run [First minutes](journeys/first-minutes.md) and
  [M1 sessions A–D](journeys/m1-alpha.md), including the beta additions,
  keyboard, IME and VoiceOver. Use the [seeded server](dev-server.md)
  for scripted checks. Link sanitized per-step evidence in
  [#201](https://github.com/karyalabs/matty/issues/201). Keep regressions
  open until verified.

In [#198](https://github.com/karyalabs/matty/issues/198), record the beta
dates, builds, daily crash counts and journey results separately from the
[server compatibility run](https://github.com/karyalabs/matty/actions/runs/49133005236).
A passing matrix alone cannot establish crash-free use.
