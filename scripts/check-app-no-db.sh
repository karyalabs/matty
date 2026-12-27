#!/usr/bin/env bash
# Fails when matty-app depends on the database directly (PLAN §6.2): the
# SQLite connection lives on the sync thread, so the app reaches the cache
# only through matty-sync's snapshots. Also fails when matty-model, the rules
# every app shares, depends on it at all.
set -euo pipefail

direct=$(cargo tree --locked -p matty-app -e normal --depth 1 --prefix none | tail -n +2)
if grep -Eq '^(rusqlite|matty-store|libsqlite3-sys) ' <<<"$direct"; then
    echo "error: matty-app depends on the database directly:" >&2
    grep -E '^(rusqlite|matty-store|libsqlite3-sys) ' <<<"$direct" >&2
    exit 1
fi
echo "ok: matty-app reaches the database only through matty-sync"

model=$(cargo tree --locked -p matty-model -e normal --prefix none)
if grep -E '^(rusqlite|matty-store|matty-sync|libsqlite3-sys) ' <<<"$model" >&2; then
    echo "error: matty-model depends on the database or the sync engine (above)" >&2
    exit 1
fi
echo "ok: matty-model has no database"
