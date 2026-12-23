#!/bin/sh
# Installs Mr. Usage on macOS or Linux, or removes it.
#
#   curl -fsSL https://raw.githubusercontent.com/AlveeeRahman/mr-usage/main/installers/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/AlveeeRahman/mr-usage/main/installers/install.sh | sh -s -- --uninstall
#
# Run it again to update: the first command replaces an older Mr. Usage with the
# newest one, closes it first if it is open, and keeps your settings and keys.
#
# What it does: picks the right package for this machine, downloads it from
# GitHub Releases together with the release's SHA256SUMS.txt, refuses to
# install anything whose checksum is not on that list, installs it, and on
# macOS clears the quarantine flag so the app opens without a Gatekeeper
# detour. `--uninstall` first asks the app to delete the API keys it stored in
# your credential store, then removes the app and its settings folder.
#
# Everything runs from `main`, called on the last line, so a download that
# breaks off half way runs nothing.
set -eu

REPO="AlveeeRahman/mr-usage"
APP_NAME="Mr. Usage"
ID="io.github.alveeerahman.mr-usage"
VERSION=""
FROM=""
WANT_APPIMAGE=0
UNINSTALL=0

usage() {
  cat <<'EOF'
Installs or updates Mr. Usage on macOS or Linux, or removes it.

Options:
  --version TAG   a specific release instead of the latest, older ones too
  --appimage      Linux: the AppImage instead of the .deb or .rpm
  --from DIR      use package files already in DIR (no download)
  --uninstall     remove Mr. Usage and the keys it stored
  --help
EOF
}

say() { printf '%s\n' "$*"; }
die() { printf 'install.sh: %s\n' "$*" >&2; exit 1; }
# HTTPS only, redirects included, TLS 1.2 or newer.
fetch() { curl --proto '=https' --tlsv1.2 -fsSL "$@"; }

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1
  elif command -v shasum >/dev/null 2>&1; then shasum -a 256 "$1" | cut -d' ' -f1
  else die "need sha256sum or shasum to verify the download"; fi
}

forget_keys() { # path-to-binary
  if [ -x "$1" ]; then
    if "$1" --forget-keys; then say "API keys removed from the credential store."
    else say "Could not reach the credential store, so any stored keys were left in place (see the message above)."; fi
  else
    say "Mr. Usage is not installed, so there are no keys to remove through it."
  fi
}

# Which copy is installed, if any. KIND_NOW is dmg, package or appimage.
KIND_NOW=""
installed_binary() {
  if [ "$OS" = Darwin ]; then
    [ ! -x "/Applications/$APP_NAME.app/Contents/MacOS/mr-usage" ] || { KIND_NOW=dmg; BINARY="/Applications/$APP_NAME.app/Contents/MacOS/mr-usage"; }
  elif [ -x /usr/bin/mr-usage ]; then KIND_NOW=package; BINARY=/usr/bin/mr-usage
  elif [ -x "$HOME/.local/bin/mr-usage" ]; then KIND_NOW=appimage; BINARY="$HOME/.local/bin/mr-usage"
  fi
}

# 1.1.0 and 1.1 are one version.
version_of() { printf '%s\n' "$1" | sed -n 's/^[^0-9]*\([0-9][0-9]*\.[0-9][0-9.]*\).*/\1/p' | sed 's/\.$//; s/^\([0-9]*\.[0-9]*\)\.0$/\1/'; }
older_than() { # a b: is a older than b?
  awk -v a="$1" -v b="$2" 'BEGIN { split(a, x, "."); split(b, y, "."); for (i = 1; i <= 3; i++) { if (x[i] + 0 < y[i] + 0) exit 0; if (x[i] + 0 > y[i] + 0) exit 1 } exit 1 }'
}

# The old program would go on running after its files are replaced, and opening
# the app again would only bring that old window forward.
WAS_OPEN=0
app_pids() {
  command -v pgrep >/dev/null 2>&1 || return 0
  # Only this user's copy, or everyone's when run as root.
  if [ "$(id -u)" = 0 ]; then set -- -x mr-usage; else set -- -u "$(id -u)" -x mr-usage; fi
  for pid in $(pgrep "$@" || true); do
    # An installed AppImage runs a second process with the same name, which
    # holds the app's files. Stopping that one would crash the app. The app
    # itself lets nobody but root see where its program is, so no answer is it.
    if [ "$OS" = Linux ]; then
      case "$(readlink "/proc/$pid/exe" 2>/dev/null)" in "" | */usr/bin/mr-usage*) ;; *) continue ;; esac
    fi
    printf '%s\n' "$pid"
  done
}
close_app() {
  PIDS="$(app_pids)"
  [ -n "$PIDS" ] || return 0
  WAS_OPEN=1
  say "Closing $APP_NAME for the update..."
  # shellcheck disable=SC2086 # one word per process
  kill -TERM $PIDS 2>/dev/null || true
  tries=0
  while [ -n "$(app_pids)" ]; do
    tries=$((tries + 1))
    [ "$tries" -le 15 ] || die "$APP_NAME is still open. Close it and run this again; nothing was changed"
    sleep 1
  done
}
open_again() { # command...
  [ "$WAS_OPEN" = 1 ] || return 0
  if [ "$(id -u)" = 0 ]; then say "Open $APP_NAME again to use the new version."
  else
    nohup "$@" >/dev/null 2>&1 </dev/null &
    say "$APP_NAME is open again."
  fi
}

# Whatever happens, leave no mounted disk image and no temporary files.
TMP=""
MNT=""
STAGED=""
clean_up() {
  [ -z "$MNT" ] || hdiutil detach "$MNT" >/dev/null 2>&1 || true
  [ -z "$STAGED" ] || rm -rf "$STAGED"
  [ -z "$TMP" ] || rm -rf "$TMP"
}

main() {
while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION="${2:?--version needs a value}"; shift ;;
    --version=*) VERSION="${1#*=}" ;;
    --appimage) WANT_APPIMAGE=1 ;;
    --from) FROM="${2:?--from needs a directory}"; shift ;;
    --from=*) FROM="${1#*=}" ;;
    --uninstall) UNINSTALL=1 ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown option: $1" ;;
  esac
  shift
done
# Releases are named v1.2. Only the first one has three parts.
[ "$VERSION" != v1.0 ] || VERSION=v1.0.0

OS="$(uname -s)"
ARCH="$(uname -m)"
case "$ARCH" in
  arm64|aarch64) ARCH=aarch64 ;;
  x86_64|amd64) ARCH=x86_64 ;;
esac

SUDO=""
if [ "$(id -u)" != "0" ] && command -v sudo >/dev/null 2>&1; then SUDO="sudo"; fi

# ---------------------------------------------------------------- choose ---
# An update keeps the kind that is installed. KIND is one of dmg, deb, rpm,
# appimage. SUFFIX is the tail of the asset name that identifies it among the
# release files.
installed_binary
[ "$KIND_NOW" != appimage ] || [ "$UNINSTALL" = 1 ] || WANT_APPIMAGE=1
case "$OS" in
  Darwin)
    KIND=dmg
    [ "$ARCH" = aarch64 ] && SUFFIX="_aarch64.dmg" || SUFFIX="_x64.dmg"
    ;;
  Linux)
    [ "$ARCH" = x86_64 ] || die "the Linux builds are x86_64 only; this machine is $ARCH"
    if [ "$WANT_APPIMAGE" = 1 ]; then KIND=appimage; SUFFIX="_amd64.AppImage"
    elif command -v apt-get >/dev/null 2>&1 && command -v dpkg >/dev/null 2>&1; then KIND=deb; SUFFIX="_amd64.deb"
    elif command -v dnf >/dev/null 2>&1; then KIND=rpm; SUFFIX=".x86_64.rpm"
    else KIND=appimage; SUFFIX="_amd64.AppImage"
    fi
    ;;
  *) die "unsupported OS: $OS (macOS and Linux only; Windows uses install.ps1)" ;;
esac

# ------------------------------------------------------------- uninstall ---
if [ "$UNINSTALL" = 1 ]; then
  case "$OS" in
    Darwin)
      forget_keys "/Applications/$APP_NAME.app/Contents/MacOS/mr-usage"
      rm -rf "/Applications/$APP_NAME.app"
      rm -rf "$HOME/Library/Application Support/$ID" "$HOME/Library/Caches/$ID" "$HOME/Library/WebKit/$ID"
      ;;
    Linux)
      if [ -x /usr/bin/mr-usage ]; then
        forget_keys /usr/bin/mr-usage
        if command -v dpkg >/dev/null 2>&1 && dpkg -s mr-usage >/dev/null 2>&1; then $SUDO apt-get remove -y mr-usage
        elif command -v rpm >/dev/null 2>&1 && rpm -q mr-usage >/dev/null 2>&1; then $SUDO dnf remove -y mr-usage
        fi
      elif [ -x "$HOME/.local/bin/mr-usage" ]; then
        forget_keys "$HOME/.local/bin/mr-usage"
        rm -f "$HOME/.local/bin/mr-usage" "$HOME/.local/share/applications/mr-usage.desktop"
      else
        say "Mr. Usage is not installed."
      fi
      rm -rf "${XDG_CONFIG_HOME:-$HOME/.config}/$ID"
      ;;
  esac
  say "Mr. Usage removed."
  exit 0
fi

# -------------------------------------------------------------- download ---
TMP="$(mktemp -d)"
trap clean_up EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

if [ -n "$FROM" ]; then
  # Absolute, because apt-get only treats a path as a file when it starts with / or ./
  FROM="$(cd "$FROM" && pwd)" || die "no such directory: $FROM"
  PKG="$(find "$FROM" -maxdepth 1 -name "*$SUFFIX" | head -n 1)"
  [ -n "$PKG" ] || die "no *$SUFFIX in $FROM"
  NEW="$PKG"
  SUMS="$FROM/SHA256SUMS.txt"
elif [ -n "$VERSION" ] && [ -n "${GH_TOKEN:-}" ] && command -v gh >/dev/null 2>&1; then
  # The release workflow: `gh` can read a draft release, which the public
  # download URLs cannot. Without --version this is a user who happens to have
  # a token set, and the public path below is the right one.
  say "Downloading $VERSION through gh..."
  gh release download "$VERSION" --repo "$REPO" --dir "$TMP" --pattern "*$SUFFIX" --pattern "SHA256SUMS.txt" || die "gh could not download release $VERSION"
  PKG="$(find "$TMP" -maxdepth 1 -name "*$SUFFIX" | head -n 1)"
  [ -n "$PKG" ] || die "release $VERSION has no *$SUFFIX file"
  NEW="$PKG"
  SUMS="$TMP/SHA256SUMS.txt"
  [ -f "$SUMS" ] || die "release $VERSION has no SHA256SUMS.txt, so the download cannot be verified; nothing installed"
else
  command -v curl >/dev/null 2>&1 || die "curl is required"
  if [ -n "$VERSION" ]; then API="https://api.github.com/repos/$REPO/releases/tags/$VERSION"
  else API="https://api.github.com/repos/$REPO/releases/latest"; fi
  say "Looking up the release..."
  fetch -H "Accept: application/vnd.github+json" "$API" >"$TMP/release.json" || die "could not read $API (no release published yet, or no network)"
  URLS="$(grep -o '"browser_download_url": *"[^"]*"' "$TMP/release.json" | sed 's/.*"\(https[^"]*\)"/\1/')"
  PKG_URL="$(printf '%s\n' "$URLS" | grep "$SUFFIX\$" | head -n 1)"
  SUMS_URL="$(printf '%s\n' "$URLS" | grep '/SHA256SUMS.txt$' | head -n 1)"
  [ -n "$PKG_URL" ] || die "this release has no *$SUFFIX file"
  [ -n "$SUMS_URL" ] || die "this release has no SHA256SUMS.txt, so the download cannot be verified; nothing installed"
  NEW="$PKG_URL"
  PKG="$TMP/package$SUFFIX"
  SUMS="$TMP/SHA256SUMS.txt"
  say "Downloading $(basename "$PKG_URL")..."
  fetch -o "$PKG" "$PKG_URL"
  fetch -o "$SUMS" "$SUMS_URL"
fi

# ---------------------------------------------------------------- verify ---
if [ -f "$SUMS" ]; then
  HASH="$(sha256_of "$PKG")"
  # The line has to name a package of this kind too: another file of the same
  # release has a listed checksum as well.
  LISTED="$(grep -i "^$HASH " "$SUMS" || true)"
  case "$LISTED" in
    *"$SUFFIX") say "Checksum verified." ;;
    "") die "the download's SHA-256 ($HASH) is not in SHA256SUMS.txt; nothing installed" ;;
    *) die "SHA256SUMS.txt lists the download as another file ($LISTED); nothing installed" ;;
  esac
elif [ -n "$FROM" ]; then
  say "No SHA256SUMS.txt next to the package; skipping the checksum (local files)."
fi

# ---------------------------------------------------------------- update ---
NEW="$(version_of "$(basename "$NEW" | sed 's/^Mr[. ]*Usage//')")"
OLD_VERSION=""
if [ -n "$KIND_NOW" ]; then OLD_VERSION="$(version_of "$("$BINARY" --version 2>/dev/null || true)")"; fi
BACK=0
if [ -n "$OLD_VERSION" ] && [ -n "$NEW" ]; then
  if older_than "$NEW" "$OLD_VERSION"; then
    # Going back is a choice, and --version is how to make it.
    [ -n "$VERSION" ] || die "$APP_NAME $OLD_VERSION is installed, and $NEW is older. Nothing was changed. To go back on purpose, add --version v$NEW"
    BACK=1
  fi
  if [ "$BACK" = 1 ]; then
    say "$APP_NAME $OLD_VERSION is installed. Your keys stay. An older version may start with fresh settings."
  else
    say "$APP_NAME $OLD_VERSION is installed. Your settings and keys stay."
  fi
fi
close_app

# --------------------------------------------------------------- install ---
case "$KIND" in
  dmg)
    MNT="$TMP/mnt"
    mkdir -p "$MNT"
    hdiutil attach -nobrowse -readonly -mountpoint "$MNT" "$PKG" >/dev/null || die "could not open the disk image"
    # Copy first, swap after: a full disk or a refused copy must not leave
    # the user with no app at all.
    STAGED="/Applications/.$APP_NAME.installing.app"
    rm -rf "$STAGED"
    cp -R "$MNT/$APP_NAME.app" "$STAGED" || die "could not copy the app to /Applications; the installed version, if any, is untouched"
    APP="/Applications/$APP_NAME.app"
    OLD="/Applications/.$APP_NAME.old.app"
    rm -rf "$OLD"
    if [ -e "$APP" ]; then mv "$APP" "$OLD" || die "could not replace $APP; it is untouched"; fi
    if ! mv "$STAGED" "$APP"; then
      if [ -e "$OLD" ]; then mv "$OLD" "$APP"; fi
      die "could not put the new version in /Applications; the installed version, if any, is untouched"
    fi
    STAGED=""
    rm -rf "$OLD"
    hdiutil detach "$MNT" >/dev/null || true
    MNT=""
    # The build is not notarized. Clearing the quarantine flag is what
    # "Open Anyway" in System Settings does; the checksum above stands in for
    # the signature check Gatekeeper would otherwise do.
    xattr -dr com.apple.quarantine "/Applications/$APP_NAME.app" 2>/dev/null || true
    say "Installed /Applications/$APP_NAME.app. Open it from Launchpad or Spotlight."
    if [ -n "$KIND_NOW" ]; then
      say "macOS may ask once for each saved key whether the new version can use it. Enter your Mac password and choose Always Allow."
    fi
    open_again open "/Applications/$APP_NAME.app"
    ;;
  deb)
    # apt pulls in gnome-keyring (a Recommends) unless the system turned
    # recommends off, in which case the app says what is missing on first run.
    if [ "$BACK" = 1 ]; then $SUDO apt-get install -y --allow-downgrades "$PKG"; else $SUDO apt-get install -y "$PKG"; fi
    say "Installed. Find $APP_NAME in your application menu, or run mr-usage."
    open_again /usr/bin/mr-usage
    ;;
  rpm)
    if [ "$BACK" = 1 ]; then $SUDO dnf downgrade -y "$PKG"; else $SUDO dnf install -y "$PKG"; fi
    say "Installed. Find $APP_NAME in your application menu, or run mr-usage."
    open_again /usr/bin/mr-usage
    ;;
  appimage)
    mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications"
    install -m 755 "$PKG" "$HOME/.local/bin/mr-usage"
    cat >"$HOME/.local/share/applications/mr-usage.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=$APP_NAME
Comment=Remaining API credits at a glance
Exec=$HOME/.local/bin/mr-usage
Categories=Utility;
Terminal=false
EOF
    say "Installed to ~/.local/bin/mr-usage with a menu entry. It needs FUSE (package fuse3 or fuse) to run."
    # One copy: the system package would be a second one with the same name.
    if [ "$KIND_NOW" = package ]; then
      say "Removing the copy that was installed as a system package..."
      if command -v dpkg >/dev/null 2>&1 && dpkg -s mr-usage >/dev/null 2>&1; then $SUDO apt-get remove -y mr-usage
      elif command -v dnf >/dev/null 2>&1; then $SUDO dnf remove -y mr-usage
      fi
    fi
    open_again "$HOME/.local/bin/mr-usage"
    ;;
esac

if [ "$OS" = Linux ] && ! command -v gnome-keyring-daemon >/dev/null 2>&1 && ! command -v kwalletd6 >/dev/null 2>&1 && ! command -v kwalletd5 >/dev/null 2>&1 && ! command -v keepassxc >/dev/null 2>&1; then
  say "Note: no Secret Service provider was found (GNOME Keyring, KWallet or KeePassXC). Mr. Usage needs one to store keys."
fi
}

main "$@"
