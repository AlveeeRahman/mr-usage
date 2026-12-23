#!/usr/bin/env bash
# Refuse a release whose tag does not match the version inside the build.
# Usage: check-release.sh <tag>
#
# Tags carry one decimal place (v1.1). Cargo, npm and Tauri need three parts,
# so v1.1 stands for 1.1.0 in Cargo.toml, package.json, package-lock.json and
# tauri.conf.json, and all four have to say the same.
set -euo pipefail
cd "$(dirname "$0")/../.."

tag="${1:?usage: check-release.sh <tag>}"
if ! [[ "$tag" =~ ^v[0-9]+\.[0-9]+(\.[0-9]+)?$ ]]; then
  echo "the tag must look like v1.1, got '$tag'" >&2
  exit 1
fi
want="${tag#v}"
[[ "$want" == *.*.* ]] || want="$want.0"

fail=0
check() { # file, version found in it
  if [ "$2" != "$want" ]; then
    echo "$1 says '$2', but $tag needs $want" >&2
    fail=1
  fi
}
check Cargo.toml "$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml)"
check package.json "$(jq -r .version package.json)"
check package-lock.json "$(jq -r .version package-lock.json)"
check src-tauri/tauri.conf.json "$(jq -r .version src-tauri/tauri.conf.json)"
[ "$fail" = 0 ] || exit 1
echo "$tag is version $want in every file"
