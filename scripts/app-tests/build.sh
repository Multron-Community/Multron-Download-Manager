#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."
out=${1:?usage: build.sh <output folder>}
mkdir -p "$out/a" "$out/b" "$out/files-good" "$out/files-bad"
out=$(cd "$out" && pwd)
target=${CARGO_TARGET_DIR:-$PWD/src-tauri/target}
export CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=32 CARGO_PROFILE_RELEASE_OPT_LEVEL=1 MULTRON_PACKAGE_FLAVOR=fedora

files=(src-tauri/tauri.conf.json src-tauri/Cargo.toml src-tauri/Cargo.lock)
keep=$(mktemp -d)
cp --parents "${files[@]}" "$keep/"
trap 'cp -r "$keep"/. . && rm -rf "$keep"' EXIT

now=$(node -p "require('./src-tauri/tauri.conf.json').version")
next=$(node -p "'$now'.split('.').map((n, i) => (i === 2 ? Number(n) + 1 : n)).join('.')")

build() {
  rm -rf "$target/release/bundle/rpm"
  npm run tauri -- build --bundles rpm
  rm -f "$out/$1"/*.rpm
  cp "$target"/release/bundle/rpm/*.rpm "$out/$1/"
}

build a
sed -i "0,/\"version\": \"$now\"/s//\"version\": \"$next\"/" src-tauri/tauri.conf.json
sed -i "0,/^version = \"$now\"/s//version = \"$next\"/" src-tauri/Cargo.toml
sed -i "/name = \"multron-download-manager\"/{n;s/$now/$next/}" src-tauri/Cargo.lock
build b

node scripts/app-tests/sign.mjs "$out/files-good" http://127.0.0.1:8099 "$next" "$out"/b/*.rpm ok
node scripts/app-tests/sign.mjs "$out/files-bad" http://127.0.0.1:8099 "$next" "$out"/b/*.rpm badkey
for which in a b; do rpm -qp --qf "$which: %{VERSION}\n" "$out/$which"/*.rpm; done
