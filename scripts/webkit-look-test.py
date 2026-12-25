#!/usr/bin/env python3
import argparse
import functools
import http.server
import json
import shutil
import socketserver
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
KINDS = ("native", "cut", "narrow", "outside", "covered", "overlap", "twice", "tiny")


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


def prepare(out, lang, theme):
    if out.exists():
        shutil.rmtree(out)
    with tempfile.TemporaryDirectory() as work:
        made = Path(work) / "bundle"
        subprocess.run([sys.executable, str(HERE / "webkit-lag-test.py"), "--prepare", str(made)], check=True, stdout=subprocess.DEVNULL)
        shutil.copytree(made / "dist", out / "dist")
    for code in lang:
        for look in theme:
            subprocess.run(["node", str(HERE / "ui" / "linux-look.mjs"), str(out), code, look], check=True)
    shutil.copy2(__file__, out / "webkit-look-test.py")
    print(f"wrote {out}")


def look(bundle, spec, only, pictures, width, height):
    import gi
    for name, version in (("Gdk", "3.0"), ("Gtk", "3.0"), ("WebKit2", "4.1")):
        gi.require_version(name, version)
    from gi.repository import Gdk, GLib, Gtk, WebKit2

    about = json.loads(spec.read_text(encoding="utf-8"))
    views = [v for v in about["views"] if not only or any(w in v[0] for w in only)]
    served = socketserver.ThreadingTCPServer(("127.0.0.1", 0), functools.partial(Quiet, directory=str(bundle / "dist")))
    served.daemon_threads = True
    threading.Thread(target=served.serve_forever, daemon=True).start()
    manager = WebKit2.UserContentManager()
    top = WebKit2.UserContentInjectedFrames.TOP_FRAME
    first = WebKit2.UserScriptInjectionTime.START
    manager.add_script(WebKit2.UserScript(about["start"], top, first, None, None))
    manager.add_script(WebKit2.UserScript(f"window.__audit = {about['audit']}; window.__scrolled = {about['scrolled']}; window.__say = (x) => webkit.messageHandlers.look.postMessage(JSON.stringify(x));", top, first, None, None))
    manager.register_script_message_handler("look")
    view = WebKit2.WebView.new_with_user_content_manager(manager)
    window = Gtk.Window()
    window.set_default_size(*about.get("size", (width, height)))
    window.add(view)
    window.show_all()
    found = {}
    state = {"at": -1, "page": 0, "since": time.monotonic()}

    def run(script):
        view.evaluate_javascript(script, -1, None, None, None, None)

    def following():
        state["at"] += 1
        state["page"] = 0
        state["since"] = time.monotonic()
        if state["at"] >= len(views):
            Gtk.main_quit()
            return False
        run("(async () => { const app = window.__multronApp; try { " + about["closed"] + "; " + views[state["at"]][1] + " } catch (e) { __say({ error: String(e) }); return; }"
            " await new Promise((r) => setTimeout(r, 420)); let out; try { out = window.__audit(); } catch (e) { out = { error: String(e) }; } __say(out); })()")
        return False

    def further():
        state["page"] += 1
        state["since"] = time.monotonic()
        run("(async () => { if (" + str(state["page"]) + " > 14 || !window.__scrolled()) { window.__scrolled(true); __say({ done: true }); return; } await new Promise((r) => setTimeout(r, 90)); __say(window.__audit()); })()")

    def told(_, result):
        value = result.get_js_value() if hasattr(result, "get_js_value") else result
        said = json.loads(value.to_string())
        if said.get("ready") or said.get("done"):
            following()
            return
        name = views[state["at"]][0]
        if "error" in said:
            found.setdefault(f"error: {said['error']}", []).append(name)
        for kind in KINDS:
            for text in said.get(kind, []):
                found.setdefault(f"{about['meaning'][kind]}: {text}", []).append(name)
        if pictures:
            inside = window.get_window()
            Gdk.pixbuf_get_from_window(inside, 0, 0, inside.get_width(), inside.get_height()).savev(str(pictures / f"{state['at']:03d}-{name.replace(' ', '-').replace('&', 'and')}{'-' + str(state['page']) if state['page'] else ''}.png"), "png", [], [])
        further()

    def late():
        if time.monotonic() - state["since"] > 30:
            found.setdefault("error: the page does not answer", []).append(views[state["at"]][0] if state["at"] >= 0 else "start")
            Gtk.main_quit()
            return False
        return True

    manager.connect("script-message-received::look", told)
    view.connect("load-changed", lambda _, e: e == WebKit2.LoadEvent.FINISHED and run(
        "(async () => { for (let i = 0; i < 200; i++) { if (" + about["ready"] + ") break; await new Promise((r) => setTimeout(r, 100)); } __say({ ready: true }); })()"))
    view.load_uri(f"http://127.0.0.1:{served.server_address[1]}/index.html{about['hash']}")
    GLib.timeout_add_seconds(2, late)
    Gtk.main()
    for text, places in found.items():
        more = f" and {len(places) - 3} more" if len(places) > 3 else ""
        print(f"  FAIL {text}  ({spec.stem}: {'; '.join(places[:3])}{more})")
    print(f"{spec.stem}: {max(state['at'], 0)} of {len(views)} pages looked at, {len(found)} problem(s)", flush=True)
    return bool(found) or state["at"] < len(views)


def main():
    ap = argparse.ArgumentParser(description="Opens every page, tab, menu and dialog in WebKitGTK, the engine the app uses on Linux, and looks for controls drawn by the system and texts that are cut off.")
    ap.add_argument("--prepare", metavar="DIR", help="build the pages into DIR")
    ap.add_argument("--lang", default="en", help="with --prepare, comma separated languages (default en)")
    ap.add_argument("--theme", default="dark", help="with --prepare, comma separated: dark, light (default dark)")
    ap.add_argument("--bundle", default=".", help="folder made by --prepare (default the current folder)")
    ap.add_argument("--only", default="", help="comma separated words, looks only at pages with one of them in the name")
    ap.add_argument("--pictures", metavar="DIR", help="save a picture of every page")
    ap.add_argument("--size", default="1180x760", help="window size (default 1180x760)")
    ap.add_argument("--one", help=argparse.SUPPRESS)
    a = ap.parse_args()
    if a.prepare:
        prepare(Path(a.prepare), a.lang.split(","), a.theme.split(","))
        return
    bundle = Path(a.bundle).resolve()
    if a.one:
        pictures = Path(a.pictures) if a.pictures else None
        sys.exit(1 if look(bundle, bundle / a.one, [w for w in a.only.split(",") if w], pictures, *map(int, a.size.split("x"))) else 0)
    bad = False
    for spec in sorted(bundle.glob("look-*.json")):
        more = []
        if a.pictures:
            folder = Path(a.pictures) / spec.stem
            folder.mkdir(parents=True, exist_ok=True)
            more = ["--pictures", str(folder)]
        bad |= subprocess.run([sys.executable, __file__, "--bundle", str(bundle), "--one", spec.name, "--only", a.only, "--size", a.size, *more]).returncode != 0
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
