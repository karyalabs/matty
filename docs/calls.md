# Calls

Matty can start, join and leave Mattermost's audio calls: mute, see who is in
the call and who talks, and be rung in direct and group messages. No video,
recording or host controls. Seeing or sharing a screen happens in the
browser: the call bar says who shares and opens the call there.

The desktop app has them on macOS, Windows and Linux. The web build never has:
`calls_web.rs` stands in.

What a server needs: the Calls plugin, version 1, which comes with every
Mattermost release up to 12.2, turned on for everyone (in its test mode only
admins can start a call). Without a license Mattermost allows calls in direct
messages only.

## Parts

| Where | What |
| --- | --- |
| `matty-api` | The plugin's REST calls and events, and binary (MessagePack) WebSocket requests. |
| `matty-calls` | One call: signalling, media, reconnecting. No GPUI. Behind `transport::Transport`, so Calls 2 (LiveKit) can be a second transport. |
| `matty-sync` | Which channels have a call, kept from the WebSocket's events. Only after the app asks (`CallsCommand::Follow`). |
| `matty-app` | `calls.rs`: the call bar, people, header button, a call's post. `main_window/calls.rs`: ringing, how a call ended, Settings. |

The call bar changes all the time: the clock every second, and whoever starts
or stops talking. A view that draws again takes with it every view it is in,
so the sidebar (or the header, while the sidebar is hidden) only keeps a
`calls::Room` free and the window draws the bar over it.
`main_window/redraw_tests.rs` checks that nothing else draws.

A call has a thread of its own ("matty-call") with its own runtime,
WebSocket and media engine, all gone when it ends. With no call there is no
audio thread, socket or timer; following the calls costs three requests per
connection and otherwise reads events the app's WebSocket gets anyway. One
exception: on Linux the first call leaves an idle connection to the sound
server, with its thread, for the next one, because the library would leave
another behind for each it opened.

A direct call rings: a card, a sound every three seconds for half a minute,
and a notification while Matty is in the background. The call's post does not
notify too: it waits 2.5 seconds for the ring, and shows only if none came.
Where nothing can ring (Settings, Do not disturb, a server without ringing) it
does not wait.

## The engine

`media.rs` says what a call asks of its media, and `media/` does it in Rust
alone, so a build downloads no prebuilt library:

| Part | With | What |
| --- | --- | --- |
| `peer.rs` | [str0m] | WebRTC: ICE, DTLS, SRTP, the data channel. |
| `voices.rs` | [neteq], [ropus] | Each voice: late and lost packets evened out, then Opus decoded. |
| `sound.rs` | [sonora], [ropus] | The microphone: echo and noise taken out, level evened, Opus encoded. |
| `devices.rs` | [cpal] | The devices, and following them as they come, go and change. |
| `engine.rs` | | The sockets, and the threads the others run on. |

NetEq and Sonora are ports of WebRTC's own code. All are under MIT, Apache or
BSD licenses.

- **Linux.** Building needs ALSA's development files (`libasound2-dev`;
  `scripts/ci/alsa-dev` fetches them in CI), and the app needs
  `libasound.so.2`, which desktops have. Sound goes to PulseAudio, or
  PipeWire in its place, and to ALSA where there is neither.
- **Windows.** The default is the default *communications* device, which is the
  headset where someone chose one for calls.
- **macOS.** Releases use the hardened runtime, so the app needs the
  `com.apple.security.device.audio-input` entitlement
  (`packaging/macos/app.entitlements.plist`), and the text of its permission
  question is in `Info.plist.in`.

**Devices that fail.** Each device opens and closes on a thread of its own,
since a sound server that hangs keeps whoever asks it waiting. One that does
not answer in eight seconds counts as missing and is tried again after three,
up to three times; the call goes on without it. A stream that runs but brings no sound for five
seconds is opened again: the Linux library says nothing when its server dies.

**Networks.** Sound goes over UDP to the port the server names (8443 unless
changed). Where that has not connected after two seconds, Matty also tries TCP
to the same port. TURN servers are not used yet, so a network that blocks the
port altogether has no calls.

[str0m]: https://crates.io/crates/str0m
[ropus]: https://crates.io/crates/ropus
[neteq]: https://crates.io/crates/neteq
[sonora]: https://crates.io/crates/sonora
[cpal]: https://crates.io/crates/cpal

## Trying it

`MATTY_CALLS=1 scripts/dev-server up` sets up a server with calls
(`docs/dev-server.md`). Then, without touching a sound device:

- `cargo run -p matty-calls --example join -- --channel <id>`
  joins a call with a test tone, and prints what happens. `--cut 10` takes
  the server away for a few seconds. `--devices` lists the devices, two of
  which `--microphone` and `--speakers` take in place of the tone.
- `MATTY_CALLS_AUDIO=synthetic` makes Matty itself send the tone and play
  nothing.
- `MATTY_PREVIEW=call`, `call-share`, `call-offer` and `call-ring` show the
  interface with sample people, without a server. More words can follow, in
  any order: `quiet`, `two` or `three` people talking, `many` (eight people),
  `long` (names), `unmuted`, `notice` (told of talking while muted), and `own`
  with `share` (the user shares, from another device). So
  `call-offer-many` is a call of eight in the channel.

The other side can be Mattermost's web app in a browser. The SFU decides who
is talking from how the level varies, so a steady tone never counts as talk;
the test tone comes and goes for that reason.

## Talking while muted

Muted, nothing is encoded or sent. The microphone stays open though, so that
`speech.rs` can look five times a second at how loud it is and say when the
user seems to talk. It reads loudness only. No audio is kept and none is sent,
which `a_muted_voice_is_measured_here_and_never_sent` checks between two real
connections.

- About half a second of sound counts, 10 dB over the room and louder than
  -40 dBFS. A click or a cough is too short.
- Nothing counts while someone else is heard, whose voice may come back from
  the speakers, or just after a key is pressed in Matty.
- It is said at most every 30 seconds.
- Loudness cannot tell a voice from steady typing in another app.

The system's own microphone light stays on while muted for this. Settings can
turn it off (`Options::notice_talking`), and then muting closes the
microphone.

## The protocol (Calls 1.x)

From Mattermost's Apache-2.0 mobile app and from watching the web app talk to
a development server. The plugin, `rtcd` and `calls-common` are AGPL-3.0: do
not copy or translate their code into Matty.

**REST**, under `/plugins/com.mattermost.calls`: `version` (2.0 and up is
LiveKit, which Matty says it cannot join yet), `config`,
`channels?mobilev2=true`, `{channel}?mobilev2=true`, `turn-credentials` when
the config asks for them, and `calls/{channel}/dismiss-notification`.

**The call's WebSocket** is a second connection to `/api/v4/websocket`. The
`connection_id` of its first `hello` is the session id for the whole call.
Requests are `custom_com.mattermost.calls_` and a type:

1. `join {channelID, threadID}`. This *starts* a call when none is going on,
   and rings for it, so Matty asks right before whether the call it means to
   join, now or again after a loss, still exists.
2. The server answers with a `join` event (or `error`).
3. `sdp`: the client offers, once. The description is JSON, zlib-compressed,
   sent as bytes in a MessagePack binary frame, because the server drops a
   client that sends more than 8 KB.
4. `signal` events bring the answer, candidates, and later the server's own
   offers as people come and go; each is answered with `sdp`. `ice` sends
   candidates, as a JSON string.
5. `mute`, `unmute`, `leave`.

**Reconnecting.** The server keeps a session for 10 seconds. The new socket
names the old `connection_id` and `sequence_number`, then sends `reconnect
{channelID, originalConnID, prevConnID}`. A resumed socket opens without a
word, so Matty waits for the answer to a `ping` before it counts as back.
When that fails, Matty joins the call again as a new session, and gives up
after a minute. A socket that comes back says nothing about the sound, which
has a connection of its own: Matty shows "Reconnecting" until both are there,
and joins again when only the sound stays away or the server has dropped the
session. A call lost five times, each time soon after joining it, is given up.
The user alone in a call comes back without leaving first, which would end it.
Leaving without a socket opens one to say so, or the others would see
the user for ten more seconds.

**Screen sharing.** `user_screen_on` and `user_screen_off` name the
connection that shares, and the call's state has it as
`screen_sharing_session_id`. The web app joins by itself when a channel's
address ends in `?join_call=true`. After "View" or "Open in browser", Matty stays in
the call until another connection of the user's joins, then leaves, so
nobody hears everything twice; it stops waiting after two minutes.

**Who hears what.** Everyone in a channel gets `call_start`, `user_joined`
and `user_left`; only people in the call get mute, voice and screen events. When the
last person leaves there is no `call_end`: a call with nobody in it is over.

## Not there yet

- TURN servers, and Calls 2, which moves the media to a LiveKit server and
  speaks another protocol. No Mattermost release comes with it so far.
- Seeing a shared screen in Matty, reactions, raised hands, host controls,
  recordings and captions.
- Tried by ear on real machines: echo with open speakers, Bluetooth headsets
  and long calls.
