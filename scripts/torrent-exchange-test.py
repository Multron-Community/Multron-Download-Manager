#!/usr/bin/env python3
import argparse
import base64
import hashlib
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEST = "torrent::tests::live_exchange_with_one_peer"
PIECE = 1 << 20
READY = b"Initial check results"
ENCRYPTION = {"required": 1, "off": 2}
PROTOCOL = {"TCP": 1, "uTP": 2}
SEEDED = b"seeding ready"
WAYS = (("we connect", "TCP"), ("we connect", "uTP"), ("it connects", "TCP"), ("it connects", "uTP"), ("it downloads from us", "TCP"),
        ("it downloads from us", "uTP"), ("magnet only", "TCP"), ("magnet only", "uTP"))
CASES = [(way, protocol, encryption) for way, protocol in WAYS for encryption in ENCRYPTION]


def free_port():
    while True:
        with socket.socket() as tcp, socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp:
            tcp.bind(("127.0.0.1", 0))
            port = tcp.getsockname()[1]
            try:
                udp.bind(("127.0.0.1", port))
            except OSError:
                continue
            return port


def make_torrent(folder, size):
    data = os.urandom(size)
    (folder / "data.bin").write_bytes(data)
    pieces = b"".join(hashlib.sha1(data[i:i + PIECE]).digest() for i in range(0, size, PIECE))
    info = b"d6:lengthi%de4:name8:data.bin12:piece lengthi%de6:pieces%d:%se" % (size, PIECE, len(pieces), pieces)
    torrent = folder / "data.torrent"
    torrent.write_bytes(b"d4:info" + info + b"e")
    return torrent, hashlib.sha1(info).hexdigest()


class QBittorrent:
    def __init__(self, program, base):
        self.port, self.bt = free_port(), free_port()
        conf = base / "qBittorrent" / "config"
        conf.mkdir(parents=True)
        salt = os.urandom(16)
        secret = hashlib.pbkdf2_hmac("sha512", os.urandom(16).hex().encode(), salt, 100000)
        password = f"{base64.b64encode(salt).decode()}:{base64.b64encode(secret).decode()}"
        text = (f"[BitTorrent]\nSession\\Port={self.bt}\nSession\\QueueingSystemEnabled=false\nSession\\DHTEnabled=false\nSession\\LSDEnabled=false\n"
                f"Session\\PeXEnabled=false\n[Network]\nPortForwardingEnabled=false\n[LegalNotice]\nAccepted=true\n"
                f"[Preferences]\nWebUI\\Enabled=true\nWebUI\\Address=127.0.0.1\nWebUI\\Port={self.port}\nWebUI\\LocalHostAuth=false\nWebUI\\Username=test\n"
                f'WebUI\\Password_PBKDF2="@ByteArray({password})"\n')
        (conf / ("qBittorrent.ini" if os.name == "nt" else "qBittorrent.conf")).write_text(text, encoding="utf-8")
        self.log = open(base / "qbittorrent.log", "wb")
        self.process = subprocess.Popen([program, f"--profile={base}"], stdout=self.log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)

    def ask(self, path, fields=None, file=None):
        headers = {"Referer": f"http://127.0.0.1:{self.port}"}
        data = None
        if file:
            edge = "edge" + os.urandom(8).hex()
            data = b"".join(f'--{edge}\r\nContent-Disposition: form-data; name="{k}"\r\n\r\n{v}\r\n'.encode() for k, v in fields.items())
            data += f'--{edge}\r\nContent-Disposition: form-data; name="torrents"; filename="t.torrent"\r\nContent-Type: application/x-bittorrent\r\n\r\n'.encode()
            data += file.read_bytes() + f"\r\n--{edge}--\r\n".encode()
            headers["Content-Type"] = f"multipart/form-data; boundary={edge}"
        elif fields is not None:
            data = urllib.parse.urlencode(fields).encode()
        with urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{self.port}/api/v2/{path}", data=data, headers=headers), timeout=10) as r:
            return r.read()

    def read(self, path):
        return json.loads(self.ask(path))

    def wait(self, what, check, seconds=40):
        end, last = time.time() + seconds, None
        while time.time() < end:
            if self.process.poll() is not None:
                raise RuntimeError(f"qBittorrent ended with code {self.process.returncode}")
            try:
                if check():
                    return
            except (OSError, ValueError, LookupError) as e:
                last = e
            time.sleep(0.3)
        raise RuntimeError(f"qBittorrent: {what} took more than {seconds} s ({last})")

    def stop(self):
        self.process.terminate()
        try:
            self.process.wait(15)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait(10)
        self.log.close()


def build():
    done = subprocess.run(["cargo", "test", "--manifest-path", str(ROOT / "src-tauri" / "Cargo.toml"), "--lib", "--no-run", "--message-format=json"],
                          stdout=subprocess.PIPE, text=True, encoding="utf-8")
    for line in done.stdout.splitlines():
        message = json.loads(line) if line.startswith("{") else {}
        if message.get("executable") and message.get("target", {}).get("name") == "multron_lib":
            return message["executable"]
    raise SystemExit("the tests of the app could not be built")


def file_sha1(path):
    h = hashlib.sha1()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def upload(binary, program, folder, torrent, info_hash, protocol, encryption, seconds, keep):
    base = Path(tempfile.mkdtemp(prefix="exchange-"))
    other = QBittorrent(program, base)
    ours = None
    stop = base / "stop"
    target = base / "received"
    target.mkdir()
    try:
        other.wait("starting", lambda: other.read("app/preferences"))
        wanted = {"encryption": ENCRYPTION[encryption], "bittorrent_protocol": PROTOCOL[protocol], "dht": False, "lsd": False, "pex": False}
        other.ask("app/setPreferences", {"json": json.dumps(wanted)})
        port = free_port()
        env = {**os.environ, "MULTRON_TORRENT_FILE": str(torrent), "MULTRON_TORRENT_SEED_DIR": str(folder), "MULTRON_TORRENT_STOP": str(stop),
               "MULTRON_TORRENT_PORT": str(port), "RUST_LOG": "librqbit=debug", "TMPDIR": str(base), "TEMP": str(base), "TMP": str(base)}
        if protocol == "uTP":
            env["MULTRON_TORRENT_UTP"] = "1"
        log = base / "ours.log"
        with open(log, "wb") as out:
            ours = subprocess.Popen([binary, "--ignored", "--exact", "--nocapture", TEST], env=env, stdout=out, stderr=subprocess.STDOUT)
            end = time.time() + 60
            while SEEDED not in log.read_bytes():
                if ours.poll() is not None or time.time() > end:
                    raise RuntimeError("the app did not start seeding")
                time.sleep(0.2)
            begin = time.time()
            other.ask("torrents/add", {"savepath": str(target), "paused": "false"}, torrent)
            other.wait("adding the torrent", lambda: len(other.read("torrents/info")) == 1)
            end, done, asked, seen = time.time() + seconds, False, 0, set()
            while time.time() < end and ours.poll() is None:
                if time.time() - asked > 3:
                    other.ask("torrents/addPeers", {"hashes": info_hash, "peers": f"127.0.0.1:{port}"})
                    asked = time.time()
                for peer in other.read(f"sync/torrentPeers?hash={info_hash}").get("peers", {}).values():
                    if peer.get("connection"):
                        seen.add(("uTP" if "TP" in peer["connection"] else "TCP", "E" in peer.get("flags", "").split()))
                info = other.read("torrents/info")[0]
                if info["progress"] >= 1 and "checking" not in info["state"]:
                    done = True
                    break
                time.sleep(0.3)
            took = time.time() - begin
            stop.touch()
            try:
                ours.wait(30)
            except subprocess.TimeoutExpired:
                pass
        text = re.sub(r"\x1b\[[0-9;]*m", "", log.read_text(encoding="utf-8", errors="replace"))
        if keep:
            keep.write_text(text, encoding="utf-8")
        problems = []
        if not done:
            problems.append(f"qBittorrent did not get the whole file from us within {seconds} s")
        else:
            got = [p for p in target.rglob("*") if p.is_file() and not p.name.endswith(".!qB")]
            want = [p for p in folder.iterdir() if p.is_file() and p.suffix != ".torrent"]
            if len(got) != 1 or not want or file_sha1(got[0]) != file_sha1(want[0]):
                problems.append("the file qBittorrent received is not the same as ours")
        if seen and (protocol, encryption == "required") not in seen:
            problems.append(f"expected {protocol}, encryption {encryption}, but qBittorrent saw {sorted(seen)}")
        if done and not seen:
            problems.append("qBittorrent never listed the app as a connected peer")
        sent = re.search(r"seeded (\d+) bytes", text)
        if done and (not sent or int(sent[1]) == 0):
            problems.append("the app says it sent nothing")
        if problems:
            print("\n".join(text.splitlines()[-40:]))
        return took, problems
    finally:
        if ours and ours.poll() is None:
            ours.kill()
            ours.wait(10)
        other.stop()
        shutil.rmtree(base, ignore_errors=True)


def qbittorrent_download(program, folder, torrent, info_hash, protocol, encryption, seconds):
    base = Path(tempfile.mkdtemp(prefix="exchange-"))
    seed_base, get_base = base / "seed", base / "get"
    seed_base.mkdir()
    get_base.mkdir()
    target = base / "received"
    target.mkdir()
    seed = get = None
    try:
        seed, get = QBittorrent(program, seed_base), QBittorrent(program, get_base)
        wanted = {"encryption": ENCRYPTION[encryption], "bittorrent_protocol": PROTOCOL[protocol], "dht": False, "lsd": False, "pex": False}
        for q in (seed, get):
            q.wait("starting", lambda q=q: q.read("app/preferences"))
            q.ask("app/setPreferences", {"json": json.dumps(wanted)})
        seed.ask("torrents/add", {"savepath": str(folder)}, torrent)
        seed.wait("checking the file", lambda: seed.read("torrents/info")[0]["progress"] == 1 and "checking" not in seed.read("torrents/info")[0]["state"])
        time.sleep(3)
        begin = time.time()
        get.ask("torrents/add", {"savepath": str(target)}, torrent)
        get.wait("adding the torrent", lambda: len(get.read("torrents/info")) == 1)
        end, asked = begin + seconds, 0
        while time.time() < end:
            if time.time() - asked > 0.3 and not get.read(f"sync/torrentPeers?hash={info_hash}").get("peers"):
                get.ask("torrents/addPeers", {"hashes": info_hash, "peers": f"127.0.0.1:{seed.bt}"})
                asked = time.time()
            info = get.read("torrents/info")[0]
            if info["progress"] >= 1 and "checking" not in info["state"]:
                return time.time() - begin
            time.sleep(0.1)
        return None
    finally:
        for q in (seed, get):
            if q:
                q.stop()
        shutil.rmtree(base, ignore_errors=True)


def exchange(case, binary, program, folder, torrent, info_hash, seconds, keep):
    way, protocol, encryption = case
    if way == "it downloads from us":
        return upload(binary, program, folder, torrent, info_hash, protocol, encryption, seconds, keep)
    base = Path(tempfile.mkdtemp(prefix="exchange-"))
    other = QBittorrent(program, base)
    ours = None
    try:
        other.wait("starting", lambda: other.read("app/preferences"))
        wanted = {"encryption": ENCRYPTION[encryption], "bittorrent_protocol": PROTOCOL[protocol], "dht": False, "lsd": False, "pex": False}
        other.ask("app/setPreferences", {"json": json.dumps(wanted)})
        got = other.read("app/preferences")
        if any(got.get(k) != v for k, v in wanted.items()):
            raise RuntimeError("qBittorrent did not take the settings")
        other.ask("torrents/add", {"savepath": str(folder)}, torrent)
        other.wait("checking the file", lambda: other.read("torrents/info")[0]["progress"] == 1 and "checking" not in other.read("torrents/info")[0]["state"])
        time.sleep(3)
        env = {**os.environ, "MULTRON_TORRENT_FILE": str(torrent), "RUST_LOG": "librqbit=debug", "TMPDIR": str(base), "TEMP": str(base), "TMP": str(base)}
        port = free_port()
        env["MULTRON_TORRENT_PORT"] = str(port)
        if protocol == "uTP":
            env["MULTRON_TORRENT_UTP"] = "1"
        if way in ("we connect", "magnet only"):
            env["MULTRON_TORRENT_PEER"] = f"127.0.0.1:{other.bt}"
        if way == "magnet only":
            env["MULTRON_TORRENT_MAGNET"] = f"magnet:?xt=urn:btih:{info_hash}"
        log = base / "ours.log"
        seen = set()
        with open(log, "wb") as out:
            ours = subprocess.Popen([binary, "--ignored", "--exact", "--nocapture", TEST], env=env, stdout=out, stderr=subprocess.STDOUT)
            end, ready = time.time() + seconds, False
            while ours.poll() is None and time.time() < end:
                if way == "it connects" and (ready := ready or READY in log.read_bytes()):
                    other.ask("torrents/addPeers", {"hashes": info_hash, "peers": f"127.0.0.1:{port}"})
                for peer in other.read(f"sync/torrentPeers?hash={info_hash}").get("peers", {}).values():
                    if peer.get("connection"):
                        seen.add(("uTP" if "TP" in peer["connection"] else "TCP", "E" in peer.get("flags", "").split()))
                time.sleep(0.15)
        text = re.sub(r"\x1b\[[0-9;]*m", "", log.read_text(encoding="utf-8", errors="replace"))
        if keep:
            keep.write_text(text, encoding="utf-8")
        done = re.search(r"finished true after ([\d.]+) s", text)
        problems = []
        if not done:
            problems.append(f"the file did not arrive within {seconds} s")
        if seen and (protocol, encryption == "required") not in seen:
            problems.append(f"expected {protocol}, encryption {encryption}, but qBittorrent saw {sorted(seen)}")
        if problems:
            print("\n".join(text.splitlines()[-40:]))
        return (float(done[1]) if done else None), problems
    finally:
        if ours and ours.poll() is None:
            ours.kill()
            ours.wait(10)
        other.stop()
        shutil.rmtree(base, ignore_errors=True)


def one_run(took, seconds):
    return f"{took:.1f} s" if took else f"not finished in {seconds} s"


def middle(times, seconds):
    done = sum(t is not None for t in times)
    took = sorted(t or float("inf") for t in times)[len(times) // 2]
    return f"{f'{took:.1f} s' if took < float('inf') else f'more than {seconds} s'} ({done} of {len(times)} finished)"


def main():
    ap = argparse.ArgumentParser(description="Swaps a file with a real qBittorrent on this computer: the app downloads from it and seeds to it, over "
                                 "TCP and uTP, with encryption required and turned off, with either side opening the connection, and from a bare "
                                 "magnet link whose file list comes from qBittorrent. Nothing leaves the computer.")
    ap.add_argument("--qbittorrent", default="qbittorrent-nox", help="qBittorrent program (default qbittorrent-nox)")
    ap.add_argument("--test-binary", help="built unit tests of the app (default: build them)")
    ap.add_argument("--size", type=int, default=64, help="size of the file in MB (default 64)")
    ap.add_argument("--seconds", type=int, default=50, help="longest time for one download (default 50)")
    ap.add_argument("--attempts", type=int, default=2, help="tries for each case (default 2)")
    ap.add_argument("--only", default="", metavar="TEXT", help="run only the cases with this text in their name, such as uTP")
    ap.add_argument("--logs", metavar="DIR", help="keep the log of every download in this folder")
    ap.add_argument("--compare", type=int, default=0, metavar="N", help="instead of the cases, time N downloads from one qBittorrent "
                    "seed by the app and by a second qBittorrent, over TCP and uTP, and print the median of each")
    args = ap.parse_args()
    if args.logs:
        Path(args.logs).mkdir(parents=True, exist_ok=True)
    program = shutil.which(args.qbittorrent) or sys.exit(f"{args.qbittorrent} is not installed")
    binary = args.test_binary or build()
    folder = Path(tempfile.mkdtemp(prefix="exchange-data-"))
    cases = {f"{way}, {protocol}, encryption {encryption}": (way, protocol, encryption) for way, protocol, encryption in CASES}
    cases = {label: case for label, case in cases.items() if args.only in label} or sys.exit(f"no case has {args.only!r} in its name")
    failed = 0
    try:
        torrent, info_hash = make_torrent(folder, args.size << 20)
        if args.compare:
            rows = []
            for protocol in [p for p in ("TCP", "uTP") if args.only in p or args.only not in ("TCP", "uTP")]:
                ours, theirs = [], []
                for _ in range(args.compare):
                    took = None
                    try:
                        took, problems = exchange(("we connect", protocol, "required"), binary, program, folder, torrent, info_hash, args.seconds, None)
                        took = None if problems else took
                    except (RuntimeError, OSError, LookupError, ValueError) as e:
                        print(f"  app, {protocol}: {e}", flush=True)
                    ours.append(took)
                    took = None
                    try:
                        took = qbittorrent_download(program, folder, torrent, info_hash, protocol, "required", args.seconds)
                    except (RuntimeError, OSError, LookupError, ValueError) as e:
                        print(f"  qBittorrent, {protocol}: {e}", flush=True)
                    theirs.append(took)
                    print(f"  {protocol}: app {one_run(ours[-1], args.seconds)}, qBittorrent {one_run(theirs[-1], args.seconds)}", flush=True)
                rows.append((protocol, ours, theirs))
            print(f"\n{args.size} MB from one qBittorrent seed on this computer, encryption on, median of {args.compare}:")
            for protocol, a, b in rows:
                print(f"  {protocol}: Multron {middle(a, args.seconds)}, qBittorrent {middle(b, args.seconds)}")
            if any(all(t is None for t in a) for _, a, _ in rows):
                sys.exit("the app did not finish a comparison download")
            return
        for label, case in cases.items():
            for attempt in range(1, args.attempts + 1):
                try:
                    took, problems = exchange(case, binary, program, folder, torrent, info_hash, args.seconds,
                                              args.logs and Path(args.logs) / f"{label.replace(', ', '-').replace(' ', '-')}.log")
                except (RuntimeError, OSError, LookupError, ValueError) as e:
                    took, problems = None, [str(e)]
                if not problems:
                    print(f"  ok   {label}: {args.size} MB in {took:.1f} s", flush=True)
                    break
                print(f"  {'FAIL' if attempt == args.attempts else 'again'} {label}: {'; '.join(problems)}", flush=True)
            else:
                failed += 1
    finally:
        shutil.rmtree(folder, ignore_errors=True)
    if failed:
        sys.exit(f"Torrent exchange test failed: {failed} of {len(cases)} cases")
    print("Torrent exchange test passed")


if __name__ == "__main__":
    main()
