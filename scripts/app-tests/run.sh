#!/usr/bin/env bash
set -u

here=$(cd "$(dirname "$0")" && pwd)
pkg=${1:?usage: run.sh <folder made by build.sh> <script> [scenario ...]}
script=${2:?which script: downloads, torrents, sections, updates, upgrade, stability, budget, situations, cases, many, hands, nonsense or clicks}
shift 2
pkg=$(cd "$pkg" && pwd)
image=${MULTRON_APP_TEST_IMAGE:-multron-app-tests}
at_once=${AT_ONCE:-1}
logs=${LOGS:-$(mktemp -d)}
mkdir -p "$logs"

case "$script" in
  downloads) all=(servers kills disk outage many hammer damaged) ;;
  torrents) all=(basic tkills tdamage tmany tfull tpeers tasleep tsame tagain tmixed tfolder) ;;
  sections) all=(rss remote bridge clitest saved starts resumes plan lists long) ;;
  upgrade) all=(quit crash running stuck) ;;
  updates) all=(works denied badsign killed busyclose quitdown later nodisk) ;;
  stability) all=(signals fewfiles names huge closing frozen helpers notices tray readonly nospace) ;;
  budget) all=(idle limit cost leaks quiet waiting leftovers exposed) ;;
  situations) all=(asleep together weak samename folders language home ports offline webcrash screen chaos) ;;
  cases) all=(web1 web2 web3 web4 web5 rule1 rule2 rule3 rule4 heal1 heal2 heal3 cli1 bt1 bt2 bt3 bt4 bt5 dice1 dice2 dice3 dice4 dice5 dice6 dice7 dice8 door1 door2 door3 zip1 zip2 mir1 mir2 pack1 pack2 pack3 see1 see2 mov1 mov2 med1 med2 link1 link2 out1 out2 key1 key2 rest1 rest2 rest3 rest4 wish1 wish2 src1 src2 win1 win2 win3 win4 win5 win6 win7 win8) ;;
  many) all=(web doors torrents options moments frozen) ;;
  hands) all=(mixed torrents) ;;
  nonsense) all=(commands) ;;
  clicks) all=(buttons) ;;
  *) echo "unknown script: $script" >&2; exit 2 ;;
esac
[ "$#" -gt 0 ] || set -- "${all[@]}"

if ! docker image inspect "$image" > /dev/null 2>&1; then
  docker build -q -t "$image" "$here" || exit 1
fi

slow=()
if [ -n "${SLOW_DISK:-}" ]; then
  "${CC:-cc}" -shared -fPIC -O1 -o "$logs/slow_disk.so" "$here/slow_disk.c" -ldl || exit 1
  slow=(-v "$(cd "$logs" && pwd)/slow_disk.so:/srv/slow_disk.so:ro" -e LD_PRELOAD=/srv/slow_disk.so -e "SLOW_DISK=$SLOW_DISK")
fi

driver=()
[ -z "${WEBKIT_DRIVER:-}" ] || driver=(-v "$(cd "$WEBKIT_DRIVER" && pwd):/srv/driver:ro")

one() {
  local extra=("${slow[@]}" "${driver[@]}") files='files-good' cpus=4
  case "$1" in
    badsign) files='files-bad' ;;
    nodisk) extra+=(--tmpfs /root/.cache/com.multron.downloadmanager:size=6m) ;;
    weak) cpus=0.5 extra+=(--memory 900m --memory-swap 900m) ;;
    offline | commands | buttons | med1 | med2 | helpers) extra+=(--network none) ;;
    nospace) extra+=(--tmpfs /root/.local/share/com.multron.downloadmanager:size=4m) ;;
    readonly) extra+=(--tmpfs /root/.config/com.multron.downloadmanager:ro,size=1m) ;;
    disk | tfull) extra+=(--tmpfs '/small:size=85m' --tmpfs '/ro:ro,size=5m') ;;
  esac
  [ -z "${NET:-}" ] || [[ " ${extra[*]} " == *" --network "* ]] || extra+=(--network "$NET")
  timeout "${LIMIT:-480}" docker run --rm --init --cpus "$cpus" -e "SEED=${SEED:-}" -e "COUNT=${COUNT:-}" -e "ONLY=${ONLY:-}" -e "STORY=${STORY:-}" -e "PART=${PART:-}" -e "PARTS=${PARTS:-}" -e "LONG=${LONG:-}" --shm-size 512m --security-opt label=disable "${extra[@]}" \
    -v "$pkg:/pkg:ro" -v "$here:/tests:ro" -v "$here/../ui-smoke-settings.json:/srv/settings.json:ro" -v "$pkg/$files:/srv/files:ro" \
    "$image" bash /tests/inside.sh "/tests/$script.py" "$1" > "$logs/$script-$1.txt" 2>&1
  echo "$?" > "$logs/$script-$1.code"
}

for name in "$@"; do
  while [ "$(jobs -rp | wc -l)" -ge "$at_once" ]; do sleep 1; done
  one "$name" &
done
wait

bad=()
for name in "$@"; do
  grep -vE 'SpiRegistry|at-spi2' "$logs/$script-$name.txt"
  [ "$(cat "$logs/$script-$name.code")" = 0 ] || bad+=("$name")
done
if [ "${#bad[@]}" -gt 0 ]; then
  echo "::error::$script: ${bad[*]} failed"
  exit 1
fi
echo "$script: all ${#} scenarios passed"
