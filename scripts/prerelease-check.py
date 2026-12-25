#!/usr/bin/env python3
import argparse
import base64
import datetime
import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

def find_root():
    here = Path(__file__).resolve().parent.parent
    for c in [os.environ.get("MULTRON_REPO"), here, Path.cwd(), *Path.cwd().parents, Path.home() / "Documents" / "GitHub" / "Multron-Download-Manager"]:
        if c and (Path(c) / "src-tauri" / "tauri.conf.json").is_file():
            return Path(c).resolve()
    sys.exit("run this inside the Multron Download Manager repository or set MULTRON_REPO to its folder")


ROOT = find_root()
SET_RELEASE = 'python "' + str(Path(__file__).resolve().parent / "set-release.py") + '"'
REPO = "Multron-Community/Multron-Download-Manager"
APP_CRATE = "multron-download-manager"
WORKSPACE_CRATES = {"multron-download-manager", "multron-http-helper", "multron-cli"}
METAINFO = [
    "flatpak/io.github.Multron_Community.MultronDownloadManager.metainfo.xml",
    "packaging/flathub/io.github.Multron_Community.MultronDownloadManager.metainfo.xml",
]
FLATHUB_MANIFEST = "packaging/flathub/io.github.Multron_Community.MultronDownloadManager.yml"
SNAPSHOTS = "src-tauri/tests/fixtures/saved-data"
PAD = "multron-download-manager.xml"
SKIP_DIRS = (
    "node_modules/",
    "target/",
    "frontend/dist/",
    "extension-build/",
    "src-tauri/gen/",
    "release-notes/",
    "lang/",
)
CHANGED_LIBRARIES = ("src-tauri/patches/",)
SLASH_COMMENTS = {".rs", ".ts", ".js", ".mjs", ".cjs", ".svelte", ".css", ".scss"}
HASH_COMMENTS = {".yml", ".yaml", ".sh", ".py", ".toml", ".ebuild", ".eclass", ".ps1", ".conf", ".desktop"}
HASH_NAMES = {"Dockerfile", "PKGBUILD", "Makefile"}
TEXT_TYPES = SLASH_COMMENTS | HASH_COMMENTS | {".json", ".md", ".html", ".xml", ".txt", ".ini", ".nsi", ".nsh", ".wxs"}
SECRETS = [
    ("a private key", re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----")),
    ("a GitHub token", re.compile(r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{36}\b")),
    ("a GitHub token", re.compile(r"\bgithub_pat_[A-Za-z0-9_]{50,}\b")),
    ("an AWS key", re.compile(r"\bAKIA[0-9A-Z]{16}\b")),
    ("a Slack token", re.compile(r"\bxox[abpr]-[A-Za-z0-9-]{10,}\b")),
    ("a DeepL key", re.compile(r"\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}:fx\b")),
    ("an API key", re.compile(r"\bsk-[A-Za-z0-9_-]{32,}\b")),
    ("a minisign or Tauri secret key", re.compile(r"untrusted comment: (?:minisign|rsign) (?:encrypted )?secret key")),
]
SECRET_FILES = re.compile(r"(?:^|/)(?:\.env(?:\.[^/]+)?|[^/]*\.(?:key|pem|p12|pfx|jks|keystore)|id_(?:rsa|ed25519|ecdsa)|[^/]*secret[^/]*\.(?:txt|json|env|key)|update-key)$", re.I)
LEFTOVERS = [
    ("dbg!", re.compile(r"\bdbg!\("), "fail", (".rs",)),
    ("todo!", re.compile(r"\btodo!\("), "fail", (".rs",)),
    ("unimplemented!", re.compile(r"\bunimplemented!\("), "fail", (".rs",)),
    ("a debug print", re.compile(r"\b(?:e?println|print)!\(\s*\"(?:DBG|DEBUG|XXX)"), "fail", (".rs",)),
    ("debugger", re.compile(r"^\s*debugger\s*;?\s*$"), "fail", (".ts", ".js", ".mjs", ".svelte")),
    ("a focused test", re.compile(r"\b(?:it|test|describe)\.only\("), "fail", (".ts", ".js", ".mjs")),
    ("console.log", re.compile(r"\bconsole\.log\("), "warn", (".ts", ".svelte")),
    ("TODO/FIXME", re.compile(r"\b(?:TODO|FIXME|XXX|HACK)\b"), "warn", None),
]
CONFLICT = re.compile(r"^(?:<{7} |={7}$|>{7} )")
BIG_FILE = 5 * 1024 * 1024

USE_COLOR = sys.stdout.isatty() and os.environ.get("NO_COLOR") is None
LABELS = {"ok": ("OK  ", "32"), "warn": ("WARN", "33"), "fail": ("FAIL", "31"), "skip": ("SKIP", "36"), "info": ("INFO", "34")}


class Report:
    def __init__(self, verbose, ci=False, warn_only=False):
        self.verbose = verbose
        self.ci = ci
        self.warn_only = warn_only
        self.annotate = os.environ.get("GITHUB_ACTIONS") == "true"
        self.counts = {k: 0 for k in LABELS}
        self.section = ""

    def start(self, title):
        self.section = title
        print()
        print(self.paint(f"== {title}", "1"))

    def paint(self, text, code):
        return f"\033[{code}m{text}\033[0m" if USE_COLOR else text

    def add(self, level, message, details=None):
        self.counts[level] += 1
        label, code = LABELS[level]
        print(f"  {self.paint(label, code)} {message}")
        if self.annotate and level in ("fail", "warn"):
            kind = "error" if level == "fail" else "warning"
            extra = "; ".join(details[:5]) if details else ""
            text = f"{self.section}: {message}" + (f" ({extra})" if extra else "")
            print(f"::{kind} title=Pre-release check::{text.replace(chr(10), ' ')}")
        if details:
            shown = details if self.verbose else details[:12]
            for d in shown:
                print(f"         {d}")
            if len(details) > len(shown):
                print(f"         ... {len(details) - len(shown)} more (use --verbose)")

    def ok(self, m, d=None):
        self.add("ok", m, d)

    def warn(self, m, d=None):
        self.add("warn", m, d)

    def fail(self, m, d=None):
        self.add("warn" if self.warn_only else "fail", m, d)

    def skip(self, m, d=None):
        self.add("skip", m, d)

    def info(self, m, d=None):
        self.add("info", m, d)


def rel(path):
    return Path(path).resolve().relative_to(ROOT).as_posix()


def read(path):
    return (ROOT / path).read_text(encoding="utf-8")


def load_json(path):
    return json.loads(read(path))


def run(args, cwd=ROOT, timeout=None, env=None):
    exe = shutil.which(args[0])
    if exe is None:
        return None
    try:
        p = subprocess.run(
            [exe, *args[1:]],
            cwd=cwd,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
            env=env,
        )
    except subprocess.TimeoutExpired:
        return subprocess.CompletedProcess(args, 124, "", f"timed out after {timeout} s")
    return p


def git(*args):
    p = run(["git", *args])
    if p is None or p.returncode != 0:
        return None
    return p.stdout


def parse_version(v):
    m = re.fullmatch(r"v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?", v.strip())
    if not m:
        return None
    return (int(m[1]), int(m[2]), int(m[3]), m[4] or "")


def version_key(v):
    major, minor, patch, pre = v
    return (major, minor, patch, 0 if pre else 1, pre)


def tail(text, n=25):
    lines = [l for l in (text or "").splitlines() if l.strip()]
    return lines[-n:]


def cargo_package_version(toml_text):
    in_package = False
    for line in toml_text.splitlines():
        s = line.strip()
        if s.startswith("["):
            in_package = s == "[package]"
            continue
        if in_package:
            m = re.match(r'version\s*=\s*"([^"]+)"', s)
            if m:
                return m[1]
    return None


def lock_packages(lock_text):
    out = []
    for block in lock_text.split("[[package]]")[1:]:
        name = re.search(r'^name = "([^"]+)"', block, re.M)
        ver = re.search(r'^version = "([^"]+)"', block, re.M)
        source = re.search(r'^source = "([^"]+)"', block, re.M)
        if name and ver:
            out.append((name[1], ver[1], source[1] if source else None))
    return out


def check_versions(r):
    r.start("Version numbers")
    found = {}
    try:
        found["src-tauri/tauri.conf.json"] = load_json("src-tauri/tauri.conf.json").get("version")
        found["package.json"] = load_json("package.json").get("version")
        found["frontend/package.json"] = load_json("frontend/package.json").get("version")
    except (OSError, json.JSONDecodeError) as e:
        r.fail(f"could not read a package file: {e}")
        return None
    version = found["src-tauri/tauri.conf.json"]
    if not version or parse_version(version) is None:
        r.fail(f"src-tauri/tauri.conf.json has no valid version ({version!r})")
        return None
    plain = version.split("-")[0]
    try:
        found["extension/manifest.json"] = load_json("extension/manifest.json").get("version")
    except (OSError, json.JSONDecodeError) as e:
        r.fail(f"extension/manifest.json cannot be read: {e}")
    found["src-tauri/Cargo.toml"] = cargo_package_version(read("src-tauri/Cargo.toml"))
    lock = [p for p in lock_packages(read("src-tauri/Cargo.lock")) if p[0] == APP_CRATE]
    found["src-tauri/Cargo.lock"] = lock[0][1] if lock else None
    for lock_file in ["package-lock.json", "frontend/package-lock.json"]:
        try:
            data = load_json(lock_file)
            found[lock_file] = data.get("version")
            found[f"{lock_file} (packages[\"\"])"] = data.get("packages", {}).get("", {}).get("version")
        except (OSError, json.JSONDecodeError) as e:
            r.fail(f"{lock_file} cannot be read: {e}")
    try:
        pad = ET.parse(ROOT / PAD).getroot()
        found[f"{PAD} (Program_Version)"] = pad.findtext(".//Program_Version")
    except (OSError, ET.ParseError) as e:
        r.fail(f"{PAD} is not valid XML: {e}")
    for path in METAINFO:
        try:
            first = ET.parse(ROOT / path).getroot().find("./releases/release")
            found[f"{path} (newest release)"] = first.get("version") if first is not None else None
        except (OSError, ET.ParseError) as e:
            r.fail(f"{path} is not valid XML: {e}")
    wrong = []
    for where, v in found.items():
        expected = plain if where == "extension/manifest.json" else version
        if v != expected:
            wrong.append(f"{where}: {v!r} (expected {expected!r})")
    if wrong:
        r.fail(f"{len(wrong)} file(s) do not say version {version}; {SET_RELEASE} {version} sets them all", wrong)
    else:
        r.ok(f"all {len(found)} version fields say {version}")
    helper = cargo_package_version(read("src-tauri/http-helper/Cargo.toml"))
    r.info(f"multron-http-helper has its own version {helper}")
    return version


def tags():
    out = git("tag", "--list", "v*")
    vs = []
    for t in (out or "").split():
        p = parse_version(t)
        if p:
            vs.append((version_key(p), t))
    return [t for _, t in sorted(vs, reverse=True)]


def check_tags(r, version):
    r.start("Tags")
    all_tags = tags()
    tag = f"v{version}"
    if tag in all_tags and r.ci:
        tagged = (git("rev-list", "-n", "1", tag) or "").strip()
        head = (git("rev-parse", "HEAD") or "").strip()
        if tagged and tagged == head:
            r.ok(f"the tag {tag} points at this commit")
        else:
            r.info(f"{version} is already tagged; raise the version before the next release")
    elif tag in all_tags:
        r.fail(f"the tag {tag} already exists; raise the version")
    else:
        r.ok(f"the tag {tag} does not exist yet")
    older = [t for t in all_tags if t != tag]
    if not older:
        r.warn("there is no earlier v* tag")
        return None
    last = older[0]
    if version_key(parse_version(version)) <= version_key(parse_version(last)):
        r.fail(f"{version} is not newer than the latest tag {last}")
    else:
        r.ok(f"{version} is newer than the latest tag {last}")
    return last


def check_release_notes(r, version):
    r.start("Release notes")
    path = f"release-notes/v{version}.md"
    if not (ROOT / path).is_file():
        r.fail(f"{path} is missing; the release workflow would generate notes from commit titles")
        return
    text = read(path).replace("\r\n", "\n")
    lines = text.strip().splitlines()
    if not lines or lines[0].strip() != f"## Multron Download Manager v{version}":
        r.fail(f"{path} does not start with '## Multron Download Manager v{version}'")
    else:
        r.ok("title line is right")
    if "### Changes" not in text:
        r.warn(f"{path} has no '### Changes' section")
    bullets = [l for l in lines if l.lstrip().startswith("- ")]
    if not bullets:
        r.fail(f"{path} lists no changes")
    else:
        r.ok(f"{len(bullets)} change(s) listed")
    intro = next((l for l in lines[1:] if l.strip() and not l.startswith("#")), "")
    if not intro or intro.lstrip().startswith("- "):
        r.warn("there is no summary paragraph before the list of changes")
    marks = [f"line {i}: {l.strip()[:100]}" for i, l in enumerate(lines, 1) if re.search(r"\b(?:TODO|TBD|FIXME|XXX)\b|lorem ipsum", l, re.I)]
    if marks:
        r.fail("placeholders are left in the notes", marks)
    other = [l for l in re.findall(r"\bv?(\d+\.\d+\.\d+)\b", text) if parse_version(l)]
    newer = sorted({v for v in other if version_key(parse_version(v)) > version_key(parse_version(version))})
    if newer:
        r.warn(f"the notes mention versions newer than {version}: {', '.join(newer)}")
    links = re.findall(r"\]\(([^)]+)\)", text)
    broken = [l for l in links if not re.match(r"https?://|#|mailto:", l) and not (ROOT / l).exists()]
    if broken:
        r.warn("links to files that do not exist", broken)
    if len(text) > 120_000:
        r.warn(f"the notes are {len(text)} characters; GitHub release bodies are limited to 125000")


def release_entries(path):
    root = ET.parse(ROOT / path).getroot()
    out = []
    for rel_el in root.findall("./releases/release"):
        desc = rel_el.find("description")
        text = " ".join("".join(desc.itertext()).split()) if desc is not None else ""
        out.append((rel_el.get("version"), rel_el.get("date"), text))
    return root, out


def check_metainfo(r, version):
    r.start("AppStream metainfo")
    today = datetime.date.today()
    texts = {}
    whole = {}
    dates = set()
    for path in METAINFO:
        try:
            root, entries = release_entries(path)
        except (OSError, ET.ParseError) as e:
            r.fail(f"{path}: {e}")
            continue
        whole[path] = entries
        if not entries:
            r.fail(f"{path} has no releases")
            continue
        v, d, text = entries[0]
        texts[path] = text
        problems = []
        if v != version:
            problems.append(f"newest release is {v}, not {version}")
        try:
            day = datetime.date.fromisoformat(d or "")
            dates.add(day)
            if day > today:
                problems.append(f"release date {day} is in the future")
        except ValueError:
            problems.append(f"release date {d!r} is not YYYY-MM-DD")
        if not text:
            problems.append("the newest release has no description")
        keys = [parse_version(e[0] or "") for e in entries]
        if any(k is None for k in keys):
            problems.append("a release has an invalid version")
        elif any(version_key(a) <= version_key(b) for a, b in zip(keys, keys[1:])):
            problems.append("releases are not sorted newest first or a version repeats")
        days = [e[1] for e in entries]
        if any(a and b and a < b for a, b in zip(days, days[1:])):
            problems.append("a newer release has an older date")
        for tag_name in ("id", "name", "summary", "metadata_license", "project_license"):
            if root.find(tag_name) is None or not (root.findtext(tag_name) or "").strip():
                problems.append(f"<{tag_name}> is missing or empty")
        if problems:
            r.fail(path, problems)
        else:
            r.ok(f"{path}: {version} on {d}")
    if len(set(texts.values())) > 1:
        r.warn("the two metainfo files describe this release differently")
    elif texts:
        r.ok("both metainfo files describe this release the same way")
    if len(whole) == 2:
        a, b = whole.values()
        if [e[:2] for e in a] != [e[:2] for e in b]:
            r.warn("the two metainfo files list different releases or dates")
    for day in dates:
        if day != today:
            (r.info if r.ci else r.warn)(f"the release date is {day}, today is {today}; {SET_RELEASE} sets today's date everywhere")
    tool = shutil.which("appstreamcli")
    if tool:
        for path in METAINFO:
            p = run(["appstreamcli", "validate", "--no-net", path])
            out = (p.stdout or "") + (p.stderr or "")
            errors = [l.strip() for l in out.splitlines() if l.startswith("E:")]
            warnings = [l.strip() for l in out.splitlines() if l.startswith("W:")]
            if errors:
                r.fail(f"appstreamcli rejects {path}", errors)
            elif warnings:
                r.warn(f"appstreamcli warns about {path}", warnings)
            elif p.returncode == 0 or "Validation was successful" in out:
                r.ok(f"appstreamcli accepts {path}")
            else:
                r.fail(f"appstreamcli could not validate {path}", tail(out))
    else:
        r.skip("appstreamcli is not installed; the Flatpak workflow validates the files")


def check_saved_data(r, version):
    r.start("Saved data for the upgrade tests")
    snap = ROOT / SNAPSHOTS / f"v{version}"
    if not snap.is_dir():
        r.fail(f"{SNAPSHOTS}/v{version} is missing; {SET_RELEASE} {version} writes it, so later versions are tested against the data this one saves")
        return
    files = [p for p in snap.rglob("*") if p.is_file()]
    r.ok(f"{SNAPSHOTS}/v{version} ({len(files)} files)")
    if not (snap / "torrent" / "expect.json").is_file():
        r.warn("the snapshot has no torrent session")
    untracked = run(["git", "ls-files", "--others", "--exclude-standard", "--", snap.relative_to(ROOT).as_posix()])
    if untracked and untracked.returncode == 0 and untracked.stdout.strip():
        r.warn("the snapshot is not committed", untracked.stdout.split("\n")[:5])


def check_pad(r, version):
    r.start("PAD file")
    try:
        pad = ET.parse(ROOT / PAD).getroot()
    except (OSError, ET.ParseError) as e:
        r.fail(f"{PAD}: {e}")
        return
    url = pad.findtext(".//Primary_Download_URL") or ""
    if f"/v{version}/" not in url or f"-{version}-" not in url:
        r.fail(f"Primary_Download_URL does not point at v{version}: {url}")
    else:
        r.ok("download address points at this version")
    try:
        day = datetime.date(
            int(pad.findtext(".//Program_Release_Year") or 0),
            int(pad.findtext(".//Program_Release_Month") or 0),
            int(pad.findtext(".//Program_Release_Day") or 0),
        )
        r.ok(f"release date {day}")
        meta = ET.parse(ROOT / METAINFO[0]).getroot().find("./releases/release")
        if meta is not None and meta.get("date") != day.isoformat():
            r.warn(f"PAD date {day} differs from the metainfo date {meta.get('date')}")
    except ValueError:
        r.fail("the PAD release date is not a valid date")
    size = pad.findtext(".//File_Size_Bytes") or "0"
    if not size.isdigit() or int(size) < 1_000_000:
        r.fail(f"File_Size_Bytes looks wrong: {size}")
    else:
        r.info(f"File_Size_Bytes {int(size):,} is the size of the last setup; the release workflow refreshes it")
    for field, limit in (("Char_Desc_45", 45), ("Char_Desc_80", 80), ("Char_Desc_250", 250), ("Char_Desc_450", 450), ("Char_Desc_2000", 2000)):
        text = pad.findtext(f".//{field}") or ""
        if not text.strip():
            r.fail(f"{field} is empty")
        elif len(text) > limit:
            r.fail(f"{field} is {len(text)} characters, the limit is {limit}")


def check_flathub(r, version, last_tag):
    r.start("Flathub manifest")
    path = ROOT / FLATHUB_MANIFEST
    if not path.is_file():
        r.skip(f"{FLATHUB_MANIFEST} not found")
        return
    text = path.read_text(encoding="utf-8")
    points = sorted(set(re.findall(r"/releases/download/(v[^/]+)/", text)))
    if f"v{version}" in points:
        r.warn(f"the manifest already points at v{version}, but those files exist only after the release")
    elif last_tag and points == [last_tag]:
        r.ok(f"points at {last_tag}; the release workflow moves it to v{version} after publishing")
    else:
        r.info(f"points at {', '.join(points) or 'nothing'}; the release workflow updates it after publishing")
    shas = re.findall(r"sha256:\s*([0-9a-f]+)", text)
    bad = [s for s in shas if len(s) != 64]
    if bad:
        r.fail("a sha256 in the manifest is not 64 hex digits", bad)


def check_git(r, last_tag):
    r.start("Git")
    branch = (git("rev-parse", "--abbrev-ref", "HEAD") or "").strip()
    if r.ci:
        r.info(f"running in CI on {os.environ.get('GITHUB_REF_NAME') or branch}")
    elif branch != "main":
        r.warn(f"you are on {branch!r}, not main")
    else:
        r.ok("on main")
    status = git("status", "--porcelain") or ""
    dirty = [l for l in status.splitlines() if l.strip()]
    if dirty:
        r.warn(f"{len(dirty)} uncommitted change(s); commit them before tagging", dirty)
    else:
        r.ok("working tree is clean")
    counts = git("rev-list", "--left-right", "--count", "origin/main...HEAD")
    if counts:
        behind, ahead = (int(x) for x in counts.split())
        if behind:
            r.warn(f"HEAD is {behind} commit(s) behind origin/main (as last fetched)")
        else:
            r.ok(f"HEAD is {ahead} commit(s) ahead of origin/main (as last fetched)")
    else:
        r.skip("origin/main is not known")
    if last_tag:
        log = git("log", "--format=%H%x00%s%x00%b%x1e", f"{last_tag}..HEAD") or ""
        commits = [c for c in log.split("\x1e") if c.strip()]
        r.info(f"{len(commits)} commit(s) since {last_tag}")
        empty, coauth, wip = [], [], []
        for c in commits:
            parts = c.strip("\n").split("\x00")
            sha, subject, body = parts[0][:9], parts[1] if len(parts) > 1 else "", parts[2] if len(parts) > 2 else ""
            if not subject.strip():
                empty.append(sha)
            if re.search(r"^co-authored-by:.*(?:claude|anthropic)", body, re.I | re.M):
                coauth.append(f"{sha} {subject[:80]}")
            if re.match(r"(?:wip|fixup!|squash!|tmp|temp)\b", subject, re.I):
                wip.append(f"{sha} {subject[:80]}")
        if empty:
            r.fail("commits without a title", empty)
        if wip:
            r.fail("work-in-progress or fixup commits", wip)
        if coauth:
            r.warn("commits with a Claude Co-Authored-By line", coauth)
        if not (empty or wip or coauth):
            r.ok("commit messages look fine")


def tracked_files():
    out = git("ls-files", "-z", "--cached", "--others", "--exclude-standard") or ""
    files = []
    for f in out.split("\0"):
        if not f or any(f.startswith(d) or f"/{d}" in f for d in SKIP_DIRS):
            continue
        if (ROOT / f).is_file():
            files.append(f)
    return files


def changed_lines(last_tag):
    changed = {}
    if not last_tag:
        return changed
    diff = git("diff", "-U0", "--no-color", "--no-ext-diff", last_tag, "--") or ""
    current = None
    line_no = 0
    for line in diff.splitlines():
        if line.startswith("+++ "):
            current = line[6:] if line.startswith("+++ b/") else None
            continue
        if line.startswith("@@"):
            m = re.search(r"\+(\d+)", line)
            line_no = int(m[1]) if m else 0
            continue
        if current and line.startswith("+") and not line.startswith("+++"):
            changed.setdefault(current, []).append((line_no, line[1:]))
            line_no += 1
    untracked = git("ls-files", "-z", "--others", "--exclude-standard") or ""
    for f in untracked.split("\0"):
        p = ROOT / f
        if f and p.is_file() and p.stat().st_size < BIG_FILE:
            try:
                changed[f] = list(enumerate(p.read_text(encoding="utf-8").splitlines(), 1))
            except UnicodeDecodeError:
                pass
    return changed


def comment_lines(path, text):
    p = Path(path)
    ext = p.suffix.lower()
    out = []
    in_block = False
    for i, raw in enumerate(text.splitlines(), 1):
        s = raw.strip()
        if not s:
            continue
        if ext in SLASH_COMMENTS:
            if in_block:
                if "*/" in s:
                    in_block = False
                continue
            if s.startswith("//") or s.startswith("<!--"):
                out.append((i, s))
            elif s.startswith("/*"):
                out.append((i, s))
                if "*/" not in s:
                    in_block = True
        elif ext in HASH_COMMENTS or p.name in HASH_NAMES:
            if not s.startswith("#"):
                if ext == ".ps1" and s.startswith("<#"):
                    out.append((i, s))
                continue
            if i == 1 and s.startswith("#!"):
                continue
            if re.match(r"#\s*shellcheck\s", s):
                continue
            if ext == ".ps1" and re.match(r"#Requires\b", s, re.I):
                continue
            if ext == ".py" and re.match(r"#\s*-\*-.*coding", s):
                continue
            if s.startswith("#{") or re.match(r"#\$?\{", s):
                continue
            out.append((i, s))
        elif ext in {".html", ".xml", ".nsi", ".nsh"} and s.startswith("<!--"):
            out.append((i, s))
    return out


def check_hygiene(r, last_tag):
    r.start("Code hygiene")
    files = tracked_files()
    comments, conflicts, secrets, secret_names, big, bom = [], [], [], [], [], []
    for f in files:
        p = ROOT / f
        size = p.stat().st_size
        if SECRET_FILES.search(f) and not f.endswith((".pub", ".asc", ".example", ".md")):
            secret_names.append(f)
        ext = p.suffix.lower()
        if ext not in TEXT_TYPES and p.name not in HASH_NAMES:
            continue
        if size > BIG_FILE:
            continue
        try:
            raw = p.read_bytes()
            text = raw.decode("utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        if raw.startswith(b"\xef\xbb\xbf") and ext in SLASH_COMMENTS | HASH_COMMENTS | {".json"}:
            bom.append(f)
        for i, line in enumerate(text.splitlines(), 1):
            if CONFLICT.match(line):
                conflicts.append(f"{f}:{i}")
            for what, rx in SECRETS:
                if rx.search(line):
                    secrets.append(f"{f}:{i} looks like {what}")
        if ext not in {".md", ".json", ".txt", ".ini"}:
            for i, s in comment_lines(f, text):
                comments.append(f"{f}:{i}: {s[:90]}")
    if conflicts:
        r.fail("merge conflict markers", conflicts)
    else:
        r.ok("no merge conflict markers")
    if secrets:
        r.fail("possible secrets in files (values not shown)", secrets)
    else:
        r.ok("no secrets found in text files")
    if secret_names:
        r.fail("files whose names look like secrets", secret_names)
    if comments:
        r.fail(f"{len(comments)} comment line(s); the project allows only shebangs and shellcheck directives", comments)
    else:
        r.ok("no comment lines")
    if bom:
        r.warn("files that start with a UTF-8 byte order mark", bom)
    changed = changed_lines(last_tag)
    found = {"fail": [], "warn": []}
    for f, lines in changed.items():
        if any(f.startswith(d) for d in SKIP_DIRS + CHANGED_LIBRARIES):
            continue
        ext = Path(f).suffix.lower()
        for n, line in lines:
            for what, rx, level, exts in LEFTOVERS:
                if exts is not None and ext not in exts:
                    continue
                if exts is None and ext in {".md", ".json", ".lock", ".xml"}:
                    continue
                if f.endswith(("prerelease-check.py", "release-notes-ai.py")):
                    continue
                if rx.search(line):
                    found[level].append(f"{f}:{n}: {what}: {line.strip()[:80]}")
    if found["fail"]:
        r.fail("debug leftovers added since the last tag", found["fail"])
    if found["warn"]:
        r.warn("lines added since the last tag worth a look", found["warn"])
    if not found["fail"] and not found["warn"] and last_tag:
        r.ok(f"no debug leftovers in lines added since {last_tag}")
    for f in changed:
        p = ROOT / f
        if p.is_file() and p.stat().st_size > BIG_FILE:
            big.append(f"{f} ({p.stat().st_size // 1048576} MB)")
    if big:
        r.warn("large files added or changed since the last tag", big)


def check_keys(r):
    r.start("Signing keys and pinned keys")
    for path in ["src-tauri/update-key.pub", "src-tauri/ffmpeg-list-key.pub"]:
        p = ROOT / path
        if not p.is_file():
            r.fail(f"{path} is missing")
            continue
        try:
            raw = base64.b64decode(p.read_text(encoding="utf-8").strip(), validate=True)
        except ValueError:
            r.fail(f"{path} is not base64")
            continue
        if len(raw) != 32:
            r.fail(f"{path} is {len(raw)} bytes, an Ed25519 public key is 32")
        else:
            r.ok(f"{path} holds an Ed25519 public key")
    asc = ROOT / "src-tauri/keys/yt-dlp.asc"
    if asc.is_file() and "BEGIN PGP PUBLIC KEY BLOCK" in asc.read_text(encoding="utf-8", errors="replace"):
        r.ok("src-tauri/keys/yt-dlp.asc is a public PGP key")
    else:
        r.fail("src-tauri/keys/yt-dlp.asc is missing or not a public PGP key")


def check_extension(r, version):
    r.start("Browser extension")
    try:
        manifest = load_json("extension/manifest.json")
    except (OSError, json.JSONDecodeError) as e:
        r.fail(f"extension/manifest.json: {e}")
        return
    if manifest.get("manifest_version") != 3:
        r.warn(f"manifest_version is {manifest.get('manifest_version')}")
    missing = []
    for key in ("name", "description", "icons"):
        if not manifest.get(key):
            missing.append(key)
    if missing:
        r.fail(f"manifest misses {', '.join(missing)}")
    refs = []
    bg = manifest.get("background", {})
    refs += [bg.get("service_worker")] if bg.get("service_worker") else []
    refs += bg.get("scripts", [])
    for cs in manifest.get("content_scripts", []):
        refs += cs.get("js", []) + cs.get("css", [])
    refs += list((manifest.get("icons") or {}).values())
    action = manifest.get("action") or {}
    if action.get("default_popup"):
        refs.append(action["default_popup"])
    refs += list((action.get("default_icon") or {}).values()) if isinstance(action.get("default_icon"), dict) else []
    if manifest.get("options_page"):
        refs.append(manifest["options_page"])
    if (manifest.get("options_ui") or {}).get("page"):
        refs.append(manifest["options_ui"]["page"])
    gone = sorted({x for x in refs if x and not (ROOT / "extension" / x).is_file()})
    if gone:
        r.fail("the manifest names files that do not exist", gone)
    else:
        r.ok(f"all {len(set(refs))} files named in the manifest exist")
    locales = ROOT / "extension/_locales"
    if locales.is_dir():
        broken = []
        base = None
        for d in sorted(locales.iterdir()):
            f = d / "messages.json"
            try:
                data = json.loads(f.read_text(encoding="utf-8"))
            except (OSError, json.JSONDecodeError) as e:
                broken.append(f"{rel(f)}: {e}")
                continue
            if d.name == manifest.get("default_locale", "en"):
                base = set(data)
        if broken:
            r.fail("extension translations that are not valid JSON", broken)
        elif base is not None:
            short = []
            for d in sorted(locales.iterdir()):
                keys = set(json.loads((d / "messages.json").read_text(encoding="utf-8")))
                if base - keys:
                    short.append(f"{d.name}: {len(base - keys)} missing")
            if short:
                r.warn("extension translations missing messages", short)
            else:
                r.ok(f"{len(list(locales.iterdir()))} extension translations are complete")
    node = shutil.which("node")
    if not node:
        r.skip("node is not installed")
        return
    bad = []
    for js in sorted((ROOT / "extension").glob("*.js")):
        p = run(["node", "--check", str(js)])
        if p.returncode != 0:
            bad.append(f"{rel(js)}: {tail(p.stderr, 3)}")
    if bad:
        r.fail("extension scripts with syntax errors", bad)
    else:
        r.ok("extension scripts parse")


def check_i18n(r):
    r.start("Translations")
    if not shutil.which("node"):
        r.skip("node is not installed")
        return
    p = run(["node", "scripts/i18n-check.mjs"], timeout=300)
    if p.returncode == 0:
        last = tail(p.stdout, 1)
        r.ok(last[0] if last else "translations are complete")
    else:
        r.fail("scripts/i18n-check.mjs failed", tail(p.stdout + p.stderr))
    langs = sorted((ROOT / "lang").glob("*.ini"))
    empty = []
    for f in langs:
        for i, line in enumerate(f.read_text(encoding="utf-8").splitlines(), 1):
            if "=" in line and not line.lstrip().startswith(("[", ";", "#")):
                key, _, value = line.partition("=")
                if key.strip() and not value.strip():
                    empty.append(f"{rel(f)}:{i} {key.strip()[:50]}")
    if empty:
        r.warn("empty translations", empty)
    r.info(f"{len(langs)} language files")


def check_wiring(r):
    r.start("Interface, commands and connections")
    if not shutil.which("node"):
        r.skip("node is not installed")
        return
    for script, args, good in (
        ("command-check.mjs", [], "every call from the interface matches its Rust command"),
        ("type-check.mjs", [], "interface types match what the Rust commands send"),
        ("route-check.mjs", [], "every connection follows the proxy and Tor settings"),
        ("splash-dance.mjs", ["--check"], "the loading screen matches its script"),
        ("quality-check.mjs", [], "no unused files, leftovers or overlong files"),
    ):
        p = run(["node", f"scripts/{script}", *args], timeout=300)
        if p.returncode == 0:
            r.ok(good)
        else:
            r.fail(f"scripts/{script} failed", tail(p.stdout + p.stderr))


def shipped_crates():
    p = run(
        [
            "cargo", "tree", "--manifest-path", "src-tauri/Cargo.toml", "--workspace",
            "-e", "normal,build", "--target", "all", "--prefix", "none", "--format", "{p}",
        ],
        timeout=600,
    )
    if p is None or p.returncode != 0:
        return None
    out = set()
    for line in p.stdout.splitlines():
        m = re.match(r"(\S+) v(\S+)", line.strip())
        if m and m[1] not in WORKSPACE_CRATES:
            out.add((m[1], m[2]))
    return out


def crate_licenses():
    p = run(["cargo", "metadata", "--manifest-path", "src-tauri/Cargo.toml", "--format-version", "1"], timeout=600)
    if p is None or p.returncode != 0:
        return {}
    data = json.loads(p.stdout)
    return {
        (pk["name"], pk["version"]): " ".join(re.sub(r"\s*/\s*", " OR ", pk.get("license") or "see repository").split())
        for pk in data["packages"]
    }


def js_components():
    deps = load_json("frontend/package.json").get("dependencies", {})
    packages = load_json("frontend/package-lock.json").get("packages", {})
    out = {}
    for name in deps:
        info = packages.get(f"node_modules/{name}", {})
        out[name] = (info.get("version", "?"), info.get("license", "see repository"))
    return out


def section_rows(text, title):
    m = re.search(rf"^## {re.escape(title)} \((\d+)\)\n(.*?)(?=^## |\Z)", text, re.M | re.S)
    if not m:
        return None, None, None
    rows = {}
    for row in re.finditer(r"^\|\s*([^|\s]+)\s*\|\s*([0-9][^|\s]*)\s*\|\s*([^|]*?)\s*\|$", m[2], re.M):
        rows[(row[1], row[2])] = row[3]
    return int(m[1]), rows, m


def table(header, rows):
    lines = [header, "| --- | --- | --- |"]
    for (name, ver), lic in rows:
        lines.append(f"| {name} | {ver} | {lic} |")
    return "\n".join(lines) + "\n"


def check_notices(r, fix):
    r.start("Third-party notices")
    path = ROOT / "THIRD-PARTY-NOTICES.md"
    raw = path.read_text(encoding="utf-8")
    crlf = "\r\n" in raw
    text = raw.replace("\r\n", "\n")
    crates = shipped_crates()
    if crates is None:
        crates = {(n, v) for n, v, src in lock_packages(read("src-tauri/Cargo.lock")) if src and n not in WORKSPACE_CRATES}
        r.info("cargo tree is not available; compared with every crate in Cargo.lock")
    count, rows, m = section_rows(text, "Rust components")
    if rows is None:
        r.fail("THIRD-PARTY-NOTICES.md has no '## Rust components (N)' section")
        return
    listed = set(rows)
    missing = sorted(f"{n} {v}" for n, v in crates - listed)
    stale = sorted(f"{n} {v}" for n, v in listed - crates)
    js = js_components()
    js_count, js_rows, js_m = section_rows(text, "JavaScript components in the app")
    js_wrong = []
    if js_rows is not None:
        want = {(n, v) for n, (v, _) in js.items()}
        js_wrong = sorted(f"{n} {v}" for n, v in want ^ set(js_rows))
    problems = bool(missing or stale or count != len(rows) or js_wrong or (js_rows is not None and js_count != len(js_rows)))
    if not problems:
        r.ok(f"all {len(crates)} shipped crates and {len(js)} JavaScript packages are listed with their versions")
        return
    if fix:
        licenses = crate_licenses()
        rust = sorted(((n, v), licenses.get((n, v)) or rows.get((n, v)) or "see repository") for n, v in crates)
        rust.sort(key=lambda x: (x[0][0].lower(), version_key(parse_version(x[0][1]) or (0, 0, 0, ""))))
        body = f"## Rust components ({len(rust)})\n\n" + table("| Crate | Version | License |", rust) + "\n"
        text = text[: m.start()] + body + text[m.end():]
        _, js_rows, js_m = section_rows(text, "JavaScript components in the app")
        if js_m is not None:
            items = sorted(((n, v), lic) for n, (v, lic) in js.items())
            body = f"## JavaScript components in the app ({len(items)})\n\n" + table("| Package | Version | License |", items)
            rest = text[js_m.end():]
            text = text[: js_m.start()] + body + ("\n" + rest if rest.strip() else "")
        out = text.replace("\n", "\r\n") if crlf else text
        path.write_text(out, encoding="utf-8", newline="")
        r.ok(f"THIRD-PARTY-NOTICES.md rewritten: {len(rust)} crates ({len(missing)} added or updated, {len(stale)} removed), {len(js)} JavaScript packages")
        return
    if missing:
        r.fail(f"{len(missing)} shipped crate version(s) are not in THIRD-PARTY-NOTICES.md", missing)
    if stale:
        r.fail(f"{len(stale)} crate version(s) in THIRD-PARTY-NOTICES.md are not shipped any more", stale)
    if count != len(rows):
        r.fail(f"the Rust section says {count} components but lists {len(rows)}")
    if js_wrong:
        r.fail("JavaScript packages differ from frontend/package-lock.json", js_wrong)
    r.info("run with --fix-notices to rewrite both tables from cargo tree, cargo metadata and the lock file")


def patched_crates(path):
    text = path.read_text(encoding="utf-8")
    part = re.search(r"^\[patch\.crates-io\]\n(.*?)(?=^\[|\Z)", text, re.M | re.S)
    return set(re.findall(r"^([\w-]+)\s*=", part.group(1), re.M)) if part else set()


def check_patches(r):
    r.start("Changed libraries")
    app = patched_crates(ROOT / "src-tauri" / "Cargo.toml")
    fuzz = patched_crates(ROOT / "src-tauri" / "fuzz" / "Cargo.toml")
    folders = {p.name for p in (ROOT / "src-tauri" / "patches").iterdir() if (p / "Cargo.toml").is_file()}
    wrong = [f"src-tauri/Cargo.toml: {n}" for n in sorted(app ^ folders)]
    wrong += [f"src-tauri/fuzz/Cargo.toml: {n}" for n in sorted(fuzz ^ folders)]
    if wrong:
        r.fail("a changed library is not used everywhere; the build or the fuzz tests would fail", wrong)
    else:
        r.ok(f"the app and the fuzz tests use the same {len(folders)} changed libraries")


def check_workflows(r):
    r.start("Workflows")
    wf = sorted((ROOT / ".github/workflows").glob("*.y*ml"))
    bad = []
    for f in wf:
        text = f.read_text(encoding="utf-8")
        if "\t" in text:
            bad.append(f"{rel(f)}: contains tab characters")
        for i, line in enumerate(text.splitlines(), 1):
            m = re.search(r"uses:\s*([^@\s]+)@(\S+)", line)
            if m and not m[1].startswith(("./", "docker://")) and m[2] in {"main", "master", "latest"}:
                bad.append(f"{rel(f)}:{i}: {m[1]} is pinned to {m[2]}")
    if bad:
        r.warn("workflow problems", bad)
    else:
        r.ok(f"{len(wf)} workflow files look fine")
    release = ROOT / ".github/workflows/release.yml"
    if not release.is_file():
        r.fail(".github/workflows/release.yml is missing")
    tool = shutil.which("actionlint")
    if tool:
        p = run(["actionlint", "-no-color"], timeout=300)
        if p.returncode == 0:
            r.ok("actionlint finds no problems")
        else:
            r.fail("actionlint", tail(p.stdout + p.stderr, 40))
    elif shutil.which("docker"):
        p = run(["docker", "run", "--rm", "-v", f"{ROOT}:/repo", "-w", "/repo", "rhysd/actionlint:1.7.12", "-no-color"], timeout=600)
        if p.returncode == 0:
            r.ok("actionlint (docker) finds no problems")
        else:
            out = p.stdout + p.stderr
            if p.returncode == 125 or any(x in out for x in ("Unable to find image", "error from registry", "Too Many Requests", "toomanyrequests", "failed to resolve reference")):
                r.warn("actionlint (docker) could not start: the image could not be pulled", tail(out, 5))
            else:
                r.fail("actionlint (docker)", tail(out, 40))
    else:
        r.skip("actionlint and docker are not installed; CI runs actionlint")


STEPS = [
    ("cargo fmt --check", ["cargo", "fmt", "--manifest-path", "src-tauri/Cargo.toml", "--all", "--check"], 600, None),
    ("Cargo.lock is up to date", ["cargo", "metadata", "--manifest-path", "src-tauri/Cargo.toml", "--locked", "--format-version", "1", "--no-deps"], 600, None),
    ("cargo clippy -D warnings", ["cargo", "clippy", "--manifest-path", "src-tauri/Cargo.toml", "--workspace", "--all-targets", "--", "-D", "warnings"], 3600, None),
    ("http helper builds", ["cargo", "build", "--manifest-path", "src-tauri/Cargo.toml", "-p", "multron-http-helper"], 3600, None),
    ("cargo test", ["cargo", "test", "--manifest-path", "src-tauri/Cargo.toml"], 5400, None),
    ("cargo deny", ["cargo", "deny", "--manifest-path", "src-tauri/Cargo.toml", "check"], 1200, "cargo-deny"),
    ("svelte-check", ["npm", "--prefix", "frontend", "run", "check", "--", "--fail-on-warnings"], 1200, None),
    ("npm audit (frontend)", ["npm", "audit", "--prefix", "frontend", "--audit-level=high"], 600, None),
    ("npm audit (root)", ["npm", "audit", "--audit-level=high"], 600, None),
    ("frontend build", ["npm", "--prefix", "frontend", "run", "build"], 1800, None),
    ("extension builds", ["node", "scripts/extension-builds.mjs"], 600, None),
    ("extension package", ["node", "scripts/package-extension.mjs"], 600, None),
    ("web-ext lint (Firefox)", ["npx", "--yes", "web-ext@8", "lint", "--source-dir", "extension-build/firefox", "--self-hosted"], 1200, None),
    ("shellcheck", ["shellcheck", "-s", "sh", "scripts/linux-package-check.sh", "scripts/macos-package-check.sh", "scripts/docker-package-tests.sh"], 300, "shellcheck"),
]


def check_full(r, skip_tests):
    r.start("Builds, lints and tests (--full)")
    for name, args, timeout, needs in STEPS:
        if skip_tests and name == "cargo test":
            r.skip("cargo test (--skip-tests)")
            continue
        tool = needs or args[0]
        if not shutil.which(tool):
            r.skip(f"{name}: {tool} is not installed")
            continue
        started = time.monotonic()
        print(f"         running {name} ...", flush=True)
        p = run(args, timeout=timeout)
        secs = time.monotonic() - started
        out = (p.stdout or "") + (p.stderr or "")
        if p.returncode == 0:
            summary = ""
            if name == "cargo test":
                passed = sum(int(x) for x in re.findall(r"test result: ok\. (\d+) passed", out))
                summary = f", {passed} tests passed"
            if name.startswith("web-ext"):
                w = re.search(r"warnings\s+(\d+)", out)
                summary = f", {w[1]} warning(s)" if w else ""
            r.ok(f"{name} ({secs:.0f} s{summary})")
        else:
            failures = re.findall(r"^test (\S+) \.\.\. FAILED", out, re.M)
            r.fail(f"{name} (exit {p.returncode}, {secs:.0f} s)", failures or tail(out, 30))
    py = ROOT / "scripts/install-appimage.py"
    if py.is_file():
        try:
            compile(py.read_text(encoding="utf-8"), str(py), "exec")
            r.ok("scripts/install-appimage.py compiles")
        except SyntaxError as e:
            r.fail(f"scripts/install-appimage.py: {e}")
    shell = shutil.which("pwsh") or shutil.which("powershell")
    ps1 = ROOT / "scripts/windows-package-check.ps1"
    if shell and ps1.is_file():
        quoted = str(ps1).replace("'", "''")
        script = (
            f"$e=$null;[System.Management.Automation.Language.Parser]::ParseFile('{quoted}',[ref]$null,[ref]$e)|Out-Null;"
            "if($e){$e|%{Write-Output \"$($_.Extent.StartLineNumber): $($_.Message)\"};exit 1}"
        )
        p = subprocess.run([shell, "-NoProfile", "-NonInteractive", "-Command", script], capture_output=True, text=True)
        if p.returncode == 0:
            r.ok("scripts/windows-package-check.ps1 parses")
        else:
            r.fail("scripts/windows-package-check.ps1", tail(p.stdout + p.stderr))
    else:
        r.skip("PowerShell is not installed; CI parses windows-package-check.ps1")


def http_json(url):
    req = urllib.request.Request(url, headers={"Accept": "application/vnd.github+json", "User-Agent": "multron-prerelease-check"})
    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    if token:
        req.add_header("Authorization", f"Bearer {token}")
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read().decode("utf-8"))


def check_online(r, version):
    r.start("GitHub (--online)")
    tag = f"v{version}"
    remote = git("ls-remote", "--tags", "origin", f"refs/tags/{tag}")
    if remote is None:
        r.skip("could not reach origin")
    elif remote.strip():
        r.fail(f"origin already has the tag {tag}")
    else:
        r.ok(f"origin has no tag {tag}")
    head = git("ls-remote", "origin", "refs/heads/main")
    if head and head.split():
        sha = head.split()[0]
        if git("cat-file", "-e", f"{sha}^{{commit}}") is None:
            r.warn(f"origin/main is at {sha[:9]}, which you do not have; pull first")
        elif subprocess.run(["git", "merge-base", "--is-ancestor", sha, "HEAD"], cwd=ROOT).returncode != 0:
            r.fail(f"HEAD does not contain origin/main ({sha[:9]}); pushing would be refused")
        else:
            r.ok(f"HEAD contains origin/main ({sha[:9]})")
        try:
            runs = http_json(f"https://api.github.com/repos/{REPO}/actions/runs?head_sha={sha}&per_page=50")
            states = {}
            for run_info in runs.get("workflow_runs", []):
                states.setdefault(
                    run_info["name"],
                    (run_info["status"], run_info["conclusion"], run_info["event"], run_info["created_at"][:16].replace("T", " "), run_info["html_url"]),
                )
            bad = {n: v for n, v in states.items() if v[0] == "completed" and v[1] not in ("success", "skipped", "neutral")}
            failed = [f"{n}: {v[1]} ({v[2]}, {v[3]}) {v[4]}" for n, v in bad.items() if v[2] in ("push", "pull_request")]
            other = [f"{n}: {v[1]} ({v[2]}, {v[3]}) {v[4]}" for n, v in bad.items() if v[2] not in ("push", "pull_request")]
            pending = [n for n, v in states.items() if v[0] != "completed"]
            if failed:
                r.fail(f"workflows started by the push failed on origin/main ({sha[:9]})", failed)
            if other:
                r.warn("the latest scheduled or follow-up runs of these workflows failed; check whether this release fixes them", other)
            if pending:
                r.info("workflows still running on origin/main", pending)
            if states and not bad:
                r.ok(f"{len(states) - len(pending)} workflow(s) passed on origin/main")
            elif states and not failed:
                r.ok("every workflow started by the push passed")
            if not states:
                r.info("no workflow runs found for origin/main")
        except (urllib.error.URLError, TimeoutError, json.JSONDecodeError, KeyError) as e:
            r.skip(f"GitHub Actions status: {e}")
    try:
        latest = http_json(f"https://api.github.com/repos/{REPO}/releases/latest")
        name = latest.get("tag_name", "")
        p = parse_version(name)
        if p and version_key(parse_version(version)) <= version_key(p):
            r.fail(f"the latest published release is {name}, not older than {version}")
        else:
            r.ok(f"the latest published release is {name}")
    except (urllib.error.URLError, TimeoutError, json.JSONDecodeError) as e:
        r.skip(f"latest release: {e}")
    try:
        issues = http_json(f"https://api.github.com/repos/{REPO}/issues?state=open&labels=bug&per_page=50")
        bugs = [f"#{i['number']} {i['title'][:80]}" for i in issues if "pull_request" not in i]
        if bugs:
            r.warn(f"{len(bugs)} open bug issue(s)", bugs)
        else:
            r.ok("no open issues labelled bug")
    except (urllib.error.URLError, TimeoutError, json.JSONDecodeError) as e:
        r.skip(f"open issues: {e}")


def main():
    ap = argparse.ArgumentParser(description="Checks that everything is ready before a Multron Download Manager release is tagged.")
    ap.add_argument("--full", action="store_true", help="also run formatting, clippy, tests, cargo deny, svelte-check, npm audit, builds and lints")
    ap.add_argument("--skip-tests", action="store_true", help="with --full, leave out cargo test")
    ap.add_argument("--online", action="store_true", help="also ask GitHub about the tag, origin/main, its workflow runs, the latest release and open bugs")
    ap.add_argument("--fix-notices", action="store_true", help="rewrite the Rust and JavaScript tables of THIRD-PARTY-NOTICES.md")
    ap.add_argument("--ci", action="store_true", help="for GitHub Actions: an already released version is fine, failures become annotations, the branch and the release date are only reported")
    ap.add_argument("--warn-only", action="store_true", help="report failures as warnings and never stop a CI run (for pushes and pull requests between releases)")
    ap.add_argument("--strict", action="store_true", help="fail on warnings too")
    ap.add_argument("--verbose", action="store_true", help="show every detail line")
    args = ap.parse_args()
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    r = Report(args.verbose, args.ci, args.warn_only)
    print(f"Multron Download Manager pre-release check in {ROOT}")
    version = check_versions(r)
    if version is None:
        print("\nThe version could not be read; stopping.")
        return 1
    last_tag = check_tags(r, version)
    check_release_notes(r, version)
    check_metainfo(r, version)
    check_pad(r, version)
    check_saved_data(r, version)
    check_flathub(r, version, last_tag)
    check_git(r, last_tag)
    check_hygiene(r, last_tag)
    check_keys(r)
    check_extension(r, version)
    check_i18n(r)
    check_wiring(r)
    check_notices(r, args.fix_notices)
    check_patches(r)
    check_workflows(r)
    if args.full:
        check_full(r, args.skip_tests)
    if args.online:
        check_online(r, version)
    c = r.counts
    print()
    print(f"Version {version}: {c['ok']} ok, {c['warn']} warning(s), {c['fail']} failure(s), {c['skip']} skipped")
    if not args.full:
        print("Run with --full for builds, lints and tests, and --online for GitHub checks.")
    if c["fail"] or (args.strict and c["warn"]):
        print(r.paint("NOT READY", "31;1"))
        return 1
    print(r.paint("READY" if not c["warn"] else "READY, but read the warnings", "32;1"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
