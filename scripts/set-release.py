#!/usr/bin/env python3
import argparse
import datetime
import html
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

def find_root():
    here = Path(__file__).resolve().parent.parent
    for c in [os.environ.get("MULTRON_REPO"), here, Path.cwd(), *Path.cwd().parents, Path.home() / "Documents" / "GitHub" / "Multron-Download-Manager"]:
        if c and (Path(c) / "src-tauri" / "tauri.conf.json").is_file():
            return Path(c).resolve()
    sys.exit("run this inside the Multron Download Manager repository or set MULTRON_REPO to its folder")


ROOT = find_root()
SET_RELEASE = 'python "' + str(Path(__file__).resolve().parent / "set-release.py") + '"'
METAINFO = [
    "flatpak/io.github.Multron_Community.MultronDownloadManager.metainfo.xml",
    "packaging/flathub/io.github.Multron_Community.MultronDownloadManager.metainfo.xml",
]
PAD = "multron-download-manager.xml"
JSON_FILES = ["package.json", "frontend/package.json", "src-tauri/tauri.conf.json"]
LOCK_FILES = ["package-lock.json", "frontend/package-lock.json"]
EXTENSION = "extension/manifest.json"
CARGO = "src-tauri/Cargo.toml"
CARGO_LOCK = "src-tauri/Cargo.lock"
APP_CRATE = "multron-download-manager"
SNAPSHOTS = "src-tauri/tests/fixtures/saved-data"
SNAPSHOT_TEST = "saved_data_tests::write_saved_data_snapshot"
STEPS = 10
SEMVER = re.compile(r"(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?")


class Problem(Exception):
    pass


def read(path):
    with open(ROOT / path, encoding="utf-8", newline="") as f:
        return f.read()


def write(path, text):
    with open(ROOT / path, "w", encoding="utf-8", newline="") as f:
        f.write(text)


def key(v):
    m = SEMVER.fullmatch(v)
    if not m:
        raise Problem(f"'{v}' is not a version like 1.2.3")
    return (int(m[1]), int(m[2]), int(m[3]), 0 if m[4] else 1, m[4] or "")


def next_version(v):
    major, minor, patch = (int(x) for x in v.split("-")[0].split("."))
    patch += 1
    if patch > STEPS:
        patch, minor = 0, minor + 1
    if minor > STEPS:
        minor, major = 0, major + 1
    return f"{major}.{minor}.{patch}"


def bump(v, part):
    major, minor, patch = (int(x) for x in v.split("-")[0].split("."))
    if part == "patch":
        return next_version(v)
    if part == "minor" and minor < STEPS:
        return f"{major}.{minor + 1}.0"
    return f"{major + 1}.0.0"


def current_version():
    return json.loads(read("src-tauri/tauri.conf.json"))["version"]


def tags():
    try:
        out = subprocess.run(["git", "tag", "--list", "v*"], cwd=ROOT, capture_output=True, text=True).stdout
    except OSError:
        return []
    found = []
    for t in out.split():
        try:
            found.append((key(t[1:]), t))
        except Problem:
            pass
    return [t for _, t in sorted(found, reverse=True)]


def sub_once(text, rx, value, where):
    m = re.search(rx, text, re.S)
    if not m:
        raise Problem(f"{where}: could not find the version")
    return text[: m.start(2)] + value + text[m.end(2):], m[2]


def set_json(path, version):
    text = read(path)
    new, old = sub_once(text, r'^(\{\s*(?:"[^"]*"\s*:\s*(?:"[^"]*"|\d+|true|false)\s*,\s*)*?"version"\s*:\s*")([^"]*)(")', version, path)
    if json.loads(new).get("version") != version:
        raise Problem(f"{path}: the top-level version was not the one changed")
    return old, new


def set_lock(path, version):
    text = read(path)
    new, old = sub_once(text, r'^(\{\s*"name"\s*:\s*"[^"]*"\s*,\s*"version"\s*:\s*")([^"]*)(")', version, path)
    new, _ = sub_once(new, r'("packages"\s*:\s*\{\s*""\s*:\s*\{[^{}]*?"version"\s*:\s*")([^"]*)(")', version, path)
    data = json.loads(new)
    if data.get("version") != version or data["packages"][""].get("version") != version:
        raise Problem(f"{path}: the version did not change in both places")
    return old, new


def set_cargo(version):
    text = read(CARGO)
    m = re.search(r'^\[package\]\s*$', text, re.M)
    if not m:
        raise Problem(f"{CARGO}: no [package] section")
    rest = text[m.end():]
    end = re.search(r"^\[", rest, re.M)
    section = rest[: end.start()] if end else rest
    vm = re.search(r'^(version\s*=\s*")([^"]*)(")', section, re.M)
    if not vm:
        raise Problem(f"{CARGO}: no version in [package]")
    start = m.end() + vm.start(2)
    return vm[2], text[:start] + version + text[m.end() + vm.end(2):]


def set_cargo_lock(version):
    text = read(CARGO_LOCK)
    rx = r'(\[\[package\]\]\r?\nname = "' + re.escape(APP_CRATE) + r'"\r?\nversion = ")([^"]*)(")'
    new, old = sub_once(text, rx, version, CARGO_LOCK)
    return old, new


def set_extension(version):
    text = read(EXTENSION)
    plain = version.split("-")[0]
    new, old = sub_once(text, r'^(\{.*?"version"\s*:\s*")([^"]*)(")', plain, EXTENSION)
    if json.loads(new).get("version") != plain:
        raise Problem(f"{EXTENSION}: the version was not the one changed")
    return old, new


def set_pad(old_version, version, day):
    text = read(PAD)
    text, old = sub_once(text, r"(<Program_Version>)([^<]*)(</Program_Version>)", version, PAD)
    m = re.search(r"<Primary_Download_URL>([^<]*)</Primary_Download_URL>", text)
    if not m:
        raise Problem(f"{PAD}: no Primary_Download_URL")
    url = m[1].replace(f"/v{old}/", f"/v{version}/").replace(f"-{old}-", f"-{version}-")
    if f"/v{version}/" not in url:
        raise Problem(f"{PAD}: Primary_Download_URL does not name v{old}: {m[1]}")
    text = text[: m.start(1)] + url + text[m.end(1):]
    for part, value in (("Year", day.year), ("Month", day.month), ("Day", day.day)):
        text, _ = sub_once(text, rf"(<Program_Release_{part}>)([^<]*)(</Program_Release_{part}>)", str(value), PAD)
    return old, text


def notes_summary(version):
    path = ROOT / "release-notes" / f"v{version}.md"
    if not path.is_file():
        return None
    for block in re.split(r"\n\s*\n", path.read_text(encoding="utf-8").replace("\r\n", "\n")):
        b = block.strip()
        if b and not b.startswith("#") and not b.startswith("- "):
            b = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", b)
            b = re.sub(r"(\*\*|__|`)", "", b)
            return " ".join(b.split())
    return None


def set_metainfo(path, version, day, summary, sync):
    text = read(path)
    nl = "\r\n" if "\r\n" in text else "\n"
    entry = re.search(r'<release\b[^>]*\bversion="' + re.escape(version) + r'"[^>]*>', text)
    if entry:
        tag = entry[0]
        dm = re.search(r'\bdate="([^"]*)"', tag)
        old = dm[1] if dm else None
        new_tag = re.sub(r'\bdate="[^"]*"', f'date="{day.isoformat()}"', tag) if dm else tag[:-1] + f' date="{day.isoformat()}">'
        text = text[: entry.start()] + new_tag + text[entry.end():]
        if sync:
            if summary is None:
                raise Problem(f"release-notes/v{version}.md has no summary paragraph to copy into {path}")
            close = text.find("</release>", entry.start())
            block = text[entry.start():close]
            pm = re.search(r"(<description>\s*)(.*?)(\s*</description>)", block, re.S)
            if not pm:
                raise Problem(f"{path}: the entry for {version} has no <description>")
            body = f"<p>{html.escape(summary, quote=False)}</p>"
            start = entry.start() + pm.start(2)
            text = text[:start] + body + text[entry.start() + pm.end(2):]
            return f"{version} on {old}", text
        return f"{version} on {old}", text
    if summary is None:
        return None, None
    m = re.search(r"^([ \t]*)<releases>[ \t]*\r?\n", text, re.M)
    if not m:
        raise Problem(f"{path}: no <releases>")
    indent = m[1]
    step = "  "
    first = re.search(r"^([ \t]*)<release\b", text[m.end():], re.M)
    if first:
        step = first[1][len(indent):] or step
    i1, i2, i3 = indent + step, indent + step * 2, indent + step * 3
    block = (
        f'{i1}<release version="{version}" date="{day.isoformat()}">{nl}'
        f"{i2}<description>{nl}"
        f"{i3}<p>{html.escape(summary, quote=False)}</p>{nl}"
        f"{i2}</description>{nl}"
        f"{i1}</release>{nl}"
    )
    return "new entry", text[: m.end()] + block + text[m.end():]


def plan(version, day, old_version, sync=False):
    changes = []
    for path in JSON_FILES:
        old, new = set_json(path, version)
        changes.append((path, old, new))
    for path in LOCK_FILES:
        old, new = set_lock(path, version)
        changes.append((path, old, new))
    old, new = set_extension(version)
    changes.append((EXTENSION, old, new))
    old, new = set_cargo(version)
    changes.append((CARGO, old, new))
    old, new = set_cargo_lock(version)
    changes.append((CARGO_LOCK, old, new))
    old, new = set_pad(old_version, version, day)
    changes.append((PAD, old, new))
    summary = notes_summary(version)
    skipped = []
    for path in METAINFO:
        old, new = set_metainfo(path, version, day, summary, sync)
        if new is None:
            skipped.append(path)
        else:
            changes.append((path, old, new))
    return changes, skipped


def write_snapshot(version):
    cmd = ["cargo", "test", "--manifest-path", "src-tauri/Cargo.toml", "--lib", SNAPSHOT_TEST, "--", "--ignored", "--exact", "--nocapture"]
    shown = f"MULTRON_SNAPSHOT_VERSION={version} " + " ".join(cmd)
    if not shutil.which("cargo"):
        raise Problem(f"cargo is not installed, so {SNAPSHOTS}/v{version} was not written; run {shown}")
    print(f"writing the saved data of {version} to {SNAPSHOTS}/v{version} for the upgrade tests ...", flush=True)
    try:
        p = subprocess.run(cmd, cwd=ROOT, env=dict(os.environ, MULTRON_SNAPSHOT_VERSION=version), capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=3600)
    except subprocess.TimeoutExpired:
        raise Problem(f"writing {SNAPSHOTS}/v{version} took more than an hour; run {shown}")
    out = (p.stdout or "") + (p.stderr or "")
    if p.returncode != 0:
        raise Problem(f"writing {SNAPSHOTS}/v{version} failed (exit {p.returncode}); run {shown}\n" + "\n".join(out.strip().splitlines()[-25:]))
    empty = re.search(r"^these values are empty.*?(?=^test |\Z)", out, re.S | re.M)
    print(f"wrote {SNAPSHOTS}/v{version}")
    if empty:
        print(empty.group(0).rstrip())


def main():
    ap = argparse.ArgumentParser(
        description="Sets the version and the release date in every file that carries them: package.json, frontend/package.json, "
        "both package-lock.json files, src-tauri/tauri.conf.json, src-tauri/Cargo.toml, src-tauri/Cargo.lock, extension/manifest.json, "
        "the PAD file and both AppStream metainfo files (a new release entry is added from the summary of release-notes/v<version>.md), "
        "and writes the data this version saves to src-tauri/tests/fixtures/saved-data/v<version>, which later versions are tested against."
    )
    ap.add_argument("version", nargs="?", help="the new version, for example 1.2.2, or patch, minor or major for the next one of that kind (1.2.1 -> 1.2.2, 1.3.0 or 2.0.0; default: keep the current version)")
    ap.add_argument("--next", action="store_true", help="use the version after the current one (each part counts up to 10)")
    ap.add_argument("--auto", action="store_true", help="keep the current version while it is not tagged, otherwise use the next one")
    ap.add_argument("--date", help="the release date as YYYY-MM-DD (default: today)")
    ap.add_argument("--sync-metainfo", action="store_true", help="also copy the summary paragraph of release-notes/v<version>.md into the metainfo entry of this version")
    ap.add_argument("--check", action="store_true", help="change nothing; exit 1 when a file has another version or date")
    ap.add_argument("--dry-run", action="store_true", help="show what would change without writing")
    ap.add_argument("--no-snapshot", action="store_true", help="do not write the saved data snapshot of the version (it needs cargo and a build of the app)")
    args = ap.parse_args()
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    try:
        day = datetime.date.fromisoformat(args.date) if args.date else datetime.date.today()
        if day > datetime.date.today() + datetime.timedelta(days=30):
            raise Problem(f"{day} is more than 30 days ahead; give the day you publish")
        current = current_version()
        if sum(bool(x) for x in (args.next, args.auto, args.version)) > 1:
            raise Problem("give only one of a version, --next and --auto")
        if args.auto:
            args.next = f"v{current}" in tags()
        if args.version in ("patch", "minor", "major"):
            version = bump(current, args.version)
        else:
            version = next_version(current) if args.next else (args.version or current).lstrip("v")
        key(version)
        released = tags()
        if f"v{version}" in released:
            raise Problem(f"v{version} is already tagged; choose a newer version")
        if released and key(version) <= key(released[0][1:]):
            raise Problem(f"{version} is not newer than the latest tag {released[0]}")
        changes, skipped = plan(version, day, current, args.sync_metainfo)
    except (Problem, OSError, json.JSONDecodeError) as e:
        print(f"FAIL {e}")
        return 1
    for path in skipped:
        print(f"SKIP {path}: no entry for {version} yet; write the summary paragraph of release-notes/v{version}.md and run this again")
    changed = [(p, o, n) for p, o, n in changes if n != read(p)]
    snapshot = (ROOT / SNAPSHOTS / f"v{version}").is_dir()
    if args.check:
        for path, old, new in changes:
            print(f"{'ok  ' if new == read(path) else 'DIFF'} {path}: {old}")
        print(f"{'ok  ' if snapshot else 'MISS'} {SNAPSHOTS}/v{version}")
        if changed or skipped or not snapshot:
            print(f"{len(changed)} file(s) differ from version {version} on {day}; run {SET_RELEASE} {'' if version == current else version + ' '}--date {day}".replace("  ", " "))
            return 1
        print(f"every file says version {version} on {day}")
        return 0
    if not changed:
        print(f"every file already says version {version} on {day}")
    else:
        verb = "would change" if args.dry_run else "changed"
        for path, old, new in changes:
            if new == read(path):
                continue
            if not args.dry_run:
                write(path, new)
            print(f"{verb} {path} (was {old})")
    if args.dry_run:
        if not args.no_snapshot:
            print(f"would write {SNAPSHOTS}/v{version}")
        print("nothing written (--dry-run)")
        return 0
    if changed:
        print(f"version {version}, release date {day}")
        if version != current:
            print("the PAD file sizes are from the last setup; npm run build:windows or node scripts/pad.mjs refreshes them")
    if args.no_snapshot:
        return 0
    try:
        write_snapshot(version)
    except Problem as e:
        print(f"FAIL {e}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
