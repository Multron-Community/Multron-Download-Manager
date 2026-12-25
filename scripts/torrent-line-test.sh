#!/usr/bin/env bash
set -eu

binary=${1:?usage: torrent-line-test.sh <test binary> [rate, default 5mbit] [cases, default "00 10 01 11"] [folder for the logs] [loss of the far leechers in percent, default all 0]}
rate=${2:-5mbit}
cases=${3:-00 10 01 11}
logs=${4:-}
peers_lose=$(tr -d " 0" <<< "${5:-}")
read -r -a far <<< "0 ${5:-0 0 0 0 0 0 0}"
leechers=8
if [ ! -x "$binary" ]; then
  echo "::error::$binary is not a program"
  exit 1
fi
work=$(mktemp -d)
failed=0

# shellcheck disable=SC2329
cleanup() {
  for n in seed line $(seq 1 "$leechers"); do ip netns del "lt$n" 2> /dev/null || true; done
  rm -rf "$work"
}
trap cleanup EXIT

ip netns add ltline
for n in seed $(seq 1 "$leechers"); do
  ip netns add "lt$n"
  ip link add "v$n" type veth peer name eth0 netns "lt$n"
  ip link set "v$n" netns ltline
  ip -n "lt$n" link set lo up
  ip -n "lt$n" link set eth0 up
  ip -n ltline link set "v$n" up
  if [ "$n" = seed ]; then net=100; else net=$n; fi
  ip -n ltline addr add "10.77.$net.1/24" dev "v$n"
  ip -n "lt$n" addr add "10.77.$net.2/24" dev eth0
  ip -n "lt$n" route add default via "10.77.$net.1"
  ip netns exec "lt$n" ethtool -K eth0 tso off gso off gro off > /dev/null 2>&1 || true
done
ip netns exec ltline sysctl -qw net.ipv4.ip_forward=1
ip -n ltseed link set eth0 mtu 1480
for n in $(seq 1 "$leechers"); do ip -n ltline link set "v$n" mtu 1500; done
ip netns exec ltline tc qdisc add dev vseed handle ffff: ingress
ip netns exec ltline tc filter add dev vseed parent ffff: protocol ip u32 match u32 0 0 \
  police rate "$rate" burst 32k drop flowid :1
for n in $(seq 1 "$leechers"); do
  ip netns exec ltline tc qdisc add dev "v$n" root netem delay 15ms loss "${far[$((n - 1))]}%"
done

run() {
  spare=$1
  utp=$2
  dir="$work/$spare$utp"
  mkdir -p "$dir"
  export MULTRON_LINE_DIR="$dir" MULTRON_LINE_SPARE="$spare" MULTRON_LINE_UTP="${utp/2/1}"
  for n in $(seq 1 "$leechers"); do
    ip netns exec ltline tc filter del dev "v$n" ingress 2> /dev/null || true
    if [ "$utp" = 2 ]; then
      ip netns exec ltline tc qdisc replace dev "v$n" clsact 2> /dev/null || true
      ip netns exec ltline tc filter add dev "v$n" ingress protocol ip u32 match ip protocol 6 0xff action drop
    fi
  done
  test=torrent::tests::upload_over_a_narrow_line
  pids=()
  MULTRON_LINE_ROLE=seed ip netns exec ltseed "$binary" --ignored --exact --nocapture "$test" > "$dir/seed.log" 2>&1 &
  pids+=($!)
  for n in $(seq 1 "$leechers"); do
    MULTRON_LINE_ROLE="leech$n" MULTRON_LINE_SEED=10.77.100.2:22255 \
      ip netns exec "lt$n" "$binary" --ignored --exact --nocapture "$test" > "$dir/leech$n.log" 2>&1 &
    pids+=($!)
  done
  for _ in $(seq 1 300); do
    if [ -f "$dir/line.torrent" ]; then break; fi
    sleep 0.2
  done
  sleep 20
  loss=$(ip netns exec ltseed ping -q -s 600 -i 0.05 -c 1000 10.77.1.2 | sed -nE 's/.* ([0-9.]+)% packet loss.*/\1/p')
  for p in "${pids[@]}"; do wait "$p" || { failed=1; tail -n 20 "$dir"/*.log; }; done
  speed=$(sed -nE 's/^up ([0-9]+) KB.*/\1/p' "$dir/seed.log" | tail -n 50 | awk '{s+=$1} END {printf "%d", s/NR}')
  held=$(sed -nE 's/.*held at (.*) KB.*/\1/p' "$dir/seed.log" | tail -n 1)
  split=$(ip netns exec ltseed nstat -asz IpFragCreates | awk '/IpFragCreates/ {print $2}')
  if [ -n "$logs" ]; then cp "$dir/seed.log" "$logs/seed-$spare$utp.log"; fi
  echo "leave room $spare, uTP $utp: $loss% of other packets lost, upload $speed KB/s, held at $held, $split packets split"
  if [ "${speed:-0}" = 0 ]; then
    echo "::error::nothing was uploaded"
    failed=1
  fi
  if [ "${split:-1}" != 0 ]; then
    echo "::error::packets were larger than the line takes"
    failed=1
  fi
}

before=
fast=
for c in $cases; do
  run "${c%?}" "${c#?}"
  if [ "${c%?}" = 0 ]; then
    before=$loss
    fast=$speed
  elif awk "BEGIN {exit !($loss > 2 || (\"$peers_lose\" == \"\" && ${before:-100} >= 1.5 && $loss * 3 > ${before:-100}) || $speed < ${fast:-0} * 0.75)}"; then
    echo "::error::leaving room on the line did not work"
    failed=1
  fi
done
exit "$failed"
