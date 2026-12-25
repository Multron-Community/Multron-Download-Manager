#!/usr/bin/env python3
import argparse
import importlib.util
import json
import os
import re
import shutil
import socket
import statistics
import subprocess
import tempfile
import threading
import time
from pathlib import Path

spec = importlib.util.spec_from_file_location("exchange", Path(__file__).with_name("torrent-exchange-test.py"))
exchange = importlib.util.module_from_spec(spec)
spec.loader.exec_module(exchange)
HOSTS = ("1.1.1.1", "9.9.9.9", "151.101.1.140")
TEST = "torrent::tests::live_speed_of_a_torrent_file"


def reach(host):
    try:
        socket.create_connection((host, 443), 4).close()
        return True
    except OSError:
        return False


class LineWatch:
    def __init__(self):
        self.tries, self.done = [], threading.Event()
        self.thread = threading.Thread(target=self.run)
        self.thread.start()

    def run(self):
        while not self.done.wait(3):
            self.tries.append(reach(HOSTS[len(self.tries) % len(HOSTS)]))

    def stop(self):
        self.done.set()
        self.thread.join()
        return sum(self.tries), len(self.tries)


def rest(seconds):
    time.sleep(seconds)
    end = time.time() + 180
    while time.time() < end:
        if all(reach(h) for h in HOSTS):
            return
        time.sleep(10)
    raise SystemExit("the internet connection does not work")


def multron(binary, torrent, seconds, base):
    env = {**os.environ, "MULTRON_TORRENT_FILE": str(torrent), "MULTRON_TORRENT_SECS": str(seconds), "MULTRON_TORRENT_APP": "1",
           "TMPDIR": str(base), "TEMP": str(base), "TMP": str(base)}
    out = subprocess.run([binary, "--ignored", "--exact", "--nocapture", TEST], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                         text=True, encoding="utf-8", errors="replace", timeout=seconds + 120).stdout
    got, marks = 0, []
    for speed in re.findall(r"real +(\d+) KB/s", out):
        got += int(speed)
        marks.append(got)
    if not marks:
        raise RuntimeError(out[-800:])
    return marks


def qbittorrent(program, torrent, seconds, base):
    other = exchange.QBittorrent(program, base)
    try:
        other.wait("starting", lambda: other.read("app/preferences"))
        other.ask("app/setPreferences", {"json": json.dumps({"dht": True, "lsd": True, "pex": True})})
        time.sleep(3)
        other.ask("torrents/add", {"savepath": str(base / "out")}, torrent)
        start, marks = time.time(), []
        for second in range(1, seconds + 1):
            time.sleep(max(0, start + second - time.time()))
            found = other.read("torrents/info")
            marks.append(int(found[0]["completed"] / 1024) if found else 0)
        return marks
    finally:
        other.stop()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("torrent", type=Path, nargs="+")
    parser.add_argument("--qbittorrent", required=True)
    parser.add_argument("--test-binary")
    parser.add_argument("--seconds", type=int, default=45)
    parser.add_argument("--rounds", type=int, default=2)
    parser.add_argument("--rest", type=int, default=90)
    args = parser.parse_args()
    binary = str(Path(args.test_binary or exchange.build()).resolve())
    for torrent in args.torrent:
        print(f"== {torrent.name}", flush=True)
        sums = {"Multron": [], "qBittorrent": []}
        for turn in range(args.rounds):
            order = ["Multron", "qBittorrent"]
            for name in order if turn % 2 == 0 else order[::-1]:
                rest(args.rest)
                watch = LineWatch()
                base = Path(tempfile.mkdtemp(prefix="speed-"))
                try:
                    marks = multron(binary, torrent.resolve(), args.seconds, base) if name == "Multron" else qbittorrent(args.qbittorrent, torrent.resolve(), args.seconds, base)
                finally:
                    shutil.rmtree(base, ignore_errors=True)
                    good, tries = watch.stop()
                first = next((i + 1 for i, v in enumerate(marks) if v >= 1024), None)
                early = marks[min(14, len(marks) - 1)]
                print(f"{name:>11}: first MB after {first} s, {early // 1024} MB in 15 s, {marks[-1] // 1024} MB in {args.seconds} s, {marks[-1] // args.seconds} KB/s, sites {good} of {tries}", flush=True)
                sums[name].append((early, marks[-1]))
        for i, what in enumerate(("in the first 15 s", f"in {args.seconds} s")):
            ours, theirs = ([r[i] for r in sums[n] if r[1]] for n in ("Multron", "qBittorrent"))
            if ours and theirs:
                print(f"Multron got {statistics.median(ours) / max(statistics.median(theirs), 1):.2f} times what qBittorrent got {what} (middle of {len(ours)} and {len(theirs)} rounds with data)", flush=True)


if __name__ == "__main__":
    main()
