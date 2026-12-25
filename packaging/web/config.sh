#!/bin/sh
# Writes Matty's config.json from the container's environment
# (docs/self-hosting.md) before nginx starts:
#
#   MATTY_SERVER          the Mattermost server, such as https://chat.example.com
#   MATTY_USAGE_COUNT     "off" stops the anonymous usage count for everyone
#   MATTY_SAVED_MESSAGES  "off" keeps no messages in people's browsers
set -eu

# Prints true or false for the setting $1, whose value is $2.
on_or_off() {
    case "${2:-on}" in
        off | false | no | 0) echo false ;;
        on | true | yes | 1) echo true ;;
        *)
            echo "$1 is on or off, not '$2'" >&2
            exit 1
            ;;
    esac
}
usage_count=$(on_or_off MATTY_USAGE_COUNT "${MATTY_USAGE_COUNT:-}")
saved_messages=$(on_or_off MATTY_SAVED_MESSAGES "${MATTY_SAVED_MESSAGES:-}")

server="${MATTY_SERVER:-}"
case "$server" in
    "" | https://* | http://*) ;;
    *)
        echo "MATTY_SERVER is the server's full address, such as https://chat.example.com, not '$server'" >&2
        exit 1
        ;;
esac
case "$server" in
    *[\"\\[:space:]]*)
        echo "MATTY_SERVER has a character an address can't have: '$server'" >&2
        exit 1
        ;;
esac

printf '{"server": "%s", "usage_count": %s, "saved_messages": %s}\n' \
    "$server" "$usage_count" "$saved_messages" > /tmp/matty-config.json
