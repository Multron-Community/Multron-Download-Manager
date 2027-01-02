#!/bin/sh
set -eu

dmg=$1
arch=$2
mnt=$(mktemp -d)
work=$(mktemp -d)
if ! perl -e 'alarm 120; exec @ARGV' hdiutil attach -nobrowse -readonly -mountpoint "$mnt" "$dmg" </dev/null >/dev/null; then
  echo "::error::$dmg could not be opened without a question; the updater of older versions cannot install it"
  exit 1
fi
app=
for a in "$mnt"/*.app; do
  if [ -d "$a" ]; then app=$a; break; fi
done
if [ -z "$app" ]; then
  echo "::error::no .app in $dmg"
  hdiutil detach "$mnt" >/dev/null || true
  exit 1
fi
cp -R "$app" "$work/"
hdiutil detach "$mnt" >/dev/null || true
app="$work/$(basename "$app")"
bin="$app/Contents/MacOS/multron-download-manager"
if [ ! -x "$bin" ]; then
  echo "::error::$bin is missing"
  exit 1
fi
echo "App: $app"

failed=0
if ! codesign --verify --deep --strict "$app" 2>/dev/null; then
  echo "::error::the code signature of $(basename "$app") is not valid"
  codesign --verify --deep --strict --verbose=2 "$app" || true
  failed=1
fi
if ! lipo -archs "$bin" | grep -qw "$arch"; then
  echo "::error::$bin is not built for $arch ($(lipo -archs "$bin"))"
  failed=1
fi
missing=$(otool -L "$bin" | awk 'NR > 1 { print $1 }' | grep -vE '^(/System/|/usr/lib/|@)' || true)
if [ -n "$missing" ]; then
  for lib in $missing; do
    [ -e "$lib" ] || { echo "::error::$bin links $lib, which is not on a clean Mac"; failed=1; }
  done
fi

home=$(mktemp -d)
log=$(mktemp)
if [ "$arch" = "x86_64" ] && [ "$(uname -m)" = "arm64" ]; then
  env HOME="$home" RUST_LOG=info NO_COLOR=1 arch -x86_64 "$bin" > "$log" 2>&1 &
else
  env HOME="$home" RUST_LOG=info NO_COLOR=1 "$bin" > "$log" 2>&1 &
fi
pid=$!
sleep 30
if kill -0 "$pid" 2>/dev/null; then
  kill "$pid" 2>/dev/null || true
  sleep 2
  kill -9 "$pid" 2>/dev/null || true
else
  wait "$pid" && code=0 || code=$?
  echo "::error::Multron Download Manager ($arch) quit after less than 30 seconds (exit code $code)"
  failed=1
fi

perl -pi -e 's/\e\[[0-9;]*m//g' "$log"
echo "----- log of the first 30 seconds -----"
cat "$log"
echo "---------------------------------------"
if grep -qE "panicked at|Segmentation fault|Abort trap|EXC_BAD_ACCESS" "$log"; then
  grep -E "panicked at|Segmentation fault|Abort trap|EXC_BAD_ACCESS" "$log" | while IFS= read -r line; do
    echo "::error::crash on macOS ($arch): $line"
  done
  failed=1
fi
if grep -qE " ERROR " "$log"; then
  grep -E " ERROR " "$log" | while IFS= read -r line; do
    echo "::error::error logged on macOS ($arch): $line"
  done
  failed=1
fi
grep -E " WARN " "$log" | while IFS= read -r line; do
  echo "::warning::warning logged on macOS ($arch): $line"
done
if [ "$failed" -ne 0 ]; then
  exit 1
fi
echo "Multron Download Manager ($arch) passed: signature, architecture, libraries and 30 seconds of running."
