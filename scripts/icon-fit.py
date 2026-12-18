#!/usr/bin/env python3
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ICONS = ROOT / "frontend" / "src" / "components" / "Icon.svelte"
OUT = ROOT / "frontend" / "src" / "lib" / "icon-fit.ts"
KEEP = {"magnetFace", "magnetMouth", "grip", "list", "chevron", "chevronDown", "chevronUp", "x", "stop", "check", "plus", "play", "pause"}
TARGET = 18.0
SMALL = 17.0
LARGE = 19.5
LARGEST = 19.0
MAX_SCALE = 1.25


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


def icon_paths():
    text = ICONS.read_text(encoding="utf-8")
    found = dict(re.findall(r"\n    (\w+): '([^']+)'", text))
    if len(found) < 20:
        raise SystemExit(f"only {len(found)} icons were found in {ICONS}")
    return found


def measure(browser, paths):
    page = ("<html><body><svg id=s width=0 height=0></svg><pre id=o></pre><script>const d=" + json.dumps(paths) +
            ";const s=document.getElementById('s');const r={};for(const[k,v]of Object.entries(d)){const p=document.createElementNS('http://www.w3.org/2000/svg','path');"
            "p.setAttribute('d',v);s.appendChild(p);const b=p.getBBox();r[k]=[b.x,b.y,b.width,b.height];}"
            "document.getElementById('o').textContent='ICONFIT'+JSON.stringify(r)+'ICONFIT';</script></body></html>")
    with tempfile.TemporaryDirectory() as tmp:
        html = Path(tmp) / "icons.html"
        html.write_text(page, encoding="utf-8")
        last = ""
        for attempt in range(3):
            try:
                out = subprocess.run([browser, "--headless=new", "--disable-gpu", f"--user-data-dir={Path(tmp) / f'profile{attempt}'}",
                                      "--dump-dom", html.as_uri()], capture_output=True, text=True, timeout=90).stdout
            except subprocess.TimeoutExpired:
                last = "the browser did not answer in 90 seconds"
                continue
            m = re.search(r"ICONFIT(\{.*?\})ICONFIT", out, re.S)
            if m:
                return json.loads(m.group(1))
            last = "the browser printed no measurements"
        raise SystemExit(f"could not measure the icons: {last}")


def fit(box):
    x, y, w, h = box
    big = max(w, h)
    if big <= 0:
        return None
    if big < SMALL:
        k = min(TARGET / big, MAX_SCALE)
    elif big > LARGE:
        k = LARGEST / big
    else:
        k = 1.0
    cx, cy = x + w / 2, y + h / 2
    tx, ty = 12 - k * cx, 12 - k * cy
    if abs(k - 1) < 0.02 and abs(tx) < 0.2 and abs(ty) < 0.2:
        return None
    return [round(tx, 2), round(ty, 2), round(k, 3)]


def render(table):
    rows = [f"  {name}: [{t[0]}, {t[1]}, {t[2]}]," for name, t in sorted(table.items())]
    return "export const iconFit: Record<string, [number, number, number]> = {\n" + "\n".join(rows) + "\n};\n"


def main():
    ap = argparse.ArgumentParser(description="Center the interface icons and give them the same visual size.")
    ap.add_argument("--browser")
    ap.add_argument("--check", action="store_true", help="fail when icon-fit.ts is out of date instead of writing it")
    args = ap.parse_args()
    paths = icon_paths()
    boxes = measure(find_browser(args.browser), paths)
    missing = sorted(set(paths) - set(boxes))
    if missing:
        raise SystemExit("not measured: " + ", ".join(missing))
    table = {}
    for name in paths:
        if name in KEEP:
            continue
        t = fit(boxes[name])
        if t:
            table[name] = t
    text = render(table)
    if args.check:
        if not OUT.exists() or OUT.read_text(encoding="utf-8").replace("\r\n", "\n") != text:
            print(f"{OUT.relative_to(ROOT)} is out of date; run python scripts/icon-fit.py")
            sys.exit(1)
        print(f"{OUT.relative_to(ROOT)} is up to date ({len(table)} of {len(paths)} icons adjusted)")
        return
    OUT.write_text(text, encoding="utf-8", newline="\n")
    print(f"wrote {OUT.relative_to(ROOT)}: {len(table)} of {len(paths)} icons adjusted")


if __name__ == "__main__":
    main()
