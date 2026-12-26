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

STILL = {"drawQuality": "light", "motion": "off", "glassEffect": False, "hoverGlow": False, "sidebarShortcuts": "list", "roundedCorners": False,
         "effectsOff": ["aurora", "spotlight", "cards", "progress", "live", "accents", "transitions", "state", "fill"]}
WALLPAPER = {"backgroundImage": "builtin:karem-adem-1", "backgroundBlurOn": False, "backgroundOpacity": 72}

VARIANTS = {
    "wallpaper": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"drawQuality": "auto", **WALLPAPER}},
    "wallpaper-still": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {**STILL, **WALLPAPER}},
    "wallpaper-empty": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"drawQuality": "auto", **WALLPAPER}, "downloads": 0},
    "wallpaper-short": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {"drawQuality": "auto", **WALLPAPER}, "downloads": 2},
    "still": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": STILL},
    "as-shipped": {"env": {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, "settings": {}},
    "dmabuf-on": {"env": {}, "settings": {}},
    "shared-memory": {"env": {"WEBKIT_DMABUF_RENDERER_FORCE_SHM": "1"}, "settings": {"drawQuality": "auto"}},
    "shared-memory-full": {"env": {"WEBKIT_DMABUF_RENDERER_FORCE_SHM": "1"}, "settings": {"drawQuality": "full"}},
    "shared-memory-cpu": {"env": {"WEBKIT_DMABUF_RENDERER_FORCE_SHM": "1", "WEBKIT_SKIA_ENABLE_CPU_RENDERING": "1"}, "settings": {"drawQuality": "auto"}},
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
  const SCENES = __SCENES__;
  const wanted = (name) => !SCENES.length || SCENES.includes(name);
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
    let noPointer = false;
    if (wanted('list idle')) result['list idle'] = await frames(SECONDS * 1000);
    if (wanted('protected idle')) {
      const before = [app.settings.cloudScan, app.settings.cloudScanAccepted, app.stats.active];
      [app.settings.cloudScan, app.settings.cloudScanAccepted, app.stats.active] = [true, true, 9];
      await sleep(500);
      if (!document.querySelector('.rain')) throw new Error('there is no rain on the umbrella in the status bar');
      result['protected idle'] = await frames(SECONDS * 1000);
      [app.settings.cloudScan, app.settings.cloudScanAccepted, app.stats.active] = before;
    }
    if (wanted('list scroll')) result['list scroll'] = await frames(SECONDS * 1000, swing(scroller()));
    const respond = async (name) => {
      if (!wanted(name)) return;
      const side = document.querySelector('[data-item]')?.closest('aside');
      const rows = [...(side?.querySelectorAll('button.glow-target') ?? [])].filter((el) => {
        const r = el.getBoundingClientRect();
        return r.width > 100 && r.top > 0 && r.bottom < innerHeight - 60;
      }).slice(0, 12);
      if (rows.length < 4) throw new Error(`only ${rows.length} sidebar rows to point at`);
      const times = [];
      let missed = 0;
      for (let i = 0; i < 30; i++) {
        const row = rows[(i * 5 + Math.floor(i / rows.length)) % rows.length];
        if (row.matches(':hover')) continue;
        const r = row.getBoundingClientRect();
        const lit = new Promise((done) => {
          const timer = setTimeout(() => done(null), 1500);
          row.addEventListener('mouseover', () => requestAnimationFrame(() => requestAnimationFrame(() => {
            clearTimeout(timer);
            done(performance.now());
          })), { once: true });
        });
        const start = performance.now();
        post({ point: [r.left + r.width / 2, r.top + r.height / 2] });
        const end = await lit;
        if (end === null) missed++; else times.push(end - start);
        if (missed === 5 && !times.length) break;
        await sleep(60);
      }
      if (!times.length) {
        noPointer = true;
        return;
      }
      if (missed > 5) throw new Error(`the pointer reached the sidebar only ${times.length} times`);
      result[name] = times;
    };
    const hover = async (name, find) => {
      const r = find()?.getBoundingClientRect();
      if (!r || noPointer || !wanted(name)) return;
      post({ move: [r.left + r.width / 2, r.top + 8, r.bottom - 8] });
      await sleep(300);
      result[name] = await frames(SECONDS * 1000);
      post({ move: null });
      await sleep(200);
    };
    const sidebar = () => document.querySelector('[data-item]')?.closest('aside, nav');
    await respond('sidebar response');
    await hover('sidebar hover', sidebar);
    await hover('list hover', scroller);
    const loading = async (name, light) => {
      if (!wanted(name)) return;
      const link = document.createElement('link');
      link.rel = 'stylesheet';
      link.href = '/splash.css';
      const loaded = new Promise((done, fail) => { link.onload = done; link.onerror = () => fail(new Error('splash.css did not load')); });
      document.head.append(link);
      await loaded;
      const cover = document.createElement('div');
      cover.className = `splash sheet cover fixed inset-0 flex items-center justify-center ${light ? 'light ' : ''}moves`;
      cover.style.zIndex = 100000;
      const root = document.querySelector('.app-root');
      root.classList.add('covered');
      const picture = document.createElement('div');
      cover.append(picture);
      document.body.append(cover);
      window.multronScene(picture, light);
      await sleep(4000);
      result[name] = await frames(SECONDS * 1000);
      cover.remove();
      link.remove();
      root.classList.remove('covered');
      await sleep(200);
    };
    await loading('loading dark', false);
    await loading('loading light', true);
    if (wanted('page change')) {
      const pages = ['settings', 'downloads'];
      let turn = 0;
      const timer = setInterval(() => { app.view = pages[turn++ % 2]; }, 700);
      result['page change'] = await frames(SECONDS * 1000);
      clearInterval(timer);
    }
    const turns = async (name, ms, step) => {
      if (!wanted(name)) return;
      let turn = 0;
      const timer = setInterval(() => step(turn++ % 2 === 0), ms);
      result[name] = await frames(SECONDS * 1000);
      clearInterval(timer);
      step(false);
      await sleep(500);
    };
    await turns('section change', 700, (on) => { app.section = on ? 'torrents' : 'downloads'; });
    await turns('dialog', 800, (on) => { app.addOpen = on; });
    app.view = 'settings'; app.settingsSection = 'cloud';
    await sleep(1200);
    if (wanted('cloud page')) result['cloud page'] = await frames(SECONDS * 1000);
    app.view = 'settings'; app.settingsSection = 'appearance';
    await sleep(1200);
    await hover('settings menu', () => document.querySelector('aside nav'));
    if (wanted('settings scroll')) result['settings scroll'] = await frames(SECONDS * 1000, swing(scroller()));
    post({ result, noPointer, size: [innerWidth, innerHeight, devicePixelRatio] });
  };
  const start = () => run().catch((e) => post({ error: String(e?.message ?? e) }));
  if (document.readyState === 'complete') start(); else addEventListener('load', start);
})();
"""


def longest(seconds):
    return seconds * 14 + 90


def harness(seconds, scenes):
    return HARNESS.replace("__SECONDS__", str(seconds)).replace("__SCENES__", json.dumps([s for s in scenes.split(",") if s]))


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


def scene_data(bundle: Path, variant: str):
    spec = json.loads((bundle / "bundle.json").read_text(encoding="utf-8"))
    data = spec["data"]
    chosen = VARIANTS.get(variant, {})
    data["settings"] = {**data["settings"], **chosen.get("settings", {})}
    if "downloads" in chosen:
        data["downloads"] = data["downloads"][:chosen["downloads"]]
        data["stats"] = {**data["stats"], "active": 0, "queued": 0, "downloadSpeed": 0, "uploadSpeed": 0}
    return spec["stub"], data


def pointer_path(move, step):
    x, top, bottom = move
    span = max(1, bottom - top)
    at = (step * 9) % (2 * span)
    return x + step % 7, top + (at if at < span else 2 * span - at)


UNSEEN = "macOS never showed the window"


def mac_child(bundle: Path, variant: str, seconds: int, size: str, scenes: str):
    import AppKit
    import Foundation
    import WebKit

    stub, data = scene_data(bundle, variant)
    server = serve(bundle / "dist")
    w, h = (int(x) for x in size.split("x"))
    outcome, pointer = {}, {"move": None, "step": 0}
    app = AppKit.NSApplication.sharedApplication()
    app.setActivationPolicy_(AppKit.NSApplicationActivationPolicyRegular)
    awake = Foundation.NSProcessInfo.processInfo().beginActivityWithOptions_reason_(
        Foundation.NSActivityUserInitiated | Foundation.NSActivityLatencyCritical | Foundation.NSActivityIdleDisplaySleepDisabled, "measuring")

    def finish():
        app.stop_(None)
        app.postEvent_atStart_(AppKit.NSEvent.otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2_(
            AppKit.NSEventTypeApplicationDefined, (0, 0), 0, 0, 0, None, 0, 0, 0), True)

    def point(x, y):
        at = (x, view.frame().size.height - y)
        (view.hitTest_(at) or view).mouseMoved_(AppKit.NSEvent.mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure_(
            AppKit.NSEventTypeMouseMoved, at, 0, Foundation.NSProcessInfo.processInfo().systemUptime(),
            window.windowNumber(), None, 0, 0, 0))

    class ActiveWindow(AppKit.NSWindow):
        def isKeyWindow(self):
            return True

        def isMainWindow(self):
            return True

    class Receiver(AppKit.NSObject):
        def userContentController_didReceiveScriptMessage_(self, _controller, message):
            got = json.loads(message.body())
            if "point" in got:
                point(*got["point"])
            elif "move" in got:
                pointer["move"] = got["move"]
            else:
                outcome.update(got)
                finish()

        def tick_(self, _timer):
            if pointer["move"]:
                pointer["step"] += 1
                point(*pointer_path(pointer["move"], pointer["step"]))

        def late_(self, _timer):
            shown = bool(window.occlusionState() & AppKit.NSWindowOcclusionStateVisible)
            outcome.setdefault("error", "timed out" if shown else UNSEEN)
            finish()

    receiver = Receiver.alloc().init()
    config = WebKit.WKWebViewConfiguration.alloc().init()
    manager = config.userContentController()
    manager.addScriptMessageHandler_name_(receiver, "lag")
    for source, when in ((f"({stub})({json.dumps(data)});", 0), (harness(seconds, scenes), 1)):
        manager.addUserScript_(WebKit.WKUserScript.alloc().initWithSource_injectionTime_forMainFrameOnly_(source, when, True))
    window = ActiveWindow.alloc().initWithContentRect_styleMask_backing_defer_(((0, 0), (w, h)), AppKit.NSWindowStyleMaskTitled,
                                                                                AppKit.NSBackingStoreBuffered, False)
    view = WebKit.WKWebView.alloc().initWithFrame_configuration_(((0, 0), (w, h)), config)
    window.setContentView_(view)
    window.setAcceptsMouseMovedEvents_(True)
    window.setTitle_(f"Multron lag test: {variant}")
    window.setLevel_(AppKit.NSScreenSaverWindowLevel)
    window.makeKeyAndOrderFront_(None)
    window.makeFirstResponder_(view)
    app.activateIgnoringOtherApps_(True)
    timer = Foundation.NSTimer
    timer.scheduledTimerWithTimeInterval_target_selector_userInfo_repeats_(0.008, receiver, "tick:", None, True)
    timer.scheduledTimerWithTimeInterval_target_selector_userInfo_repeats_(longest(seconds), receiver, "late:", None, False)
    url = Foundation.NSURL.URLWithString_(f"http://127.0.0.1:{server.server_address[1]}/index.html")
    view.loadRequest_(Foundation.NSURLRequest.requestWithURL_(url))
    app.run()
    Foundation.NSProcessInfo.processInfo().endActivity_(awake)
    server.shutdown()
    print(json.dumps(outcome))


def child(bundle: Path, variant: str, seconds: int, size: str, maximize: bool, scenes: str):
    import gi
    gi.require_version("Gdk", "3.0")
    gi.require_version("Gtk", "3.0")
    gi.require_version("WebKit2", "4.1")
    from gi.repository import Gdk, GLib, Gtk, WebKit2

    stub, data = scene_data(bundle, variant)
    server = serve(bundle / "dist")
    url = f"http://127.0.0.1:{server.server_address[1]}/index.html"

    manager = WebKit2.UserContentManager()
    manager.add_script(WebKit2.UserScript(f"({stub})({json.dumps(data)});", WebKit2.UserContentInjectedFrames.TOP_FRAME,
                                          WebKit2.UserScriptInjectionTime.START, None, None))
    manager.add_script(WebKit2.UserScript(harness(seconds, scenes), WebKit2.UserContentInjectedFrames.TOP_FRAME,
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

    def point(x, y):
        event = Gdk.Event.new(Gdk.EventType.MOTION_NOTIFY)
        event.motion.window = view.get_window()
        event.motion.send_event = True
        event.motion.time = int(time.monotonic() * 1000) & 0xFFFFFFFF
        event.motion.x = x
        event.motion.y = y
        event.set_device(Gdk.Display.get_default().get_default_seat().get_pointer())
        view.event(event)

    def move_pointer():
        if pointer["move"]:
            pointer["step"] += 1
            point(*pointer_path(pointer["move"], pointer["step"]))
        return True

    GLib.timeout_add(8, move_pointer)

    def received(_m, res):
        value = res.get_js_value() if hasattr(res, "get_js_value") else res
        message = json.loads(value.to_string())
        if "point" in message:
            point(*message["point"])
            return
        if "move" in message:
            pointer["move"] = message["move"]
            return
        outcome.update(message)
        outcome["colours"] = colours_on_screen()
        Gtk.main_quit()

    def colours_on_screen():
        surface = win.get_window()
        picture = Gdk.pixbuf_get_from_window(surface, 0, 0, surface.get_width(), surface.get_height())
        if picture is None:
            return 0
        small = picture.scale_simple(64, 40, 0)
        data, row, step = small.get_pixels(), small.get_rowstride(), small.get_n_channels()
        return len({data[y * row + x * step:y * row + x * step + 3] for y in range(40) for x in range(64)})

    manager.connect("script-message-received::lag", received)
    view = WebKit2.WebView.new_with_user_content_manager(manager)
    view.get_settings().set_enable_webgl(True)
    if os.environ.get("MULTRON_LAG_DEBUG"):
        view.get_settings().set_enable_write_console_messages_to_stdout(True)
    win = Gtk.Window(title=f"Multron lag test: {variant}")
    w, h = (int(x) for x in size.split("x"))
    win.set_default_size(w, h)
    win.add(view)
    win.set_focus_on_map(False)
    win.connect("destroy", lambda *_: Gtk.main_quit())
    win.show_all()
    if maximize:
        win.maximize()
    view.load_uri(url)
    GLib.timeout_add_seconds(longest(seconds), lambda: (outcome.setdefault("error", "timed out"), Gtk.main_quit()))
    Gtk.main()
    server.shutdown()
    print(json.dumps(outcome))


CHROMIUM_FLAGS = {"gpu-off": ["--disable-gpu"]}


def chromium_child(bundle: Path, variant: str, seconds: int, size: str, browser: str, scenes: str):
    import urllib.request
    shots = load_screenshot_helpers()
    stub, data = scene_data(bundle, variant)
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
        shim = ("window.__lagQueue = []; window.webkit = { messageHandlers: { lag: { postMessage: (m) => { window.__lagQueue.push(JSON.parse(m)); } } } };"
                f"if ({css}) document.addEventListener('DOMContentLoaded', () => {{ const s = document.createElement('style'); s.textContent = {css}; document.head.append(s); }});")
        page.call("Page.addScriptToEvaluateOnNewDocument", source=f"({stub})({json.dumps(data)});" + shim)
        page.call("Page.addScriptToEvaluateOnNewDocument", source=harness(seconds, scenes))
        page.call("Page.navigate", url=url)
        deadline = time.time() + longest(seconds)
        move, step = None, 0
        while time.time() < deadline:
            for message in page.eval("(window.__lagQueue || []).splice(0)") or []:
                if "point" in message:
                    x, y = message["point"]
                    page.call("Input.dispatchMouseEvent", type="mouseMoved", x=x, y=y)
                elif "move" in message:
                    move = message["move"]
                else:
                    return message
            if move:
                step += 1
                x, y = pointer_path(move, step)
                page.call("Input.dispatchMouseEvent", type="mouseMoved", x=x, y=y)
            time.sleep(0.004)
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
            "worst": round(srt[-1], 1), "median": round(statistics.median(srt), 1)}


def measure(args, bundle, names):
    rows, errors, unreached = [], [], []
    for name in [n for n in names for _ in range(args.repeat)]:
        if args.chromium:
            outcome = chromium_child(bundle, name, args.seconds, args.size, args.browser, args.scenes)
        else:
            env = {k: v for k, v in os.environ.items() if k != "WEBKIT_DISABLE_DMABUF_RENDERER"}
            env.update(VARIANTS[name]["env"])
            cmd = [sys.executable, str(Path(__file__).resolve()), "--child", name, "--bundle", str(bundle), "--seconds", str(args.seconds),
                   "--size", args.size, "--scenes", args.scenes] + (["--maximize"] if args.maximize else [])
            try:
                proc = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=longest(args.seconds) + 60)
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
        if outcome.get("noPointer"):
            print(f"{name}: the pointer never reached the sidebar")
            if sys.platform == "darwin" and not args.chromium:
                unreached.append(name)
            else:
                errors.append(f"{name}: the pointer never reached the sidebar")
        for scene, intervals in outcome["result"].items():
            s = summarize(intervals)
            if s:
                rows.append((name, scene, s, outcome.get("size")))
    return rows, errors, unreached


def averages(rows):
    by = {}
    for name, scene, s, _ in rows:
        if scene == RESPONSE:
            continue
        by.setdefault((name, scene), []).append(s["fps"])
    return {k: statistics.fmean(v) for k, v in by.items()}


RESPONSE = "sidebar response"


def response_failures(rows, ratio):
    times = {}
    for name, scene, s, _ in rows:
        if scene == RESPONSE:
            times.setdefault(name, []).append(s["median"])
    times = {k: statistics.fmean(v) for k, v in times.items()}
    if "wallpaper" not in times or len(times) < 2:
        return ["--response-ratio needs the wallpaper variant and at least one of wallpaper-empty and wallpaper-short"]
    limit = times["wallpaper"] * ratio + 20
    fps = {k[0]: v for k, v in averages(rows).items() if k[1] == "sidebar hover"}
    slow = [f"{name} sidebar hover: {value:.1f} fps, {ratio} times slower than with a long list ({fps['wallpaper']:.1f} fps)"
            for name, value in sorted(fps.items()) if "wallpaper" in fps and value * ratio < fps["wallpaper"]]
    return slow + [f"{name}: a sidebar row lights up after {ms:.0f} ms, more than {limit:.0f} ms (with a long list {times['wallpaper']:.0f} ms)"
            for name, ms in sorted(times.items()) if ms > limit]


HOVER_SCENES = ("sidebar hover", "list hover")
SMOOTH_FPS = 55


def never_shown(rows, errors):
    return bool(errors) and not rows and all(e.endswith(UNSEEN) for e in errors)


def check(rows, errors, unreached, min_fps, hover_gain=0, response_ratio=0):
    failures = list(errors)
    if response_ratio and not unreached and rows:
        failures += response_failures(rows, response_ratio)
    fps = averages(rows)
    lighter = [n for n in ("quality-auto", "quality-balanced", "quality-light") if any(k[0] == n for k in fps)]
    for (name, scene), value in sorted(fps.items()):
        if name in lighter and value < min_fps:
            failures.append(f"{name} {scene}: {value:.1f} fps, less than {min_fps}")
        full = fps.get(("quality-full", scene))
        if name in lighter and full and value < full * 0.85:
            failures.append(f"{name} {scene}: {value:.1f} fps, slower than quality-full ({full:.1f} fps)")
    for scene in HOVER_SCENES if hover_gain else ():
        auto, balanced = fps.get(("quality-auto", scene)), fps.get(("quality-balanced", scene))
        if auto is None or balanced is None:
            failures.append(f"{scene}: quality-auto and quality-balanced are both needed for --hover-gain")
        elif auto < min(SMOOTH_FPS, balanced * hover_gain):
            failures.append(f"quality-auto {scene}: {auto:.1f} fps, neither {SMOOTH_FPS} fps nor {hover_gain} times quality-balanced ({balanced:.1f} fps)")
    if not rows and not failures and not unreached:
        failures.append("nothing was measured")
    return failures


def report(args, rows):
    print(f"\n{'variant':<16} {'scene':<16} {'fps':>6} {'p95 ms':>7} {'>25ms':>6} {'worst':>7}")
    lit = [(name, s) for name, scene, s, _ in rows if scene == RESPONSE]
    rows = [r for r in rows if r[1] != RESPONSE]
    for name, scene, s, size in rows:
        print(f"{name:<16} {scene:<16} {s['fps']:>6} {s['p95']:>7} {s['slow']:>5}% {s['worst']:>7}")
    if lit:
        print("\ntime until a sidebar row under the pointer has lit up")
        for name, s in lit:
            print(f"{name:<16} median {s['median']:>6} ms  p95 {s['p95']:>6} ms  worst {s['worst']:>6} ms")
    if rows:
        w, h, dpr = rows[0][3]
        print(f"\nviewport {w}x{h} CSS px at {dpr}x; fps is the requestAnimationFrame rate, >25ms the share of frames slower than 40 fps")
    if args.json:
        Path(args.json).write_text(json.dumps([{"variant": n, "scene": sc, **s} for n, sc, s, _ in rows] + [{"variant": n, "scene": RESPONSE, **s} for n, s in lit], indent=2), encoding="utf-8")
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary and lit:
        lines = [f"### Sidebar response: {args.label or ''}", "", "| Variant | Median ms | p95 ms | Worst ms |", "| --- | ---: | ---: | ---: |"]
        lines += [f"| {n} | {s['median']} | {s['p95']} | {s['worst']} |" for n, s in lit]
        with open(summary, "a", encoding="utf-8") as f:
            f.write("\n".join(lines) + "\n\n")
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
    rows, errors, unreached = measure(args, bundle, names)
    failures = check(rows, errors, unreached, args.min_fps, args.hover_gain, args.response_ratio) if args.check else []
    attempt = 1
    while failures and attempt < args.attempts:
        attempt += 1
        print(f"\n{len(failures)} check(s) failed; measuring again (attempt {attempt} of {args.attempts}):")
        for f in failures:
            print(f"  {f}")
        rows, errors, unreached = measure(args, bundle, names)
        failures = check(rows, errors, unreached, args.min_fps, args.hover_gain, args.response_ratio)
    report(args, rows)
    if unreached:
        print(f"::warning title=Sidebar not measured::macOS gave the test window no pointer moves ({', '.join(sorted(set(unreached)))}), so only scrolling was checked")
    if failures and never_shown(rows, errors):
        print("::warning title=Drawing not measured::macOS never showed the test window on this machine, so nothing could be measured")
        return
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
    ap.add_argument("--scenes", default="", help="comma separated scenes to measure, such as 'sidebar hover' (default all)")
    ap.add_argument("--size", default="1180x760", help="window size in logical pixels (default 1180x760, the app's default)")
    ap.add_argument("--hover-gain", type=float, default=0, help="with --check, how many times faster Automatic must be than Balanced while the "
                                                                    "pointer moves over the sidebar and the list (for 4K screens on Linux)")
    ap.add_argument("--response-ratio", type=float, default=0, help="with --check, how many times slower the sidebar may be with an empty "
                                                                        "or short list than with a long one")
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
        if sys.platform == "darwin":
            return mac_child(Path(args.bundle), args.child, args.seconds, args.size, args.scenes)
        child(Path(args.bundle), args.child, args.seconds, args.size, args.maximize, args.scenes)
    else:
        run(args)


if __name__ == "__main__":
    main()
