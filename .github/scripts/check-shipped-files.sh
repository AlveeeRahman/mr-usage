#!/usr/bin/env bash
# Look at the files other people get, the way a scanner would: the built window
# (dist/) and the project site (docs/). Neither may carry a source map, a
# credential, a developer address or a way to run text as code.
# Usage: check-shipped-files.sh [folder...]
set -euo pipefail
cd "$(dirname "$0")/../.."
folders=("$@")
[ $# -gt 0 ] || folders=(dist docs)

fail=0
refuse() { # what it is, grep options and pattern...
  local what="$1" hits
  shift
  hits="$(grep -rnoIE "$@" -- "${folders[@]}" | cut -c1-160 || true)"
  if [ -n "$hits" ]; then
    printf 'FAIL %s\n%s\n' "$what" "$hits"
    fail=1
  else
    echo "PASS no $what"
  fi
}

for folder in "${folders[@]}"; do
  [ -d "$folder" ] || { echo "FAIL there is no $folder folder"; exit 1; }
done
maps="$(find "${folders[@]}" -type f \( -name '*.map' -o -name '.env*' -o -name '*.pem' -o -name '*.key' -o -name '*.bak' \))"
[ -z "$maps" ] && echo "PASS no source map, key or backup file" || { printf 'FAIL files that should not ship\n%s\n' "$maps"; fail=1; }
refuse "source map reference" 'sourceMappingURL'
refuse "credential" 'AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{35}|gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{22,}|xox[abprs]-[A-Za-z0-9-]{10,}|[sr]k_live_[0-9A-Za-z]{20,}|sk-(ant|proj|or-v1)-[A-Za-z0-9_-]{20,}|-----BEGIN [A-Z ]*PRIVATE KEY-----'
refuse "signed token" 'eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.'
refuse "developer address in the window" --include='*.js' --include='*.css' 'localhost|127\.0\.0\.1|/home/[a-z]+/|/Users/[A-Za-z]+/'
refuse "way to run text as code" --include='*.js' --include='*.html' '\.(innerHTML|outerHTML)\b|insertAdjacentHTML|document\.write|\beval\(|new Function\(|\bon(click|error|load|mouseover)='
refuse "script from another site" --include='*.html' '<script[^>]+src="?(https?:)?//'
exit "$fail"
