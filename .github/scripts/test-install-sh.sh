#!/usr/bin/env bash
# Tests for installers/install.sh that need no network, no package manager and
# no Mac: the system commands it calls are replaced by small stand-ins, and
# everything it writes goes into a throwaway folder. The real install and
# uninstall of real packages is smoke.yml's job.
set -euo pipefail
cd "$(dirname "$0")/../.."
SCRIPT="$PWD/installers/install.sh"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
FAILS=0
check() { # name, expected exit code, text the output must hold, command...
  local name="$1" want="$2" text="$3" code=0 out
  shift 3
  out="$("$@" 2>&1)" || code=$?
  if [ "$code" = "$want" ] && [[ "$out" == *"$text"* ]]; then echo "PASS $name"
  else echo "FAIL $name (exit $code, wanted $want and \"$text\")"; printf '%s\n' "$out" | sed 's/^/    /'; FAILS=$((FAILS + 1)); fi
}

# Stand-ins, first on PATH.
BIN="$WORK/bin"
mkdir -p "$BIN" "$WORK/home"
stub() { printf '#!/bin/sh\n%s\n' "$2" >"$BIN/$1"; chmod +x "$BIN/$1"; }
# shellcheck disable=SC2016
stub uname 'case "$1" in -s) echo "${FAKE_OS:-Linux}" ;; -m) echo x86_64 ;; esac'
run() { env HOME="$WORK/home" PATH="$BIN:$PATH" "$@"; }

check "--help works through a pipe" 0 "--uninstall" run sh -c 'sh -s -- --help <"$0"' "$SCRIPT"
check "an unknown option is refused" 1 "unknown option" run sh "$SCRIPT" --nope

# A download cut off anywhere must do nothing at all.
lines="$(wc -l <"$SCRIPT")"
for keep in $((lines / 3)) $((lines / 2)) $((lines - 1)); do
  head -n "$keep" "$SCRIPT" >"$WORK/cut.sh"
  out="$(run sh "$WORK/cut.sh" --uninstall 2>/dev/null || true)"
  if [ -z "$out" ]; then echo "PASS cut off after $keep lines: nothing ran"
  else echo "FAIL cut off after $keep lines: it ran"; FAILS=$((FAILS + 1)); fi
done

# --- checksums, with local files ---
PKGS="$WORK/pkgs"
mkdir -p "$PKGS"
echo "an AppImage" >"$PKGS/Mr.Usage_1.1.0_amd64.AppImage"
sums() { (cd "$PKGS" && sha256sum -- *.AppImage) | sed "$1" >"$PKGS/SHA256SUMS.txt"; }
sums ''
check "a listed package installs" 0 "Checksum verified." run sh "$SCRIPT" --appimage --from "$PKGS"
[ -x "$WORK/home/.local/bin/mr-usage" ] || { echo "FAIL nothing was installed"; FAILS=$((FAILS + 1)); }

# --- an update: it says so, closes the app, and never goes back unasked ---
installed() { printf '#!/bin/sh\necho "mr-usage %s"\n' "$1" >"$WORK/home/.local/bin/mr-usage"; }
# A stand-in for an open app: a real process, under the path the app has.
mkdir -p "$WORK/mount/usr/bin"
command cp "$(command -v sleep)" "$WORK/mount/usr/bin/mr-usage"
installed 1.0.0
check "without --appimage the installed AppImage is updated" 0 "1.0 is installed. Your settings and keys stay." run sh "$SCRIPT" --from "$PKGS"
installed 1.0.0
"$WORK/mount/usr/bin/mr-usage" 300 &
OPEN=$!
check "an open app is closed first" 0 "Closing Mr. Usage" run sh "$SCRIPT" --from "$PKGS"
if kill -0 "$OPEN" 2>/dev/null; then echo "FAIL the app is still open"; FAILS=$((FAILS + 1)); fi
installed 1.10.0
check "an older package is refused" 1 "1.10 is installed, and 1.1 is older" run sh "$SCRIPT" --from "$PKGS"
[[ "$("$WORK/home/.local/bin/mr-usage")" == *1.10.0 ]] && echo "PASS and the newer app is still there" || { echo "FAIL the newer app was replaced"; FAILS=$((FAILS + 1)); }
check "--version goes back on purpose" 0 "1.10 is installed. Your keys stay. An older version may start with fresh settings." run sh "$SCRIPT" --version v1.1 --from "$PKGS"
rm -rf "$WORK/home/.local"
sums 's/^....../000000/'
check "a changed package is refused" 1 "nothing installed" run sh "$SCRIPT" --appimage --from "$PKGS"
sums 's/_amd64.AppImage/_amd64.deb/'
check "a package listed under another name is refused" 1 "as another file" run sh "$SCRIPT" --appimage --from "$PKGS"
[ ! -e "$WORK/home/.local/bin/mr-usage" ] || { echo "FAIL a refused package was installed"; FAILS=$((FAILS + 1)); }

# --- a user with a GitHub token set still takes the public path ---
stub gh 'echo "gh was called"; exit 1'
stub curl 'case " $* " in *" --proto =https "*) echo "curl stand-in: $*" >&2 ;; *) echo "curl without https only" >&2 ;; esac; exit 22'
check "GH_TOKEN without --version downloads in public" 1 "releases/latest" run env GH_TOKEN=x sh "$SCRIPT" --appimage

# --- macOS: a failed copy leaves the installed app alone ---
if [ "$(id -u)" = 0 ] && [ ! -e /Applications ]; then
  trap 'rm -rf "$WORK" /Applications' EXIT
  mkdir -p "/Applications/Mr. Usage.app"
  echo old >"/Applications/Mr. Usage.app/version"
  echo dmg >"$PKGS/Mr.Usage_1.1.0_x64.dmg"
  (cd "$PKGS" && sha256sum -- *.dmg >SHA256SUMS.txt)
  # shellcheck disable=SC2016
  stub hdiutil 'if [ "$1" = attach ]; then mkdir -p "$5/Mr. Usage.app"; echo new >"$5/Mr. Usage.app/version"; fi'
  stub xattr 'exit 0'
  stub cp 'exit 1'
  check "a failed copy on macOS is reported" 1 "is untouched" run env FAKE_OS=Darwin sh "$SCRIPT" --from "$PKGS"
  [ "$(cat "/Applications/Mr. Usage.app/version")" = old ] && echo "PASS the old app is still there" || { echo "FAIL the old app is gone"; FAILS=$((FAILS + 1)); }
  rm "$BIN/cp"
  check "an upgrade on macOS replaces the app" 0 "Installed /Applications" run env FAKE_OS=Darwin sh "$SCRIPT" --from "$PKGS"
  [ "$(cat "/Applications/Mr. Usage.app/version")" = new ] && [ "$(ls -A /Applications)" = "Mr. Usage.app" ] \
    && echo "PASS only the new app is there" || { echo "FAIL leftovers:"; ls -A /Applications; FAILS=$((FAILS + 1)); }
else
  echo "SKIP the macOS cases (need root and no /Applications folder)"
fi

echo "INSTALL.SH: $FAILS failure(s)"
[ "$FAILS" = 0 ]
