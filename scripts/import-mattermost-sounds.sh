#!/usr/bin/env bash
# Converts the Mattermost desktop app's notification sounds into
# crates/matty-notify/assets/sounds (see NOTICE): mono Ogg Vorbis for Linux
# and mono 16-bit PCM WAV for Windows and macOS, at the source's 44.1 kHz.
# A stereo source is averaged to mono, so it plays as loud as in Mattermost.
# With --check it converts nothing and fails unless each file's mean and
# peak volume are within 0.3 dB of its source's. Needs curl and ffmpeg.
set -euo pipefail

commit=32e6ecf939dc148a385478677924bd5411471a28
names=(bing crackle down hello ripple upstairs)
out="$(cd "$(dirname "$0")/.." && pwd)/crates/matty-notify/assets/sounds"
src=$(mktemp -d)
trap 'rm -rf "$src"' EXIT

# "mean peak" of a file in dBFS, as ffmpeg's volumedetect measures them.
levels() {
    ffmpeg -hide_banner -nostats -i "$1" -af volumedetect -f null - 2>&1 |
        awk '/mean_volume/ { mean = $5 } /max_volume/ { peak = $5 } END { print mean, peak }'
}

failed=0
for name in "${names[@]}"; do
    curl -sfL -o "$src/$name.mp3" \
        "https://raw.githubusercontent.com/mattermost/desktop/$commit/src/assets/sounds/$name.mp3"
    if [[ ${1:-} != --check ]]; then
        mono=()
        channels=$(ffprobe -v error -show_entries stream=channels -of csv=p=0 "$src/$name.mp3")
        [[ ${channels%,} == 2 ]] && mono=(-af 'pan=mono|c0=0.5*c0+0.5*c1')
        common=(-v error -y -i "$src/$name.mp3" "${mono[@]}" -map_metadata -1 -fflags +bitexact)
        ffmpeg "${common[@]}" -c:a libvorbis -q:a 8 "$out/$name.ogg"
        ffmpeg "${common[@]}" -flags +bitexact -c:a pcm_s16le "$out/$name.wav"
    fi
    read -r mean peak <<<"$(levels "$src/$name.mp3")"
    for file in "$out/$name.ogg" "$out/$name.wav"; do
        read -r m p <<<"$(levels "$file")"
        if awk -v a="$mean" -v b="$m" -v c="$peak" -v d="$p" \
            'BEGIN { exit !((a - b) ^ 2 <= 0.09 && (c - d) ^ 2 <= 0.09) }'; then
            echo "ok: $(basename "$file") $m / $p dB (source $mean / $peak)"
        else
            echo "error: $(basename "$file") $m / $p dB, source $mean / $peak" >&2
            failed=1
        fi
    done
done
exit "$failed"
