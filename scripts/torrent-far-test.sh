#!/usr/bin/env bash
set -eu

binary=${1:?usage: torrent-far-test.sh <test binary> [size in MB, default 192] [round trip in ms, default 250] [cases, default "TCP uTP"] [rate, default 400mbit]}
size=${2:-192}
trip=${3:-250}
cases=${4:-TCP uTP}
rate=${5:-400mbit}
test=torrent::tests::live_exchange_with_one_peer
work=$(mktemp -d)
failed=0

# shellcheck disable=SC2329
cleanup() {
  for n in near far; do ip netns del "$n$$" 2> /dev/null || true; done
  rm -rf "$work"
}
trap cleanup EXIT

near=near$$
far=far$$
ip netns add "$near"
ip netns add "$far"
ip link add n0 netns "$near" type veth peer name f0 netns "$far"
ip -n "$near" addr add 10.78.0.1/24 dev n0
ip -n "$far" addr add 10.78.0.2/24 dev f0
for side in "$near:n0" "$far:f0"; do
  ns=${side%:*}
  dev=${side#*:}
  ip -n "$ns" link set lo up
  ip -n "$ns" link set "$dev" up
  ip netns exec "$ns" tc qdisc add dev "$dev" root netem delay "$((trip / 2))ms" rate "$rate" limit 40000
  ip netns exec "$ns" sysctl -qw net.ipv4.tcp_rmem="4096 131072 33554432" net.ipv4.tcp_wmem="4096 65536 33554432"
done

python3 - "$work" "$size" << 'PY'
import hashlib
import os
import random
import sys

folder, size = sys.argv[1], int(sys.argv[2]) << 20
os.mkdir(f"{folder}/data")
piece = 1 << 20
source = random.Random(7)
hashes = []
with open(f"{folder}/data/far.bin", "wb") as out:
    for _ in range(size // piece):
        block = source.randbytes(piece)
        hashes.append(hashlib.sha1(block).digest())
        out.write(block)
pieces = b"".join(hashes)
info = b"d6:lengthi%de4:name7:far.bin12:piece lengthi%de6:pieces%d:%se" % (size, piece, len(pieces), pieces)
with open(f"{folder}/far.torrent", "wb") as out:
    out.write(b"d4:info" + info + b"e")
PY

fetch() {
  protocol=$1
  window=$2
  dir="$work/$protocol-$window"
  mkdir -p "$dir/seed" "$dir/get"
  export MULTRON_TORRENT_FILE="$work/far.torrent"
  unset MULTRON_TORRENT_UTP MULTRON_TORRENT_WINDOW
  if [ "$protocol" = uTP ]; then export MULTRON_TORRENT_UTP=1; fi
  ip netns exec "$far" tc qdisc del dev f0 clsact 2> /dev/null || true
  if [ "$protocol" = uTP ]; then
    ip netns exec "$far" tc qdisc add dev f0 clsact
    ip netns exec "$far" tc filter add dev f0 ingress protocol ip u32 match ip protocol 6 0xff action drop
  fi
  rm -f "$work/stop"
  TMPDIR="$dir/seed" MULTRON_TORRENT_SEED_DIR="$work/data" MULTRON_TORRENT_PORT=22255 MULTRON_TORRENT_STOP="$work/stop" \
    ip netns exec "$far" "$binary" --ignored --exact --nocapture "$test" > "$dir/seed.log" 2>&1 &
  seed=$!
  for _ in $(seq 1 300); do
    if grep -q "seeding ready" "$dir/seed.log"; then break; fi
    sleep 0.1
  done
  if [ "$window" != auto ]; then export MULTRON_TORRENT_WINDOW="$window"; fi
  TMPDIR="$dir/get" MULTRON_TORRENT_PEER=10.78.0.2:22255 timeout 170 \
    ip netns exec "$near" "$binary" --ignored --exact --nocapture "$test" > "$dir/get.log" 2>&1 || true
  touch "$work/stop"
  wait "$seed" || true
  took=$(sed -nE 's/^finished true after ([0-9.]+) s.*/\1/p' "$dir/get.log")
  if [ -z "$took" ]; then
    echo "::error::$protocol did not finish"
    tail -n 15 "$dir/get.log" "$dir/seed.log"
    failed=1
    took=999
  fi
}

for protocol in $cases; do
  fetch "$protocol" 128
  fixed=$took
  fetch "$protocol" auto
  awk "BEGIN {printf \"$protocol, ${trip} ms away, ${size} MB: 128 requests $fixed s (%.1f MB/s), growing $took s (%.1f MB/s)\n\", $size / $fixed, $size / $took}"
  most=1.1
  if [ "$protocol" = TCP ] && [ "$trip" -ge 200 ]; then most=0.75; fi
  if awk "BEGIN {exit !($took > $fixed * $most)}"; then
    echo "::error::asking a far sender for more at once did not help"
    failed=1
  fi
done
exit "$failed"
