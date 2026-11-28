#!/bin/bash
STAGES="${STAGES:-launch bridge keepawake update stability}"
OUT="${OUT:-$PWD/macos-tests-out}"
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
mkdir -p "$OUT"
: > "$OUT/report.txt"
pass() { echo "PASS  $*" | tee -a "$OUT/report.txt"; }
fail() { echo "FAIL  $*" | tee -a "$OUT/report.txt"; }
info() { echo "      $*" | tee -a "$OUT/report.txt"; }

BUILT="$ROOT/src-tauri/target/debug/bundle/macos/Multron Download Manager.app"
APP="$HOME/Applications/Multron Download Manager.app"
BIN="$APP/Contents/MacOS/multron-download-manager"
CFG="$HOME/Library/Application Support/com.multron.downloadmanager"
DL="$HOME/Downloads/mdm-test"
WORK="$(mktemp -d)"
ORIGIN="chrome-extension://multrontest"
BASE="\"language\":\"en\",\"settingsVersion\":9,\"downloadDir\":\"$DL\",\"autoUpdate\":false,\"confirmBrowserDownloads\":false,\"progressWindow\":false,\"trustedExtensions\":[\"$ORIGIN\"]"
SERVERS=()

cleanup() {
  stop_app
  for p in "${SERVERS[@]}"; do kill "$p" 2>/dev/null; done
}
trap cleanup EXIT

install_app() {
  if [ ! -d "$BUILT" ]; then
    fail "built app not found at $BUILT"
    return 1
  fi
  mkdir -p "$HOME/Applications"
  rm -rf "$APP"
  ditto "$BUILT" "$APP"
  xattr -cr "$APP" 2>/dev/null
}

settings() {
  mkdir -p "$CFG" "$DL"
  printf '%s' "$1" > "$CFG/settings.json"
}

app_pids() {
  pgrep -f "$APP/Contents/MacOS/multron-download-manager"
}

start_app() {
  local tag="$1" wait="${2:-30}"
  shift 2
  env "$@" "$BIN" > "$OUT/app-$tag.log" 2>&1 &
  APP_PID=$!
  sleep "$wait"
}

stop_app() {
  pkill -f "$APP/Contents/MacOS/multron-download-manager" 2>/dev/null
  sleep 3
  pkill -9 -f "$APP/Contents/MacOS/multron-download-manager" 2>/dev/null
  true
}

serve() {
  node "$HERE/range-server.mjs" "$1" "$2" "${3:-0}" > /dev/null 2>&1 &
  SERVERS+=($!)
  sleep 1
}

add_download() {
  curl -s -X POST -H "Origin: $ORIGIN" -H "Content-Type: application/json" -d "{\"url\":\"$1\",\"filename\":\"$2\"}" http://127.0.0.1:6801/api/download
}

shot() {
  screencapture -x "$OUT/$1.png"
}

rmse() {
  magick compare -metric RMSE "$1" "$2" null: 2>&1 | awk -F'[()]' '{print $2}'
}

size_of() {
  stat -f%z "$1" 2>/dev/null || echo 0
}

stage_launch() {
  install_app || return 1
  shot desktop
  settings "{$BASE}"
  start_app plain 35
  if kill -0 "$APP_PID" 2>/dev/null; then pass "app starts and keeps running"; else fail "app exited, see app-plain.log"; tail -n 20 "$OUT/app-plain.log" | while read -r l; do info "log: $l"; done; return 1; fi
  shot launch
  local d
  d=$(rmse "$OUT/desktop.png" "$OUT/launch.png")
  info "difference from the empty desktop: $d"
  if awk "BEGIN{exit !(${d:-0} > 0.02)}"; then pass "window is drawn"; else fail "nothing changed on screen after the start"; fi
  grep -iE "panicked|error" "$OUT/app-plain.log" | head -n 5 | while read -r l; do info "log: $l"; done
  stop_app
  for mode in on-14:14:true on-30:30:true off:14:false; do
    IFS=: read -r tag blur on <<< "$mode"
    settings "{$BASE,\"backgroundImage\":\"builtin:karem-adem-3\",\"backgroundBlur\":$blur,\"backgroundBlurOn\":$on}"
    start_app "blur-$tag" 30
    shot "blur-$tag"
    stop_app
  done
  local d14 d30
  d14=$(rmse "$OUT/blur-off.png" "$OUT/blur-on-14.png")
  d30=$(rmse "$OUT/blur-off.png" "$OUT/blur-on-30.png")
  info "difference from sharp: blur 14 = $d14, blur 30 = $d30"
  if awk "BEGIN{exit !(${d14:-0} > 0.002 && ${d30:-0} > ${d14:-0})}"; then pass "background blur shows and follows the strength"; else fail "background blur makes no visible difference"; fi
}

stage_bridge() {
  install_app || return 1
  mkdir -p "$WORK/files"
  head -c 20971520 /dev/urandom > "$WORK/files/sample.bin"
  local want got f
  want=$(shasum -a 256 "$WORK/files/sample.bin" | cut -d' ' -f1)
  serve "$WORK/files" 8811
  settings "{$BASE}"
  start_app bridge 30
  local ping bad res
  ping=$(curl -s -H "Origin: $ORIGIN" http://127.0.0.1:6801/api/ping)
  if [ -n "$ping" ]; then pass "bridge answers ping"; else fail "bridge does not answer"; fi
  bad=$(curl -s -o /dev/null -w '%{http_code}' -H "Origin: https://evil.example" http://127.0.0.1:6801/api/ping)
  if [ "$bad" != "200" ]; then pass "bridge refuses web page origins ($bad)"; else fail "bridge accepted a web page origin"; fi
  res=$(add_download "http://127.0.0.1:8811/sample.bin" "sample.bin")
  info "download request: ${res:0:160}"
  f="$DL/sample.bin"
  for _ in $(seq 1 60); do
    [ "$(size_of "$f")" = "20971520" ] && break
    sleep 2
  done
  got=$(shasum -a 256 "$f" 2>/dev/null | cut -d' ' -f1)
  if [ -n "$got" ] && [ "$got" = "$want" ]; then pass "HTTP download via the bridge completes, SHA-256 matches"; else fail "HTTP download via the bridge (size $(size_of "$f"))"; fi
  shot bridge
  stop_app
}

stage_keepawake() {
  install_app || return 1
  mkdir -p "$WORK/slow"
  head -c 209715200 /dev/urandom > "$WORK/slow/big.bin"
  serve "$WORK/slow" 8833 262144
  pkill -x caffeinate 2>/dev/null
  settings "{$BASE,\"preventSleep\":true}"
  start_app keepawake 25
  add_download "http://127.0.0.1:8833/big.bin" "big.bin" > /dev/null
  local seen=""
  for _ in $(seq 1 45); do
    if pgrep -x caffeinate > /dev/null; then seen=1; break; fi
    sleep 2
  done
  if [ -n "$seen" ]; then pass "caffeinate keeps the Mac awake while downloading ($(pgrep -lf caffeinate | head -n 1))"; else fail "caffeinate did not start during a download"; fi
  for _ in $(seq 1 90); do
    [ "$(size_of "$DL/big.bin")" = "209715200" ] && break
    sleep 2
  done
  local gone=""
  for _ in $(seq 1 45); do
    if ! pgrep -x caffeinate > /dev/null; then gone=1; break; fi
    sleep 2
  done
  if [ -n "$gone" ]; then pass "caffeinate stops after the downloads finish"; else fail "caffeinate still runs after the downloads finished"; fi
  stop_app
}

stage_update() {
  install_app || return 1
  local arch other new_name
  if [ "$(uname -m)" = "arm64" ]; then arch=aarch64; other=x64; else arch=x64; other=aarch64; fi
  local U="$WORK/update" NEW=1.0.99
  rm -rf "$U" "$WORK/newapp"
  mkdir -p "$U" "$WORK/newapp"
  ditto "$APP" "$WORK/newapp/Multron Download Manager.app"
  echo "$NEW" > "$WORK/newapp/Multron Download Manager.app/Contents/Resources/mdm-update-marker"
  xattr -w com.apple.quarantine "0083;$(printf %x "$(date +%s)");Safari;" "$WORK/newapp/Multron Download Manager.app"
  new_name="Multron.Download.Manager_${NEW}_${arch}.dmg"
  if hdiutil create -quiet -volname "Multron Download Manager" -srcfolder "$WORK/newapp" -ov -format UDZO "$U/$new_name"; then pass "test update .dmg created"; else fail "hdiutil could not create the test .dmg"; return 1; fi
  for n in "Multron.Download.Manager_${NEW}_${other}.dmg" "Multron-Download-Manager-${NEW}-x64-Setup.exe" "Multron.Download.Manager_${NEW}_amd64.AppImage" "Multron-Download-Manager_${NEW}_fedora_x86_64.rpm"; do echo decoy > "$U/$n"; done
  node "$HERE/fake-release.mjs" "$U" "$NEW" 8899 > "$OUT/fake-release.log" 2>&1 &
  SERVERS+=($!)
  sleep 2
  settings "{$BASE,\"autoUpdate\":true}"
  MULTRON_UPDATE_API=http://127.0.0.1:8899/api MULTRON_UPDATE_PUBKEY="$(cat "$U/pubkey.txt")" "$BIN" > "$OUT/app-update.log" 2>&1 &
  local pid=$!
  for _ in $(seq 1 90); do kill -0 "$pid" 2>/dev/null || break; sleep 2; done
  sort "$OUT/fake-release.log" | uniq -c | while read -r l; do info "server: $l"; done
  if grep -q "GET /$new_name" "$OUT/fake-release.log"; then pass "updater picks the $arch .dmg"; else fail "updater did not download the $arch .dmg"; fi
  if grep -qE "_${other}\.dmg|Setup\.exe|AppImage|\.rpm" "$OUT/fake-release.log"; then fail "updater downloaded a wrong package"; else pass "updater ignores the other packages"; fi
  if kill -0 "$pid" 2>/dev/null; then fail "app did not exit to install the update"; stop_app; return 1; else pass "app exits to install the update"; fi
  local marker=""
  for _ in $(seq 1 30); do
    [ -f "$APP/Contents/Resources/mdm-update-marker" ] && { marker=1; break; }
    sleep 2
  done
  if [ -n "$marker" ]; then pass "the new .app replaced the old one"; else fail "the .app was not replaced"; fi
  local back=""
  for _ in $(seq 1 30); do
    app_pids > /dev/null && { back=1; break; }
    sleep 2
  done
  if [ -n "$back" ]; then pass "app starts again after the update"; else fail "app did not start again after the update"; fi
  sleep 3
  if xattr -p com.apple.quarantine "$APP" > /dev/null 2>&1; then fail "quarantine flag is still set on the updated app"; else pass "quarantine flag removed from the updated app"; fi
  if codesign --verify --deep --strict --verbose=2 "$APP" > "$OUT/codesign.log" 2>&1; then
    pass "updated app has a valid signature"
  else
    fail "updated app signature is invalid"
    head -n 8 "$OUT/codesign.log" | while read -r l; do info "codesign: $l"; done
  fi
  codesign -dv "$APP" 2>&1 | grep -E "^(Signature|Authority|Identifier|Format)" | while read -r l; do info "signature: $l"; done
  stop_app
}

cpu_seconds() {
  local pids total=0 t
  pids=$( { app_pids; pgrep -f "com.apple.WebKit"; } | sort -u)
  for p in $pids; do
    t=$(ps -o time= -p "$p" 2>/dev/null | tr -d ' ')
    [ -z "$t" ] && continue
    total=$(echo "$t" | awk -F: -v s="$total" '{ if (NF == 3) v = $1 * 3600 + $2 * 60 + $3; else v = $1 * 60 + $2; printf "%.2f", s + v }')
  done
  echo "$total"
}

rss_kb() {
  local pids
  pids=$( { app_pids; pgrep -f "com.apple.WebKit"; } | sort -u | tr '\n' ',' | sed 's/,$//')
  [ -z "$pids" ] && { echo 0; return; }
  ps -o rss= -p "$pids" | awk '{s += $1} END {print s + 0}'
}

stage_stability() {
  install_app || return 1
  local S="$WORK/stab"
  rm -rf "$S" "$DL"
  mkdir -p "$S" "$DL"
  for i in $(seq 1 24); do head -c $(( (i % 6 + 1) * 3 * 1048576 )) /dev/urandom > "$S/file$i.bin"; done
  head -c 104857600 /dev/urandom > "$S/big.bin"
  (cd "$S" && shasum -a 256 ./*.bin > "$WORK/stab.sha")
  serve "$S" 8822
  serve "$S" 8823 8388608
  settings "{$BASE}"
  start_app stability 25
  for i in $(seq 1 24); do add_download "http://127.0.0.1:8822/file$i.bin" "file$i.bin" > /dev/null; done
  add_download "http://127.0.0.1:8823/big.bin" "big.bin" > /dev/null
  sleep 6
  pkill -9 -f "$APP/Contents/MacOS/multron-download-manager"
  sleep 2
  start_app stability-restart 20
  if app_pids > /dev/null; then pass "app starts again after a crash during downloads"; else fail "app does not start after a crash"; return 1; fi
  local peak=0 r ok=0
  for _ in $(seq 1 90); do
    r=$(rss_kb)
    [ "$r" -gt "$peak" ] && peak=$r
    ok=$(cd "$DL" && shasum -a 256 -c "$WORK/stab.sha" 2>/dev/null | grep -c ': OK$')
    [ "$ok" -ge 25 ] && break
    sleep 4
  done
  if [ "$ok" -ge 25 ]; then pass "25 parallel downloads finish after the crash, all SHA-256 match"; else fail "only $ok of 25 downloads finished correctly"; fi
  sleep 15
  local a b idle
  a=$(cpu_seconds)
  sleep 30
  b=$(cpu_seconds)
  idle=$(awk "BEGIN{printf \"%.1f\", ($b - $a) / 30 * 100}")
  info "peak memory: $(( peak / 1024 )) MB, CPU when idle: ${idle}%"
  if [ "$(( peak / 1024 ))" -lt 900 ]; then pass "memory stays below 900 MB"; else fail "memory peaked at $(( peak / 1024 )) MB"; fi
  if awk "BEGIN{exit !($idle < 5)}"; then pass "idle CPU below 5%"; else fail "idle CPU ${idle}%"; fi
  if grep -q "panicked" "$OUT"/app-stability*.log; then fail "panic in the log"; else pass "no panic in the logs"; fi
  shot stability
  stop_app
}

for s in $STAGES; do
  echo "== $s" | tee -a "$OUT/report.txt"
  "stage_$s"
done
echo "== done" | tee -a "$OUT/report.txt"
