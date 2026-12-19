#!/usr/bin/env python3
import argparse
import base64
import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FRONTEND = ROOT / "frontend"
OUT = ROOT / "docs" / "screenshots"
GB = 1024 ** 3
MB = 1024 ** 2
KB = 1024


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait_port(port, seconds=60):
    end = time.time() + seconds
    while time.time() < end:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=1):
                return
        except OSError:
            time.sleep(0.2)
    raise SystemExit(f"nothing answered on port {port}")


class WebSocket:
    def __init__(self, url):
        rest = url.split("://", 1)[1]
        host, path = rest.split("/", 1)
        name, port = host.rsplit(":", 1)
        self.sock = socket.create_connection((name, int(port)))
        key = base64.b64encode(os.urandom(16)).decode()
        self.sock.sendall(
            (
                f"GET /{path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
            ).encode()
        )
        head = b""
        while b"\r\n\r\n" not in head:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise SystemExit("the browser closed the DevTools connection")
            head += chunk
        if b" 101 " not in head.split(b"\r\n", 1)[0]:
            raise SystemExit("the browser refused the DevTools connection")
        self.buffer = head.split(b"\r\n\r\n", 1)[1]

    def send(self, text):
        data = text.encode()
        mask = os.urandom(4)
        n = len(data)
        if n < 126:
            header = struct.pack("!BB", 0x81, 0x80 | n)
        elif n < 65536:
            header = struct.pack("!BBH", 0x81, 0x80 | 126, n)
        else:
            header = struct.pack("!BBQ", 0x81, 0x80 | 127, n)
        masked = bytes(b ^ mask[i % 4] for i, b in enumerate(data))
        self.sock.sendall(header + mask + masked)

    def read(self, n):
        while len(self.buffer) < n:
            chunk = self.sock.recv(1 << 20)
            if not chunk:
                raise SystemExit("the browser closed the DevTools connection")
            self.buffer += chunk
        out, self.buffer = self.buffer[:n], self.buffer[n:]
        return out

    def receive(self):
        parts = []
        while True:
            b1, b2 = self.read(2)
            n = b2 & 0x7F
            if n == 126:
                n = struct.unpack("!H", self.read(2))[0]
            elif n == 127:
                n = struct.unpack("!Q", self.read(8))[0]
            if b2 & 0x80:
                mask = self.read(4)
                payload = bytes(b ^ mask[i % 4] for i, b in enumerate(self.read(n)))
            else:
                payload = self.read(n)
            opcode = b1 & 0x0F
            if opcode == 8:
                raise SystemExit("the browser closed the DevTools connection")
            if opcode in (9, 10):
                continue
            parts.append(payload)
            if b1 & 0x80:
                return b"".join(parts).decode()


class Page:
    def __init__(self, url):
        self.ws = WebSocket(url)
        self.next = 0

    def call(self, method, **params):
        self.next += 1
        me = self.next
        self.ws.send(json.dumps({"id": me, "method": method, "params": params}))
        while True:
            msg = json.loads(self.ws.receive())
            if msg.get("id") == me:
                if "error" in msg:
                    raise RuntimeError(f"{method}: {msg['error'].get('message')}")
                return msg.get("result", {})

    def eval(self, expression):
        r = self.call("Runtime.evaluate", expression=expression, awaitPromise=True, returnByValue=True)
        if "exceptionDetails" in r:
            d = r["exceptionDetails"]
            raise RuntimeError((d.get("exception") or {}).get("description") or d.get("text"))
        return r.get("result", {}).get("value")


def find_browser(given):
    candidates = [given, os.environ.get("CHROME"), "google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge",
                  "C:/Program Files/Google/Chrome/Application/chrome.exe", "C:/Program Files (x86)/Google/Chrome/Application/chrome.exe",
                  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
                  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"]
    for c in filter(None, candidates):
        if os.path.isabs(c) or "/" in c:
            if os.path.exists(c):
                return c
        elif shutil.which(c):
            return shutil.which(c)
    raise SystemExit("no Chrome, Chromium or Edge found; pass --browser or set CHROME")


def app_version():
    return json.loads((ROOT / "src-tauri" / "tauri.conf.json").read_text(encoding="utf-8"))["version"]


def downloads(platform):
    now = int(time.time() * 1000)
    base = {
        "url": "https://example.org/file", "dir": "C:\\Users\\you\\Downloads" if platform == "windows" else "/Users/you/Downloads",
        "threads": 8, "resumable": True, "segments": [], "completedAt": None, "error": None, "referrer": None, "speedLimit": 0,
        "queuePos": None, "media": None, "torrent": None, "sha256Expected": None, "sha256Actual": None, "hashState": "none",
        "scanState": "", "cloudState": "", "speed": 0, "eta": None, "connections": 0, "uploadSpeed": 0, "peers": 0, "seeding": False,
        "phase": None, "itemIndex": None, "itemCount": None, "toolName": None, "toolDownloaded": 0, "toolTotal": None,
    }

    def torrent(name, length, info):
        return {"infoHash": info, "source": f"magnet:?xt=urn:btih:{info}", "torrentFile": None, "onlyFiles": None,
                "files": [{"name": name, "length": length, "included": True}], "uploaded": 120 * MB,
                "trackers": ["https://torrent.ubuntu.com/announce"], "userPaused": False}

    def segments(total, count, done):
        size = total // count
        out = []
        for i in range(count):
            start = i * size
            end = total if i == count - 1 else start + size
            share = done * (0.93 + 0.12 * ((i * 37) % 10) / 10)
            out.append({"start": start, "end": end, "pos": start + min(end - start, int((end - start) * share))})
        return out

    iso = 6 * GB
    marked = "marked"
    items = [
        {**base, "id": "t1", "kind": "torrent", "name": "ubuntu-26.04.1-live-server-amd64.iso", "category": "programs", "status": "active",
         "total": int(2.7 * GB), "downloaded": int(0.62 * GB), "speed": int(3.4 * MB), "eta": 620, "peers": 104, "connections": 104,
         "uploadSpeed": 180 * KB, "torrent": torrent("ubuntu-26.04.1-live-server-amd64.iso", int(2.7 * GB), "3b245504cf5f11bbdbe1201cea6a6bf45aee1bc0")},
        {**base, "id": "h1", "kind": "http", "name": "ubuntu-26.04.1-desktop-amd64.iso", "category": "programs", "status": "active",
         "url": "https://releases.ubuntu.com/26.04.1/ubuntu-26.04.1-desktop-amd64.iso", "total": iso, "downloaded": int(iso * 0.72),
         "speed": int(4.1 * MB), "eta": 410, "connections": 32, "threads": 32, "sha256Expected": "e" * 64, "hashState": "pending",
         "segments": segments(iso, 32, 0.72)},
        {**base, "id": "m1", "kind": "media", "name": "Big Buck Bunny (4K).mp4", "category": "video", "status": "completed",
         "url": "https://www.youtube.com/watch?v=aqz-KE-bpKQ", "total": int(612 * MB), "downloaded": int(612 * MB), "completedAt": now - 300000,
         "media": {"quality": "2160p", "playlist": False, "thumbnail": None, "files": []}},
        {**base, "id": "t2", "kind": "torrent", "name": "debian-13.8.0-amd64-netinst.iso", "category": "programs", "status": "completed",
         "total": 758 * MB, "downloaded": 758 * MB, "completedAt": now - 900000, "seeding": True, "uploadSpeed": 96 * KB, "scanState": marked,
         "torrent": torrent("debian-13.8.0-amd64-netinst.iso", 758 * MB, "6a9759bffd5c0af65319979fb7832189f4f3c35d")},
        {**base, "id": "h2", "kind": "http", "name": "LibreOffice_26.8.3_" + ("MacOS_aarch64.dmg" if platform == "macos" else "Win_x86-64.msi"),
         "category": "programs", "status": "completed", "total": 356 * MB, "downloaded": 356 * MB, "completedAt": now - 1500000,
         "scanState": marked, "cloudState": "clean", "signature": "valid:The Document Foundation" if platform != "macos" else None},
        {**base, "id": "h3", "kind": "http", "name": "big_buck_bunny_1080p_h264.mov.zip", "category": "archives", "status": "completed",
         "total": int(691.5 * MB), "downloaded": int(691.5 * MB), "completedAt": now - 2100000, "scanState": marked,
         "extractState": "done", "extractDetail": "1\n" + base["dir"]},
        {**base, "id": "h4", "kind": "http", "name": "Annual report 2026.pdf", "category": "documents", "status": "queued",
         "total": int(4.2 * MB), "downloaded": 0, "queuePos": 1},
    ]
    for i, d in enumerate(items):
        d["createdAt"] = now - 3600000 - i * 60000
        d["queueOrder"] = i
        if d.get("signature") is None:
            d.pop("signature", None)
    return items


def responses(base, platform):
    out = dict(base)
    out["smartscreen_status"] = "on" if platform == "windows" else "unsupported"
    out["disk_space"] = {"free": int(396.8 * GB), "total": 1000 * GB}
    out["bridge_status"] = {"running": True, "port": 6801, "error": None}
    out["torrent_details"] = {
        "info": {"infoHash": "3b245504cf5f11bbdbe1201cea6a6bf45aee1bc0", "name": "ubuntu-26.04.1-live-server-amd64.iso", "total": int(2.7 * GB),
                 "pieceLength": 262144, "pieces": 11060, "private": False, "comment": "Ubuntu CD releases.ubuntu.com", "createdBy": "mktorrent",
                 "creationDate": 1797000000, "savePath": "C:\\Users\\you\\Downloads", "magnet": "magnet:?xt=urn:btih:3b245504cf5f11bbdbe1201cea6a6bf45aee1bc0",
                 "trackers": ["https://torrent.ubuntu.com/announce", "https://ipv6.torrent.ubuntu.com/announce"]},
        "files": [{"index": 0, "name": "ubuntu-26.04.1-live-server-amd64.iso", "length": int(2.7 * GB), "included": True, "progress": 0.23}],
        "peers": [], "pieces": None,
        "sources": [
            {"kind": "Tracker", "details": "https://torrent.ubuntu.com/announce", "status": "OK", "peers": 271, "seeds": 268, "leechers": 3, "completed": 1, "next": 264, "interval": 300},
            {"kind": "Tracker", "details": "https://ipv6.torrent.ubuntu.com/announce", "status": "OK", "peers": 262, "seeds": 259, "leechers": 3, "completed": 1, "next": 259, "interval": 300},
            {"kind": "DHT", "details": "Mainline DHT", "status": "Online · 151 nodes", "peers": None, "seeds": None, "leechers": None, "completed": None, "next": None, "interval": None},
            {"kind": "LSD", "details": "Local Service Discovery", "status": "Enabled", "peers": None, "seeds": None, "leechers": None, "completed": None, "next": None, "interval": None},
            {"kind": "Incoming", "details": "Listening on port 22155", "status": "UPnP enabled", "peers": 96, "seeds": None, "leechers": None, "completed": None, "next": None, "interval": None},
        ],
        "state": "live", "error": None, "downloadSpeed": int(3.4 * MB), "uploadSpeed": 180 * KB, "uploaded": 120 * MB, "progress": 0.23,
    }
    return out


SCENES = [
    {"name": "downloads-light", "lang": "en", "theme": "light"},
    {"name": "downloads-light-tr", "lang": "tr", "theme": "light"},
    {"name": "downloads-dark", "theme": "dark", "select": "h1", "tab": "Segments"},
    {"name": "torrent-dark", "theme": "dark", "select": "t1", "tab": "Sources"},
    {"name": "settings-light", "theme": "light", "settings": "appearance"},
    {"name": "security-dark", "theme": "dark", "settings": "security"},
    {"name": "cloud-dark", "theme": "dark", "settings": "cloud"},
    {"name": "background-dark", "theme": "dark", "background": "builtin:karem-adem-1"},
    {"name": "Downloads-en", "lang": "en", "theme": "dark", "platform": "macos", "background": "builtin:karem-adem-5", "hero": True},
    {"name": "Downloads-tr", "lang": "tr", "theme": "dark", "platform": "macos", "background": "builtin:karem-adem-5", "hero": True},
]

FRAME = """<!doctype html><html><head><meta charset="utf-8"><style>
html,body{margin:0;background:transparent}
.win{position:absolute;left:{pad}px;top:{pad}px;width:{w}px;border-radius:12px;overflow:hidden;background:#1e1e1e;
box-shadow:0 0 0 1px rgba(255,255,255,.12),0 22px 60px rgba(0,0,0,.45)}
.bar{height:34px;display:flex;align-items:center;gap:8px;padding:0 13px;background:#2a2a2a;font:600 13px -apple-system,'Segoe UI',sans-serif;color:#e6e6e6}
.dot{width:12px;height:12px;border-radius:50%}
.title{margin-left:10px}
img{display:block;width:{w}px;height:{h}px}
</style></head><body><div class="win"><div class="bar"><span class="dot" style="background:#ff5f57"></span><span class="dot" style="background:#febc2e"></span>
<span class="dot" style="background:#28c840"></span><span class="title">Multron Download Manager</span></div><img src="data:image/png;base64,{png}"></div></body></html>"""


def scene_data(scene, dump):
    platform = scene.get("platform", "windows")
    lang = scene.get("lang", "en")
    settings = {**dump["settings"], "language": lang, "theme": scene["theme"], "backgroundImage": scene.get("background", ""), "backgroundBlurOn": False,
                "downloadDir": "C:\\Users\\you\\Downloads" if platform == "windows" else "/Users/you/Downloads",
                "cloudScanAccepted": True, "cloudAgreement": 1}
    return {"settings": settings, "downloads": downloads(platform), "stats": {**dump["stats"], "downloadSpeed": int(7.5 * MB), "active": 2, "queued": 1},
            "platform": platform, "languages": [l for l in dump["languages"] if l["code"] in ("en", lang)], "responses": responses(dump["responses"], platform)}


STORES = {
    "Microsoft Store": (1.5, ["downloads-dark", "background-dark", "torrent-dark", "security-dark", "settings-light", "downloads-light"]),
    "Chrome Web Store": (1, ["downloads-dark", "extension-any-page", "background-dark", "torrent-dark", "settings-light"]),
}


def store_pictures(page, url, dump, out, version):
    scenes = {s["name"]: s for s in SCENES}
    for store, (scale, names) in STORES.items():
        folder = out / store
        folder.mkdir(parents=True, exist_ok=True)
        for i, name in enumerate(names, 1):
            path = folder / f"screenshot-{i}-{name}.png"
            if name in scenes:
                shoot(page, url, scenes[name], dump, folder, version, scale).replace(path)
            else:
                path.write_bytes(cropped(page, OUT / f"{name}.png", round(1280 * scale), round(800 * scale)))
            yield path


def cropped(page, picture, w, h):
    page.call("Page.navigate", url="about:blank")
    page.call("Emulation.setDefaultBackgroundColorOverride")
    page.call("Emulation.setDeviceMetricsOverride", width=w, height=h, deviceScaleFactor=1, mobile=False)
    data = base64.b64encode(picture.read_bytes()).decode()
    page.eval(f"""(async () => {{ document.body.style.margin = 0; const i = new Image(); i.src = 'data:image/png;base64,{data}';
        i.style.cssText = 'display:block;width:{w}px;height:{h}px;object-fit:cover;object-position:left'; document.body.append(i); await i.decode(); }})()""")
    return base64.b64decode(page.call("Page.captureScreenshot", format="png")["data"])


def shoot(page, url, scene, dump, out, version, zoom=1.5):
    hero = scene.get("hero")
    w, h, scale = (1240, 724, 2) if hero else (1280, 800, zoom)
    page.call("Emulation.setDeviceMetricsOverride", width=w, height=h, deviceScaleFactor=scale, mobile=False)
    page.call("Emulation.setDefaultBackgroundColorOverride")
    stub = dump["stub"].replace("version: '0.0.0'", f"version: '{version}'")
    source = f"({stub})({json.dumps(scene_data(scene, dump))});"
    script = page.call("Page.addScriptToEvaluateOnNewDocument", source=source)["identifier"]
    try:
        page.call("Page.navigate", url=url)
        for _ in range(200):
            time.sleep(0.1)
            if page.eval("!!(window.__multronApp?.ready && document.querySelector('.app-shell'))"):
                break
        else:
            raise SystemExit(f"{scene['name']}: the app did not start: {page.eval('document.body.innerText.slice(0, 300)')}")
        page.eval("""(() => { const a = window.__multronApp; a.toasts = []; a.notices = []; a.cloudEulaFor = null; a.extensionSetupOpen = false;
            a.appUpdate = null; a.disk = { free: 396.8 * 1024 ** 3, total: 1000 * 1024 ** 3 }; })()""")
        if scene.get("settings"):
            page.eval(f"(() => {{ const a = window.__multronApp; a.view = 'settings'; a.settingsSection = '{scene['settings']}'; }})()")
        if scene.get("select"):
            page.eval(f"window.__multronApp.selectedId = '{scene['select']}'")
            time.sleep(0.6)
        if scene.get("tab"):
            ok = page.eval(f"""(() => {{ const b = [...document.querySelectorAll('button, [role=tab]')].filter(e => e.textContent.trim() === {json.dumps(scene['tab'])}).pop();
                if (b) b.click(); return !!b; }})()""")
            if not ok:
                raise SystemExit(f"{scene['name']}: no tab called {scene['tab']}")
        time.sleep(0.4)
        page.eval("""(async () => { document.querySelector('aside nav button.bg-line')?.scrollIntoView({ block: 'center' });
            await document.fonts.ready; await Promise.all([...document.images].filter(i => !i.complete).map(i => new Promise(r => { i.onload = i.onerror = r; })));
            await new Promise(r => setTimeout(r, 900)); })()""")
        shot = page.call("Page.captureScreenshot", format="png", captureBeyondViewport=False)["data"]
    finally:
        page.call("Page.removeScriptToEvaluateOnNewDocument", identifier=script)
    if hero:
        pad = 40
        html = FRAME.replace("{pad}", str(pad)).replace("{w}", str(w)).replace("{h}", str(h)).replace("{png}", shot)
        page.call("Emulation.setDeviceMetricsOverride", width=w + 2 * pad, height=h + 34 + 2 * pad, deviceScaleFactor=scale, mobile=False)
        page.call("Emulation.setDefaultBackgroundColorOverride", color={"r": 0, "g": 0, "b": 0, "a": 0})
        frame = Path(tempfile.gettempdir()) / f"multron-frame-{os.getpid()}.html"
        frame.write_text(html, encoding="utf-8")
        try:
            page.call("Page.navigate", url=frame.as_uri())
            time.sleep(1.2)
            shot = page.call("Page.captureScreenshot", format="png")["data"]
        finally:
            frame.unlink(missing_ok=True)
    path = out / f"{scene['name']}.png"
    path.write_bytes(base64.b64decode(shot))
    return path


def main():
    ap = argparse.ArgumentParser(description="Makes the app screenshots of the README in docs/screenshots: the interface runs in a headless "
                                 "Chrome or Edge with sample downloads, so no real data is shown.")
    ap.add_argument("--only", help="comma separated screenshot names, for example downloads-dark,Downloads-en")
    ap.add_argument("--out", default=str(OUT), help="folder for the PNG files (default docs/screenshots)")
    ap.add_argument("--browser", help="path of Chrome, Chromium or Edge")
    ap.add_argument("--stores", metavar="FOLDER", help="make the pictures of the Microsoft Store and the Chrome Web Store in this folder instead")
    ap.add_argument("--list", action="store_true", help="list the screenshot names and stop")
    args = ap.parse_args()
    if args.list:
        for s in SCENES:
            print(s["name"])
        return
    scenes = SCENES
    if args.only:
        wanted = args.only.split(",")
        scenes = [s for s in SCENES if s["name"] in wanted]
        unknown = set(wanted) - {s["name"] for s in scenes}
        if unknown:
            raise SystemExit(f"unknown screenshot(s): {', '.join(sorted(unknown))}; --list shows them")
    vite_js = FRONTEND / "node_modules" / "vite" / "bin" / "vite.js"
    if not vite_js.exists():
        raise SystemExit("frontend/node_modules is missing; run npm ci in frontend first")
    out = Path(args.stores or args.out)
    out.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="multron-shots-"))
    procs = []
    try:
        dump_file = work / "ui-data.json"
        subprocess.run(["node", str(ROOT / "scripts" / "ui-smoke.mjs"), "--dump", str(dump_file)], check=True, stdout=subprocess.DEVNULL)
        dump = json.loads(dump_file.read_text(encoding="utf-8"))
        vite_port = free_port()
        procs.append(subprocess.Popen(["node", str(vite_js), "--port", str(vite_port), "--strictPort", "--host", "127.0.0.1"], cwd=FRONTEND,
                                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
        wait_port(vite_port)
        debug_port = free_port()
        procs.append(subprocess.Popen([find_browser(args.browser), "--headless=new", "--disable-gpu", "--no-first-run", "--no-default-browser-check",
                                       "--hide-scrollbars", "--force-color-profile=srgb", f"--remote-debugging-port={debug_port}",
                                       f"--user-data-dir={work / 'profile'}", "about:blank"]
                                      + (["--no-sandbox"] if sys.platform.startswith("linux") else []),
                                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
        wait_port(debug_port)
        target = None
        for _ in range(50):
            try:
                pages = json.load(urllib.request.urlopen(f"http://127.0.0.1:{debug_port}/json/list", timeout=5))
                target = next((p for p in pages if p.get("type") == "page"), None)
            except OSError:
                target = None
            if target:
                break
            time.sleep(0.2)
        if not target:
            raise SystemExit("the browser opened no page")
        page = Page(target["webSocketDebuggerUrl"])
        page.call("Page.enable")
        page.call("Runtime.enable")
        version = app_version()
        url = f"http://127.0.0.1:{vite_port}/"
        made = store_pictures(page, url, dump, out, version) if args.stores else (shoot(page, url, s, dump, out, version) for s in scenes)
        for path in made:
            print(f"wrote {path.relative_to(ROOT) if path.is_relative_to(ROOT) else path}")
    finally:
        for p in reversed(procs):
            p.terminate()
            try:
                p.wait(timeout=10)
            except subprocess.TimeoutExpired:
                p.kill()
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
