#!/usr/bin/env bash
# Update the published 1.0 to a new build the way a user does, with the app open.
#
#   .github/scripts/update-linux.sh deb|appimage|rpm <new package>
#
# Checks that the settings, the window's place and the saved key survive, that
# the new version can read that key, that one copy is left, and that an older
# package is not put over a newer version.
#
# Needs what smoke-linux.sh needs, plus secret-tool, jq and curl.
set -euo pipefail

KIND="${1:?deb|appimage|rpm}"
NEW="$(realpath "${2:?package path}")"
cd "$(dirname "$0")/../.."
INSTALL="$PWD/installers/install.sh"
SUDO=""
[ "$(id -u)" = 0 ] || SUDO=sudo
FAILS=0
pass() { echo "PASS [update $KIND] $*"; }
fail() { echo "FAIL [update $KIND] $*"; FAILS=$((FAILS + 1)); }
is() { if [ "$2" = "$3" ]; then pass "$1: $2"; else fail "$1: '$2', wanted '$3'"; fi; }

# The files of the published release, and their checksums from its list.
RELEASE=https://github.com/AlveeeRahman/mr-usage/releases/download/v1.0.0
case "$KIND" in
  deb) OLD=Mr.Usage_1.0.0_amd64.deb FLAGS="" BIN=/usr/bin/mr-usage ;;
  rpm) OLD=Mr.Usage-1.0.0-1.x86_64.rpm FLAGS="" BIN=/usr/bin/mr-usage ;;
  appimage) OLD=Mr.Usage_1.0.0_amd64.AppImage FLAGS=--appimage ;;
  *) echo "unknown kind $KIND"; exit 2 ;;
esac
SANDBOX="$(mktemp -d)"
export HOME="$SANDBOX/home" XDG_CONFIG_HOME="$SANDBOX/home/.config" XDG_DATA_HOME="$SANDBOX/home/.local/share" \
  XDG_CACHE_HOME="$SANDBOX/home/.cache" XDG_RUNTIME_DIR="$SANDBOX/run" DISPLAY=:96
mkdir -p "$HOME" "$XDG_RUNTIME_DIR" "$SANDBOX/old" "$SANDBOX/new"
chmod 700 "$XDG_RUNTIME_DIR"
[ "$KIND" != appimage ] || BIN="$HOME/.local/bin/mr-usage"
curl --proto '=https' -fsSL -o "$SANDBOX/old/$OLD" "$RELEASE/$OLD"
curl --proto '=https' -fsSL -o "$SANDBOX/old/SHA256SUMS.txt" "$RELEASE/SHA256SUMS.txt"
cp "$NEW" "$SANDBOX/new/"
(cd "$SANDBOX/new" && sha256sum -- * >SHA256SUMS.txt.tmp && mv SHA256SUMS.txt.tmp SHA256SUMS.txt)

Xvfb :96 -screen 0 1280x900x24 >/dev/null 2>&1 &
XVFB=$!
sleep 1
openbox >/dev/null 2>&1 &
WM=$!
trap 'app | xargs -r kill -TERM; sleep 1; kill "$WM" "$XVFB" 2>/dev/null || true; rm -rf "$SANDBOX"' EXIT
eval "$(dbus-launch --sh-syntax)"
echo -n "update-only-password" | gnome-keyring-daemon --unlock --components=secrets >/dev/null

SETTINGS="$XDG_CONFIG_HOME/io.github.alveeerahman.mr-usage/settings.json"
window() { xdotool search --name '^Mr\. Usage$' 2>/dev/null | head -n1 || true; }
# The app itself. An AppImage has a second process of the same name. The app
# hides its own path. Root reads it anyway, except in the container of the .rpm
# run, where there is no second process and a hidden path is the app.
program() { $SUDO readlink "/proc/$1/exe" 2>/dev/null || { [ "$KIND" != rpm ] || echo "/usr/bin/mr-usage"; }; }
app() { for pid in $(pgrep -x mr-usage || true); do case "$(program "$pid")" in */usr/bin/mr-usage*) echo "$pid" ;; esac; done; }
copies() { app | wc -l; }
start() {
  nohup "$BIN" >>"$SANDBOX/app.log" 2>&1 </dev/null &
  wait_open
}
wait_open() {
  for _ in $(seq 1 60); do [ -n "$(window)" ] && { sleep 3; return; }; sleep 0.5; done
  fail "the window did not open"; cat "$SANDBOX/app.log"
}
stop() {
  app | xargs -r kill -TERM
  for _ in $(seq 1 100); do [ "$(copies)" = 0 ] && return; sleep 0.1; done
  fail "the app did not stop"
}
place() { xdotool getwindowgeometry --shell "$(window)" | grep -E '^(X|Y|WIDTH|HEIGHT)=' | paste -sd' '; }
key() { secret-tool lookup service mr-usage username "${1:-serpapi}"; }

# --- a 1.0 in use: a saved key, every setting changed, the window moved ---
# shellcheck disable=SC2086
sh "$INSTALL" $FLAGS --from "$SANDBOX/old" >"$SANDBOX/install-old.log" 2>&1 || { cat "$SANDBOX/install-old.log"; exit 1; }
is "1.0 is installed" "$("$BIN" --version)" "mr-usage 1.0.0"
KEY="update-$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')"
printf %s "$KEY" | secret-tool store --label "mr-usage" service mr-usage username serpapi target default
# 1.0 had xAI, and later versions do not.
printf %s "left-over" | secret-tool store --label "mr-usage" service mr-usage username xai target default
mkdir -p "$(dirname "$SETTINGS")"
cat >"$SETTINGS" <<'JSON'
{"pollIntervalSecs":900,"enabled":["serpapi","xai"],"theme":"dark","pinned":["tavily","xai","serpapi"],"collapsed":["tavily","xai"],
 "view":"pinned","providerConfig":{"azurequantum":"kept/as/typed","xai":"team"},"window":{"x":90,"y":70,"width":700,"height":620,"maximized":false}}
JSON
start
xdotool windowmove "$(window)" 210 130
sleep 1
before_place="$(place)"
before_pid="$(app | head -n1)"
[ -n "$before_pid" ] || fail "1.0 is not running before the update"

# --- the update, with 1.0 still open ---
# shellcheck disable=SC2086
sh "$INSTALL" --from "$SANDBOX/new" >"$SANDBOX/install-new.log" 2>&1 || { cat "$SANDBOX/install-new.log"; fail "the update did not finish"; }
grep -q "1.0 is installed. Your settings and keys stay." "$SANDBOX/install-new.log" && pass "the script says it updates" || { fail "no word of the update"; cat "$SANDBOX/install-new.log"; }
want="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml)"
is "the new version is installed" "$("$BIN" --version)" "mr-usage $want"
if [ "$(id -u)" = 0 ]; then start; else wait_open; fi
is "one copy runs" "$(copies)" 1
now_pid="$(app | head -n1)"
exe="$(program "$now_pid")"
[ -n "$now_pid" ] && [ "$now_pid" != "$before_pid" ] && [[ "$exe" != *"(deleted)"* ]] && pass "and it is the new program" || fail "the old program is still running: $now_pid $exe"
is "the window is where it was" "$(place)" "$before_place"
is "the key is unchanged" "$(key)" "$KEY"
is "the key of a provider that left is gone" "$(key xai || true)" ""
stop
grep -i -E 'bus error|panic' "$SANDBOX/app.log" && fail "the app crashed"
is "every setting is unchanged" "$(jq -Sc 'del(.window)' "$SETTINGS")" \
  '{"alerts":"off","collapsed":["tavily"],"enabled":["serpapi"],"pinned":["tavily","serpapi"],"pollIntervalSecs":900,"providerConfig":{"azurequantum":"kept/as/typed"},"theme":"dark","tourSeen":false,"view":"pinned"}'
# With nothing enabled, a start turns on the providers whose key it can read.
jq '.enabled = []' "$SETTINGS" >"$SANDBOX/s.json" && cat "$SANDBOX/s.json" >"$SETTINGS"
start
is "the new version reads the old key" "$(jq -c .enabled "$SETTINGS")" '["serpapi"]'

# --- installs left ---
found=0
for path in /usr/bin/mr-usage "$HOME/.local/bin/mr-usage"; do [ ! -e "$path" ] || found=$((found + 1)); done
is "one copy is installed" "$found" 1

# --- an older package over the newer version ---
code=0
sh "$INSTALL" --from "$SANDBOX/old" >"$SANDBOX/back.log" 2>&1 || code=$?
[ "$code" = 1 ] && grep -q "is older. Nothing was changed" "$SANDBOX/back.log" && pass "an older package is refused" || { fail "older package: exit $code"; cat "$SANDBOX/back.log"; }
is "the version stays" "$("$BIN" --version)" "mr-usage $want"
is "and the app stays open" "$(copies)" 1

sh "$INSTALL" --uninstall >"$SANDBOX/uninstall.log" 2>&1 || { fail "uninstall"; cat "$SANDBOX/uninstall.log"; }
[ -z "$(key || true)" ] && pass "uninstalling removes the key" || fail "the key is still there"
kill "$DBUS_SESSION_BUS_PID" 2>/dev/null || true
echo "UPDATE $KIND: $FAILS failure(s)"
[ "$FAILS" = 0 ]
