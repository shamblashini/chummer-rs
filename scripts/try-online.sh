#!/usr/bin/env bash
# Try online campaigns on one machine: a local authority server, a GM app
# and a player app, each with its own profile (device key and settings).
#
#   scripts/try-online.sh          # set up (first run) and start everything
#   scripts/try-online.sh reset    # delete the test folder and start fresh
#
# Nothing in your own config folders is used or changed. Everything lives
# in $TRY (default ~/.cache/chummer-rs-try). Ctrl+C stops it all.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
TRY=${TRY:-$HOME/.cache/chummer-rs-try}
BIN=$ROOT/target/release
PORT=${PORT:-7471}

if [ "${1:-}" = reset ]; then
    rm -rf "$TRY"
fi

cargo build --release --manifest-path "$ROOT/Cargo.toml" \
    -p chummer-gui -p chummer-cli -p chummer-authority

mkdir -p "$TRY/server" "$TRY/gm/config" "$TRY/gm/data" "$TRY/player/config" "$TRY/player/data"

# 1. The server. Its log names the setup key.
"$BIN/chummer-authority" serve --listen "127.0.0.1:$PORT" --data "$TRY/server" --setup-key try-online > "$TRY/server.log" 2>&1 &
SERVER=$!
PIDS=($SERVER)
trap 'kill "${PIDS[@]}" 2>/dev/null; wait 2>/dev/null' EXIT INT TERM
for _ in $(seq 1 100); do
    curl -fsS "http://127.0.0.1:$PORT/health" >/dev/null 2>&1 && break
    sleep 0.2
done

# 2. One profile each (the app's folder is chummer-rs-dev for a local
#    build; both names are written so any channel finds it).
for who in gm player; do
    name=$([ $who = gm ] && echo "GM" || echo "Player")
    for app in chummer-rs chummer-rs-dev chummer-rs-delta; do
        mkdir -p "$TRY/$who/config/$app"
        cat > "$TRY/$who/config/$app/online.json" <<EOF
{"name": "$name"}
EOF
    done
done

# 3. A demo campaign (first run only).
camp="$TRY/gm/Demo.chummercampaign"
if [ ! -e "$camp" ]; then
    fx="$ROOT/crates/chummer-core/tests/fixtures"
    "$BIN/chummer-cli" campaign new "$camp" "Demo Run"
    "$BIN/chummer-cli" campaign add "$camp" "$fx/Soma (Career).chum5"
    "$BIN/chummer-cli" campaign add "$camp" "$fx/Munin_Career.chum5"
    "$BIN/chummer-cli" campaign add "$camp" "$fx/Gangerbean.chum5" --kind Enemy --copies 3 --group Halloweeners
fi

run() {
    local who=$1; shift
    XDG_CONFIG_HOME="$TRY/$who/config" XDG_DATA_HOME="$TRY/$who/data" \
        "$BIN/chummer-rs" "$@" > "$TRY/$who/app.log" 2>&1 &
    PIDS+=($!)
}
run gm "$camp"
run player

cat <<EOF

Running: an authority server (http://127.0.0.1:$PORT, setup key "try-online"),
the GM app and the player app. The GM app has "Demo Run" open.

  GM:     Tools → Online Settings → Your servers: address
          http://127.0.0.1:$PORT, setup key try-online, Add server.
  GM:     GM screen → right drawer → Players → Put online… → the server.
  GM:     New invite… (character: Soma) → Create link → Copy.
  Player: File → Join Campaign…, paste the link, enter a name, Join.
  Player: Home → Campaigns → open Soma (Play → Campaign chat).

Then edit on either side and watch the other, the Activity tab and
History (Back to this). In the GM's chat: /r 3d6 + 2, /sr 8, and
/rr Soma Agility (Tab completes); the player rolls it from the card.

Logs and files: $TRY
Press Ctrl+C here to stop everything.
EOF
wait "$SERVER"
