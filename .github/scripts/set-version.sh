#!/usr/bin/env bash
# Write one version into every file that carries it. check-release.sh reads the
# same four back.
# Usage: set-version.sh 1.1
set -euo pipefail
cd "$(dirname "$0")/../.."

want="${1:?usage: set-version.sh 1.1}"
[[ "$want" =~ ^[0-9]+\.[0-9]+(\.[0-9]+)?$ ]] || { echo "the version must look like 1.1, got '$want'" >&2; exit 1; }
[[ "$want" == *.*.* ]] || want="$want.0"

put() { # file, then a command that prints its new content
  local file="$1" new
  shift
  new="$("$@" "$file")"
  printf '%s\n' "$new" >"$file"
}
put Cargo.toml sed "/^\[workspace\.package\]/,/^\[/s/^version = \".*\"$/version = \"$want\"/"
put package.json jq --arg v "$want" '.version = $v'
put package-lock.json jq --arg v "$want" '.version = $v | .packages[""].version = $v'
put src-tauri/tauri.conf.json jq --arg v "$want" '.version = $v'
bash .github/scripts/check-release.sh "v$want"
