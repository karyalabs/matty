#!/bin/sh
# Writes Matty's config.json from the container's environment
# (docs/self-hosting.md) before nginx starts:
#
#   MATTY_SERVER       the Mattermost server, such as https://chat.example.com
#   MATTY_USAGE_COUNT  "off" stops the anonymous usage count for everyone
set -eu

usage_count=true
case "${MATTY_USAGE_COUNT:-on}" in
    off | false | no | 0) usage_count=false ;;
    on | true | yes | 1) ;;
    *)
        echo "MATTY_USAGE_COUNT is on or off, not '$MATTY_USAGE_COUNT'" >&2
        exit 1
        ;;
esac

server="${MATTY_SERVER:-}"
case "$server" in
    *[\"\'\\[:space:]]*)
        echo "MATTY_SERVER has a quote, a space or a backslash in it: $server" >&2
        exit 1
        ;;
esac
# An address without https:// in front means the same, as it does in the app.
case "$server" in
    "" | https://?* | http://?*) ;;
    *://* | /*)
        echo "MATTY_SERVER is the server's address, such as https://chat.example.com, not '$server'" >&2
        exit 1
        ;;
    *) server="https://$server" ;;
esac

printf '{"server": "%s", "usage_count": %s}\n' "$server" "$usage_count" > /tmp/matty-config.json
