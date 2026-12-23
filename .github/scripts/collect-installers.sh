#!/usr/bin/env bash
# Copy the installers of one finished build into a flat folder, under the names
# they have on the release page. Usage: collect-installers.sh <bundle dir> <out>
#
# GitHub turns the ". " in "Mr. Usage_1.1.0_x64.dmg" into "." when a file is
# attached. Doing it here keeps the names in SHA256SUMS.txt the same as the
# ones people download.
set -euo pipefail
bundle="${1:?bundle directory}"
out="${2:?output directory}"
mkdir -p "$out"

# The app bundle itself, for people who do not want a disk image. The disk
# image next to it says which chip the build is for.
app="$bundle/macos/Mr. Usage.app"
if [ -d "$app" ]; then
  dmg="$(basename "$bundle"/dmg/*.dmg .dmg)"
  tar -czf "$out/${dmg//. /.}.app.tar.gz" -C "$bundle/macos" "Mr. Usage.app"
fi

find "$bundle" -mindepth 2 -maxdepth 2 -type f \
  \( -name '*.dmg' -o -name '*.deb' -o -name '*.rpm' -o -name '*.AppImage' -o -name '*-setup.exe' -o -name '*.msi' \) |
  while IFS= read -r file; do
    name="$(basename "$file")"
    cp "$file" "$out/${name//. /.}"
  done
ls -l "$out"
