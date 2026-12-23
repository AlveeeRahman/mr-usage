#!/usr/bin/env bash
# Update the published 1.0 to a new build on macOS, with the app open.
#
#   .github/scripts/update-macos.sh <new .dmg>
#
# macOS asks a person before a program it does not know reads a key. Nobody is
# there to answer, so the key is saved for every program to read. What decides
# that question, each build's code identity, is printed for both versions.
set -euo pipefail

NEW="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
cd "$(dirname "$0")/../.."
APP="/Applications/Mr. Usage.app"
BIN="$APP/Contents/MacOS/mr-usage"
SETTINGS="$HOME/Library/Application Support/io.github.alveeerahman.mr-usage/settings.json"
FAILS=0
pass() { echo "PASS [update macos] $*"; }
fail() { echo "FAIL [update macos] $*"; FAILS=$((FAILS + 1)); }
is() { if [ "$2" = "$3" ]; then pass "$1: $2"; else fail "$1: '$2', wanted '$3'"; fi; }
identity() { codesign -d -r- "$APP" 2>&1 | grep -E 'designated|cdhash' || echo "not signed"; }
wait_open() {
  for _ in $(seq 1 60); do pgrep -x mr-usage >/dev/null && { sleep 6; return; }; sleep 0.5; done
  fail "the app did not open"
}

WORK="$(mktemp -d)"
trap 'pkill -TERM -x mr-usage || true; security delete-generic-password -s mr-usage -a serpapi >/dev/null 2>&1 || true; rm -rf "$WORK"' EXIT
mkdir -p "$WORK/old" "$WORK/new"
RELEASE=https://github.com/AlveeeRahman/mr-usage/releases/download/v1.0.0
case "$(uname -m)" in arm64) ARCH=aarch64 ;; *) ARCH=x64 ;; esac
curl --proto '=https' -fsSL -o "$WORK/old/Mr.Usage_1.0.0_$ARCH.dmg" "$RELEASE/Mr.Usage_1.0.0_$ARCH.dmg"
curl --proto '=https' -fsSL -o "$WORK/old/SHA256SUMS.txt" "$RELEASE/SHA256SUMS.txt"
cp "$NEW" "$WORK/new/"

rm -rf "$APP"
sh installers/install.sh --from "$WORK/old"
is "1.0 is installed" "$("$BIN" --version)" "mr-usage 1.0.0"
echo "INFO identity of 1.0: $(identity)"
KEY="update-$(openssl rand -hex 16)"
security add-generic-password -s mr-usage -a serpapi -w "$KEY" -A -U
mkdir -p "$(dirname "$SETTINGS")"
cat >"$SETTINGS" <<'JSON'
{"pollIntervalSecs":900,"enabled":["serpapi"],"theme":"dark","pinned":["tavily","serpapi"],"collapsed":["tavily"],
 "view":"pinned","providerConfig":{"azurequantum":"kept/as/typed"},"window":{"x":90,"y":70,"width":700,"height":620,"maximized":false}}
JSON
open "$APP"
wait_open

sh installers/install.sh --from "$WORK/new" | tee "$WORK/new.log"
grep -q "1.0 is installed. Your settings and keys stay." "$WORK/new.log" && pass "the script says it updates" || fail "no word of the update"
want="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml)"
is "the new version is installed" "$("$BIN" --version)" "mr-usage $want"
echo "INFO identity of $want: $(identity)"
wait_open
is "one copy runs" "$(pgrep -x mr-usage | wc -l | tr -d ' ')" 1
is "the key is unchanged" "$(security find-generic-password -s mr-usage -a serpapi -w)" "$KEY"
pkill -TERM -x mr-usage || true
for _ in $(seq 1 100); do pgrep -x mr-usage >/dev/null || break; sleep 0.1; done
is "every setting is unchanged" "$(jq -Sc . "$SETTINGS")" \
  '{"collapsed":["tavily"],"enabled":["serpapi"],"pinned":["tavily","serpapi"],"pollIntervalSecs":900,"providerConfig":{"azurequantum":"kept/as/typed"},"theme":"dark","view":"pinned","window":{"height":620,"maximized":false,"width":700,"x":90,"y":70}}'
# With nothing enabled, a start turns on the providers whose key it can read.
jq '.enabled = []' "$SETTINGS" >"$WORK/s.json" && cat "$WORK/s.json" >"$SETTINGS"
MR_USAGE_LOG=debug nohup "$BIN" >"$WORK/app.log" 2>&1 </dev/null &
wait_open
for _ in $(seq 1 40); do [ "$(jq -c .enabled "$SETTINGS")" != '[]' ] && break; sleep 0.5; done
is "the new version reads the old key" "$(jq -c .enabled "$SETTINGS")" '["serpapi"]'
[ "$(jq -c .enabled "$SETTINGS")" != '[]' ] || tail -20 "$WORK/app.log"
is "one app in Applications" "$(find /Applications -maxdepth 1 -name '*Mr. Usage*' | wc -l | tr -d ' ')" 1

code=0
sh installers/install.sh --from "$WORK/old" >"$WORK/back.log" 2>&1 || code=$?
[ "$code" = 1 ] && grep -q "is older. Nothing was changed" "$WORK/back.log" && pass "an older package is refused" || { fail "older package: exit $code"; cat "$WORK/back.log"; }

sh installers/install.sh --uninstall
security find-generic-password -s mr-usage -a serpapi >/dev/null 2>&1 && fail "the key is still there" || pass "uninstalling removes the key"
echo "UPDATE macos: $FAILS failure(s)"
[ "$FAILS" = 0 ]
