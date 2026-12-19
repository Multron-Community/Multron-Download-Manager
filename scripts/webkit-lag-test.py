#!/usr/bin/env python3
import argparse
import copy
import functools
import http.server
import importlib.util
import json
import os
import shutil
import socketserver
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

VARIANTS = {
    "as-shipped": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {}},
    "dmabuf-on": {"env": {}, "settings": {}},
    "no-aurora": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"effectsOff": ["aurora"]}},
    "no-glass": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"glassEffect": False, "hoverGlow": False}},
    "motion-off": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"motion": "off"}},
    "all-off": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"},
                "settings": {"motion": "off", "glassEffect": False, "hoverGlow": False, "clickRipple": False, "transparency": False,
                             "effectsOff": ["aurora", "spotlight", "cards", "progress", "live", "accents", "transitions", "state", "fill"]}},
    "compositing-off": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1", "WEBKIT_DISABLE_COMPOSITING_MODE": "1"}, "settings": {}},
    "flat-shadows": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {},
                     "css": ":root.glass .sidebar-tile,:root.glass .download-card,:root.glass .bg-menu,:root.glass .btn,:root.glass .field"
                            "{box-shadow:inset 0 1px 0 rgb(255 255 255/.07),inset 0 -1px 0 rgb(0 0 0/.22)!important}"},
    "aurora-off-kept": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"effectsOff": ["aurora"]},
                        "css": ".app-root::before{display:block!important;background:none!important;animation:none!important;filter:none!important}"},
    "light": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"glassEffect": False, "hoverGlow": False},
              "css": ".app-root::before,.app-root.busy::before{filter:none!important}.fixed.inset-0[class*='backdrop-blur']{backdrop-filter:none!important}"},
    "flat-rows": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {},
                  "css": ".download-card,:root.glass .download-card{background-image:none!important;box-shadow:none!important}"},
    "balanced": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {}, "classes": ["dq-no-blur", "dq-flat-rows"]},
    "light-mode": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"hoverGlow": False},
                   "classes": ["dq-no-blur", "dq-flat-rows", "dq-flat-controls", "dq-still"]},
    "quality-full": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"drawQuality": "full"}},
    "quality-auto": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"drawQuality": "auto"}},
    "quality-balanced": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"drawQuality": "balanced"}},
    "quality-light": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"drawQuality": "light"}},
    "quality-light-still": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"},
                            "settings": {"drawQuality": "light", "motion": "off", "glassEffect": False, "hoverGlow": False, "sidebarShortcuts": "list",
                                         "effectsOff": ["aurora", "spotlight", "cards", "progress", "live", "accents", "transitions", "state", "fill"]}},
    "full-no-aurora": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"drawQuality": "full", "effectsOff": ["aurora"]}},
    "no-blur-filters": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {},
                        "css": ".app-root::before{filter:none!important}"},
}

HARNESS = r"""
(() => {
  const SECONDS = __SECONDS__;
  const post = (m) => window.webkit.messageHandlers.lag.postMessage(JSON.stringify(m));
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const frames = async (ms, step) => {
    const out = [];
    let last = performance.now();
    const end = last + ms;
    await new Promise((done) => {
      const tick = (now) => {
        out.push(now - last);
        last = now;
        if (step) step(now);
        if (now < end) requestAnimationFrame(tick); else done();
      };
      requestAnimationFrame(tick);
    });
    return out.slice(2);
  };
  const scroller = () => {
    let best = null;
    for (const el of document.querySelectorAll('*')) {
      const s = getComputedStyle(el);
      if (!/(auto|scroll)/.test(s.overflowY) || el.scrollHeight <= el.clientHeight + 40) continue;
      if (!best || el.clientHeight * el.clientWidth > best.clientHeight * best.clientWidth) best = el;
    }
    return best;
  };
  const swing = (el) => {
    if (!el) return null;
    const range = el.scrollHeight - el.clientHeight;
    const start = performance.now();
    return (now) => {
      const t = ((now - start) / 2400) % 2;
      el.scrollTop = range * (t < 1 ? t : 2 - t);
    };
  };
  const run = async () => {
    for (let i = 0; i < 300 && !(window.__multronApp?.ready && document.querySelector('.app-shell')); i++) await sleep(100);
    const app = window.__multronApp;
    if (!app?.ready) return post({ error: 'the interface did not start' });
    app.toasts = []; app.notices = []; app.cloudEulaFor = null; app.extensionSetupOpen = false; app.appUpdate = null;
    await sleep(1500);
    const result = {};
    result['list idle'] = await frames(SECONDS * 1000);
    result['list scroll'] = await frames(SECONDS * 1000, swing(scroller()));
    const hover = async (name, find) => {
      const r = find()?.getBoundingClientRect();
      if (!r || window.__noPointer) return;
      post({ move: [r.left + r.width / 2, r.top + 8, r.bottom - 8] });
      await sleep(300);
      result[name] = await frames(SECONDS * 1000);
      post({ move: null });
      await sleep(200);
    };
    const sidebar = () => document.querySelector('[data-item]')?.closest('aside, nav');
    await hover('sidebar hover', sidebar);
    await hover('list hover', scroller);
    app.view = 'settings'; app.settingsSection = 'appearance';
    await sleep(1200);
    await hover('settings menu', () => document.querySelector('aside nav'));
    result['settings scroll'] = await frames(SECONDS * 1000, swing(scroller()));
    post({ result, size: [innerWidth, innerHeight, devicePixelRatio] });
  };
  if (document.readyState === 'complete') run(); else addEventListener('load', run);
})();
"""


def load_screenshot_helpers():
    spec = importlib.util.spec_from_file_location("readme_screenshots", ROOT / "scripts" / "readme-screenshots.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def build_frontend(target: Path):
    vite_js = ROOT / "frontend" / "node_modules" / "vite" / "bin" / "vite.js"
    if not vite_js.exists():
        raise SystemExit("frontend/node_modules is missing; run npm ci in frontend first")
    env = {**os.environ, "VITE_TEST_HOOKS": "1"}
    subprocess.run(["node", str(vite_js), "build", "--outDir", str(target), "--emptyOutDir"], cwd=ROOT / "frontend", env=env, check=True,
                   stdout=subprocess.DEVNULL)
    if not (target / "index.html").is_file():
        raise SystemExit(f"the frontend build did not write {target / 'index.html'}")


def prepare(out: Path):
    out = out.resolve()
    shots = load_screenshot_helpers()
    with tempfile.TemporaryDirectory() as work:
        dump_file = Path(work) / "ui-data.json"
        subprocess.run(["node", str(ROOT / "scripts" / "ui-smoke.mjs"), "--dump", str(dump_file)], check=True, stdout=subprocess.DEVNULL)
        dump = json.loads(dump_file.read_text(encoding="utf-8"))
    data = shots.scene_data({"theme": "dark", "platform": "linux", "lang": "en"}, dump)
    data["platform"] = "linux"
    many = []
    for i in range(10):
        for d in data["downloads"]:
            c = copy.deepcopy(d)
            c["id"] = f"{d['id']}-{i}"
            c["name"] = f"{i:02d} {d['name']}"
            many.append(c)
    data["downloads"] = many
    data["stats"] = {**data["stats"], "active": 6, "queued": 3}
    if out.exists():
        shutil.rmtree(out)
    out.mkdir(parents=True)
    build_frontend(out / "dist")
    stub = dump["stub"].replace("version: '0.0.0'", f"version: '{shots.app_version()}'")
    (out / "bundle.json").write_text(json.dumps({"stub": stub, "data": data}), encoding="utf-8")
    shutil.copy2(Path(__file__), out / "webkit-lag-test.py")
    print(f"wrote {out}; copy it to the Linux machine and run: python3 webkit-lag-test.py --bundle {out.name}")


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


def serve(directory: Path):
    handler = functools.partial(QuietHandler, directory=str(directory))
    server = socketserver.TCPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def child(bundle: Path, variant: str, seconds: int, size: str, maximize: bool):
    import gi
    gi.require_version("Gdk", "3.0")
    gi.require_version("Gtk", "3.0")
    gi.require_version("WebKit2", "4.1")
    from gi.repository import Gdk, GLib, Gtk, WebKit2

    spec = json.loads((bundle / "bundle.json").read_text(encoding="utf-8"))
    data = spec["data"]
    data["settings"] = {**data["settings"], **VARIANTS[variant]["settings"]}
    server = serve(bundle / "dist")
    url = f"http://127.0.0.1:{server.server_address[1]}/index.html"

    manager = WebKit2.UserContentManager()
    manager.add_script(WebKit2.UserScript(f"({spec['stub']})({json.dumps(data)});", WebKit2.UserContentInjectedFrames.TOP_FRAME,
                                          WebKit2.UserScriptInjectionTime.START, None, None))
    manager.add_script(WebKit2.UserScript(HARNESS.replace("__SECONDS__", str(seconds)), WebKit2.UserContentInjectedFrames.TOP_FRAME,
                                          WebKit2.UserScriptInjectionTime.END, None, None))
    if VARIANTS[variant].get("classes"):
        manager.add_script(WebKit2.UserScript("document.documentElement.classList.add(" + ",".join(json.dumps(c) for c in VARIANTS[variant]["classes"]) + ");"
                                              "new MutationObserver(() => document.documentElement.classList.add(" + ",".join(json.dumps(c) for c in VARIANTS[variant]["classes"]) + "))"
                                              ".observe(document.documentElement, { attributes: true, attributeFilter: ['class'] });",
                                              WebKit2.UserContentInjectedFrames.TOP_FRAME, WebKit2.UserScriptInjectionTime.START, None, None))
    if VARIANTS[variant].get("css"):
        manager.add_style_sheet(WebKit2.UserStyleSheet(VARIANTS[variant]["css"], WebKit2.UserContentInjectedFrames.TOP_FRAME,
                                                       WebKit2.UserStyleLevel.USER, None, None))
    manager.register_script_message_handler("lag")
    outcome = {}

    pointer = {"move": None, "step": 0}

    def move_pointer():
        if not pointer["move"]:
            return True
        x, top, bottom = pointer["move"]
        span = max(1, bottom - top)
        pointer["step"] += 1
        at = (pointer["step"] * 9) % (2 * span)
        event = Gdk.Event.new(Gdk.EventType.MOTION_NOTIFY)
        event.motion.window = view.get_window()
        event.motion.send_event = True
        event.motion.time = int(time.monotonic() * 1000) & 0xFFFFFFFF
        event.motion.x = x + pointer["step"] % 7
        event.motion.y = top + (at if at < span else 2 * span - at)
        event.set_device(Gdk.Display.get_default().get_default_seat().get_pointer())
        view.event(event)
        return True

    GLib.timeout_add(8, move_pointer)

    def received(_m, res):
        value = res.get_js_value() if hasattr(res, "get_js_value") else res
        message = json.loads(value.to_string())
        if "move" in message:
            pointer["move"] = message["move"]
            return
        outcome.update(message)
        Gtk.main_quit()

    manager.connect("script-message-received::lag", received)
    view = WebKit2.WebView.new_with_user_content_manager(manager)
    view.get_settings().set_enable_webgl(True)
    if os.environ.get("MULTRON_LAG_DEBUG"):
        view.get_settings().set_enable_write_console_messages_to_stdout(True)
    win = Gtk.Window(title=f"Multron lag test: {variant}")
    w, h = (int(x) for x in size.split("x"))
    win.set_default_size(w, h)
    win.add(view)
    win.connect("destroy", lambda *_: Gtk.main_quit())
    win.show_all()
    if maximize:
        win.maximize()
    view.load_uri(url)
    GLib.timeout_add_seconds(seconds * 6 + 60, lambda: (outcome.setdefault("error", "timed out"), Gtk.main_quit()))
    Gtk.main()
    server.shutdown()
    print(json.dumps(outcome))


CHROMIUM_FLAGS = {"gpu-off": ["--disable-gpu"]}


def chromium_child(bundle: Path, variant: str, seconds: int, size: str, browser: str):
    import urllib.request
    shots = load_screenshot_helpers()
    spec = json.loads((bundle / "bundle.json").read_text(encoding="utf-8"))
    data = spec["data"]
    data["settings"] = {**data["settings"], **VARIANTS.get(variant, {}).get("settings", {})}
    server = serve(bundle / "dist")
    url = f"http://127.0.0.1:{server.server_address[1]}/index.html"
    w, h = (int(x) for x in size.split("x"))
    work = Path(tempfile.mkdtemp(prefix="multron-lag-"))
    port = shots.free_port()
    flags = CHROMIUM_FLAGS.get(variant, [])
    proc = subprocess.Popen([shots.find_browser(browser), "--headless=new", "--no-first-run", "--no-default-browser-check", "--hide-scrollbars",
                             f"--window-size={w},{h}", f"--remote-debugging-port={port}", f"--user-data-dir={work / 'profile'}", "about:blank"]
                            + flags + (["--no-sandbox"] if sys.platform.startswith("linux") else []),
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        shots.wait_port(port)
        target = None
        for _ in range(50):
            try:
                target = next((t for t in json.load(urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list", timeout=5))
                               if t.get("type") == "page"), None)
            except OSError:
                target = None
            if target:
                break
            time.sleep(0.2)
        if not target:
            return {"error": "the browser opened no page"}
        page = shots.Page(target["webSocketDebuggerUrl"])
        page.call("Page.enable")
        page.call("Emulation.setDeviceMetricsOverride", width=w, height=h, deviceScaleFactor=1, mobile=False)
        css = json.dumps(VARIANTS.get(variant, {}).get("css", ""))
        shim = ("window.__noPointer = true; window.webkit = { messageHandlers: { lag: { postMessage: (m) => { window.__lagResult = m; } } } };"
                f"if ({css}) document.addEventListener('DOMContentLoaded', () => {{ const s = document.createElement('style'); s.textContent = {css}; document.head.append(s); }});")
        page.call("Page.addScriptToEvaluateOnNewDocument", source=f"({spec['stub']})({json.dumps(data)});" + shim)
        page.call("Page.addScriptToEvaluateOnNewDocument", source=HARNESS.replace("__SECONDS__", str(seconds)))
        page.call("Page.navigate", url=url)
        deadline = time.time() + seconds * 3 + 60
        while time.time() < deadline:
            time.sleep(0.5)
            got = page.eval("window.__lagResult || null")
            if got:
                return json.loads(got)
        return {"error": "timed out"}
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
        server.shutdown()
        shutil.rmtree(work, ignore_errors=True)


def summarize(intervals):
    if not intervals:
        return None
    srt = sorted(intervals)
    mean = statistics.fmean(intervals)
    p95 = srt[min(len(srt) - 1, int(len(srt) * 0.95))]
    return {"fps": round(1000 / mean, 1), "p95": round(p95, 1), "slow": round(100 * sum(1 for x in intervals if x > 25) / len(intervals), 1),
            "worst": round(srt[-1], 1)}


def measure(args, bundle, names):
    rows, errors = [], []
    for name in [n for n in names for _ in range(args.repeat)]:
        if args.chromium:
            outcome = chromium_child(bundle, name, args.seconds, args.size, args.browser)
        else:
            env = {k: v for k, v in os.environ.items() if k != "WEBKIT_DISABLE_DMABUF_RENDERER"}
            env.update(VARIANTS[name]["env"])
            cmd = [sys.executable, str(Path(__file__).resolve()), "--child", name, "--bundle", str(bundle), "--seconds", str(args.seconds),
                   "--size", args.size] + (["--maximize"] if args.maximize else [])
            try:
                proc = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=args.seconds * 6 + 120)
                line = next((l for l in reversed(proc.stdout.splitlines()) if l.startswith("{")), "")
                outcome = json.loads(line)
            except subprocess.TimeoutExpired:
                outcome = {"error": "timed out"}
            except json.JSONDecodeError:
                outcome = {"error": (proc.stderr.strip().splitlines() or ["no output"])[-1]}
        if "error" in outcome:
            print(f"{name}: {outcome['error']}")
            errors.append(f"{name}: {outcome['error']}")
            continue
        for scene, intervals in outcome["result"].items():
            s = summarize(intervals)
            if s:
                rows.append((name, scene, s, outcome.get("size")))
    return rows, errors


def averages(rows):
    by = {}
    for name, scene, s, _ in rows:
        by.setdefault((name, scene), []).append(s["fps"])
    return {k: statistics.fmean(v) for k, v in by.items()}


def check(rows, errors, min_fps):
    failures = list(errors)
    fps = averages(rows)
    lighter = [n for n in ("quality-auto", "quality-balanced", "quality-light") if any(k[0] == n for k in fps)]
    for (name, scene), value in sorted(fps.items()):
        if name in lighter and value < min_fps:
            failures.append(f"{name} {scene}: {value:.1f} fps, less than {min_fps}")
        full = fps.get(("quality-full", scene))
        if name in lighter and full and value < full * 0.85:
            failures.append(f"{name} {scene}: {value:.1f} fps, slower than quality-full ({full:.1f} fps)")
    if not rows and not failures:
        failures.append("nothing was measured")
    return failures


def report(args, rows):
    print(f"\n{'variant':<16} {'scene':<16} {'fps':>6} {'p95 ms':>7} {'>25ms':>6} {'worst':>7}")
    for name, scene, s, size in rows:
        print(f"{name:<16} {scene:<16} {s['fps']:>6} {s['p95']:>7} {s['slow']:>5}% {s['worst']:>7}")
    if rows:
        w, h, dpr = rows[0][3]
        print(f"\nviewport {w}x{h} CSS px at {dpr}x; fps is the requestAnimationFrame rate, >25ms the share of frames slower than 40 fps")
    if args.json:
        Path(args.json).write_text(json.dumps([{"variant": n, "scene": sc, **s} for n, sc, s, _ in rows], indent=2), encoding="utf-8")
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary and rows:
        lines = [f"### Drawing smoothness: {args.label or ('Chromium' if args.chromium else 'WebKitGTK')}", "",
                 "| Variant | Scene | fps | p95 ms | Slow frames | Worst ms |", "| --- | --- | ---: | ---: | ---: | ---: |"]
        lines += [f"| {n} | {sc} | {s['fps']} | {s['p95']} | {s['slow']}% | {s['worst']} |" for n, sc, s, _ in rows]
        with open(summary, "a", encoding="utf-8") as f:
            f.write("\n".join(lines) + "\n\n")


def run(args):
    bundle = Path(args.bundle).resolve()
    if not (bundle / "bundle.json").exists():
        raise SystemExit(f"{bundle} has no bundle.json; make one with --prepare on a machine with the repository")
    known = list(VARIANTS) + (list(CHROMIUM_FLAGS) if args.chromium else [])
    names = args.variants.split(",") if args.variants else [n for n in known if not (args.chromium and VARIANTS.get(n, {}).get("env", {}).keys() - {"WEBKIT_DISABLE_DMABUF_RENDERER"})
                                                             and n != "dmabuf-on"]
    unknown = [n for n in names if n not in known]
    if unknown:
        raise SystemExit(f"unknown variant(s): {', '.join(unknown)}; known: {', '.join(known)}")
    rows, errors = measure(args, bundle, names)
    failures = check(rows, errors, args.min_fps) if args.check else []
    attempt = 1
    while failures and attempt < args.attempts:
        attempt += 1
        print(f"\n{len(failures)} check(s) failed; measuring again (attempt {attempt} of {args.attempts}):")
        for f in failures:
            print(f"  {f}")
        rows, errors = measure(args, bundle, names)
        failures = check(rows, errors, args.min_fps)
    report(args, rows)
    if failures:
        print("\nThe smoothness check failed:")
        for f in failures:
            print(f"  {f}")
        raise SystemExit(1)
    if args.check:
        print("\nThe smoothness check passed")


def main():
    ap = argparse.ArgumentParser(description="Measures how smoothly the interface runs in WebKitGTK, the engine of the Linux app, with sample "
                                 "downloads and no real data. --prepare makes a bundle from this repository; the run itself needs Linux "
                                 "with python3-gobject and webkit2gtk4.1 and opens a test window for each variant; --chromium measures the "
                                 "same scenes in Chrome or Edge, the engine of WebView2 on Windows.")
    ap.add_argument("--prepare", metavar="DIR", help="build the bundle (frontend/dist, sample data and this script) into DIR")
    ap.add_argument("--bundle", default=".", help="bundle folder to run (default: the current folder)")
    ap.add_argument("--variants", help=f"comma separated, default all: {', '.join(VARIANTS)}")
    ap.add_argument("--seconds", type=int, default=5, help="seconds per scene (default 5)")
    ap.add_argument("--size", default="1180x760", help="window size in logical pixels (default 1180x760, the app's default)")
    ap.add_argument("--maximize", action="store_true", help="maximize the test window")
    ap.add_argument("--repeat", type=int, default=1, help="run each variant this many times (default 1)")
    ap.add_argument("--json", help="also write the results to this JSON file")
    ap.add_argument("--chromium", action="store_true", help="measure in a headless Chrome or Edge instead, the engine of WebView2 on Windows")
    ap.add_argument("--browser", help="path of Chrome, Chromium or Edge for --chromium")
    ap.add_argument("--check", action="store_true", help="fail when a variant does not start, when quality-auto, quality-balanced or quality-light "
                    "is slower than --min-fps, or more than 15%% slower than quality-full in the same scene")
    ap.add_argument("--min-fps", type=float, default=24, help="lowest fps --check accepts for the lighter qualities (default 24)")
    ap.add_argument("--attempts", type=int, default=2, help="with --check, measure again this many times in all before failing (default 2)")
    ap.add_argument("--label", help="name of this run in the GitHub step summary")
    ap.add_argument("--child", help=argparse.SUPPRESS)
    args = ap.parse_args()
    if args.prepare:
        prepare(Path(args.prepare))
    elif args.child:
        child(Path(args.bundle), args.child, args.seconds, args.size, args.maximize)
    else:
        run(args)


if __name__ == "__main__":
    main()
