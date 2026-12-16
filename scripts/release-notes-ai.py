#!/usr/bin/env python3
import argparse
import datetime
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

def find_root():
    here = Path(__file__).resolve().parent.parent
    for c in [os.environ.get("MULTRON_REPO"), here, Path.cwd(), *Path.cwd().parents, Path.home() / "Documents" / "GitHub" / "Multron-Download-Manager"]:
        if c and (Path(c) / "src-tauri" / "tauri.conf.json").is_file():
            return Path(c).resolve()
    sys.exit("run this inside the Multron Download Manager repository or set MULTRON_REPO to its folder")


ROOT = find_root()
SET_RELEASE = 'python "' + str(Path(__file__).resolve().parent / "set-release.py") + '"'
SKIP = (
    "THIRD-PARTY-NOTICES.md",
    "package-lock.json",
    "Cargo.lock",
    "lang/",
    "release-notes/",
    "frontend/dist/",
    "extension-build/",
    "src-tauri/gen/",
    "src-tauri/icons/",
    ".png",
    ".ico",
    ".svg",
    ".jpg",
    ".webp",
)
RULES = """You write the release notes of Multron Download Manager, a download manager for Windows, macOS and Linux.
Write in plain, clear English for users, not developers. Follow the style of the earlier release notes below exactly:
- First line: "## Multron Download Manager v{version}"
- Then one summary paragraph of one or two sentences that names the most important changes.
- Then "### Changes" and a list. Each item starts with a bold lead sentence ending with a period, for example "- **Downloads from links that work only once, such as Katfile.**", followed by what was wrong before, what happens now, and any setting that controls it.
- Describe what the user sees and does. Name settings, buttons and messages exactly as the app shows them. Do not name functions, files or code unless a developer-facing item needs it.
- Put user-visible fixes and features first, then updated libraries, then changes to checks, tests and workflows.
- Do not invent anything that is not in the changes below. Leave out changes that only move code around.
- Do not write a closing line, a sign-off, headings other than the two above, emojis or marketing words.
- Answer with the Markdown of the release notes only, no code fences and no explanation."""
UPDATE = """The release notes below already exist for this version. Keep every item that is still true, correct items that the changes contradict, and add items for changes that are not covered yet. Keep the wording of items that need no change."""


def git(*args):
    p = subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return p.stdout if p.returncode == 0 else ""


def version():
    return json.loads((ROOT / "src-tauri/tauri.conf.json").read_text(encoding="utf-8"))["version"]


def last_tag(current):
    out = git("tag", "--list", "v*", "--sort=-v:refname")
    for t in out.split():
        if t != f"v{current}":
            return t
    return None


def skipped(path):
    return any(s in path if s.endswith("/") else path.endswith(s) or path.startswith(s) for s in SKIP)


def changes(base, budget):
    parts = []
    log = git("log", "--no-merges", "--format=- %s%n%b", f"{base}..HEAD") if base else ""
    log = re.sub(r"\n(?:Co-authored-by|Signed-off-by):.*", "", log, flags=re.I)
    if log.strip():
        parts.append("## Commits since " + base + "\n" + log.strip())
    stat = git("diff", "--stat=160", base, "--") if base else ""
    untracked = [f for f in git("ls-files", "--others", "--exclude-standard").splitlines() if f and not skipped(f)]
    if stat.strip():
        parts.append("## Changed files (committed and not yet committed)\n" + stat.strip())
    if untracked:
        parts.append("## New files not yet committed\n" + "\n".join(untracked))
    files = [f for f in git("diff", "--name-only", base, "--").splitlines() if f and not skipped(f)] if base else []
    diffs = []
    used = sum(len(p) for p in parts)
    order = sorted(files, key=lambda f: (0 if f.startswith(("src-tauri/src/", "frontend/src/", "extension/")) else 1, f))
    for f in order + untracked:
        if f in untracked:
            try:
                body = (ROOT / f).read_text(encoding="utf-8")
            except (OSError, UnicodeDecodeError):
                continue
            chunk = f"### new file {f}\n{body[:20000]}"
        else:
            chunk = git("diff", "-U2", "--no-color", base, "--", f)
        if not chunk.strip():
            continue
        if used + len(chunk) > budget:
            diffs.append(f"### {f}: diff left out (too long for the prompt)")
            continue
        diffs.append(chunk)
        used += len(chunk)
    if diffs:
        parts.append("## Diffs\n" + "\n".join(diffs))
    return "\n\n".join(parts), files + untracked


def examples(current, count):
    found = []
    for p in sorted((ROOT / "release-notes").glob("v*.md"), key=lambda p: [int(x) if x.isdigit() else 0 for x in re.split(r"[.-]", p.stem[1:])], reverse=True):
        if p.stem == f"v{current}":
            continue
        found.append(p.read_text(encoding="utf-8").strip())
        if len(found) >= count:
            break
    return found


def build_prompt(current, base, budget, existing):
    body, files = changes(base, budget)
    sample = "\n\n---\n\n".join(examples(current, 2))
    prompt = [RULES.format(version=current), "# Earlier release notes (style only)\n\n" + sample]
    if existing:
        prompt.append(UPDATE + "\n\n# Current notes for v" + current + "\n\n" + existing)
    prompt.append(f"# Changes for v{current} since {base or 'the start'}\n\n" + body)
    prompt.append(f"Now write the complete release notes for v{current}.")
    return "\n\n".join(prompt), files


def engine_command(engine, model):
    if engine == "copilot":
        exe = shutil.which("copilot")
        local = Path(os.environ.get("LOCALAPPDATA", "")) / "GitHubCopilotCLI" / "copilot.exe"
        if not exe and local.is_file():
            exe = str(local)
        if not exe:
            raise SystemExit("copilot is not installed: npm install -g @github/copilot (Node 22+), then copilot login")
        cmd = [exe, "-s", "--no-ask-user", "--deny-tool=write", "--deny-tool=shell", "--deny-tool=url", "--no-auto-update"]
        if model:
            cmd.append(f"--model={model}")
        return cmd, True
    exe = shutil.which("opencode")
    if not exe:
        raise SystemExit("opencode is not installed: see https://opencode.ai/docs/")
    cmd = [exe, "run"]
    if model:
        cmd += ["--model", model]
    return cmd, False


def ask(engine, model, prompt, timeout):
    cmd, stdin = engine_command(engine, model)
    if stdin:
        p = subprocess.run(cmd, input=prompt, cwd=tempfile.gettempdir(), capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout)
    else:
        if len(prompt) > 30000 and os.name == "nt":
            raise SystemExit("the prompt is too long for a Windows command line; use --engine copilot or a smaller --budget")
        p = subprocess.run(cmd + [prompt], cwd=tempfile.gettempdir(), capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout)
    if p.returncode != 0:
        raise SystemExit(f"{engine} failed (exit {p.returncode}):\n{(p.stderr or p.stdout)[-3000:]}")
    return p.stdout


def clean(answer, current):
    text = answer.replace("\r\n", "\n").strip()
    fence = re.search(r"```(?:markdown|md)?\n(.*?)```", text, re.S)
    if fence:
        text = fence[1].strip()
    start = text.find(f"## Multron Download Manager v{current}")
    if start < 0:
        raise SystemExit(f"the answer does not start with '## Multron Download Manager v{current}':\n{text[:1500]}")
    text = text[start:].strip()
    problems = []
    if "### Changes" not in text:
        problems.append("no '### Changes' section")
    if not re.search(r"^- \*\*", text, re.M):
        problems.append("no list items with a bold lead")
    if re.search(r"\b(?:TODO|TBD|lorem ipsum)\b", text, re.I):
        problems.append("placeholders left in")
    return text + "\n", problems


def main():
    ap = argparse.ArgumentParser(description="Writes or updates release-notes/v<version>.md from the changes since the last tag with GitHub Copilot CLI or opencode.")
    ap.add_argument("--engine", choices=["copilot", "opencode"], default=os.environ.get("MULTRON_NOTES_ENGINE", "copilot"))
    ap.add_argument("--model", default=os.environ.get("MULTRON_NOTES_MODEL"), help="model name for the engine (default: the engine's own default)")
    ap.add_argument("--since", help="tag or commit to compare with (default: the latest tag before this version)")
    ap.add_argument("--budget", type=int, default=150000, help="most characters of changes to send (default 150000)")
    ap.add_argument("--fresh", action="store_true", help="write the notes from scratch even when the file exists")
    ap.add_argument("--stdout", action="store_true", help="print the notes instead of writing the file")
    ap.add_argument("--prompt-only", action="store_true", help="write the prompt to a file and stop, without calling the engine")
    ap.add_argument("--timeout", type=int, default=900)
    args = ap.parse_args()
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    current = version()
    base = args.since or last_tag(current)
    path = ROOT / "release-notes" / f"v{current}.md"
    existing = None if args.fresh or not path.is_file() else path.read_text(encoding="utf-8").strip()
    prompt, files = build_prompt(current, base, args.budget, existing)
    print(f"v{current}: {len(files)} changed file(s) since {base}, prompt {len(prompt):,} characters, {'updating' if existing else 'writing'} {path.relative_to(ROOT).as_posix()}")
    if args.prompt_only:
        out = Path(tempfile.gettempdir()) / f"multron-notes-prompt-v{current}.md"
        out.write_text(prompt, encoding="utf-8")
        print(f"prompt written to {out}")
        return 0
    answer = ask(args.engine, args.model, prompt, args.timeout)
    text, problems = clean(answer, current)
    for p in problems:
        print(f"WARN {p}")
    if args.stdout:
        print(text)
        return 0
    if path.is_file():
        stamp = datetime.datetime.now().strftime("%Y%m%d-%H%M%S")
        backup = Path(tempfile.gettempdir()) / f"multron-notes-v{current}-{stamp}.md"
        shutil.copyfile(path, backup)
        print(f"previous notes saved to {backup}")
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    items = len(re.findall(r"^- ", text, re.M))
    print(f"wrote {path.relative_to(ROOT).as_posix()} ({items} item(s)); read it, then run {SET_RELEASE} --sync-metainfo to copy its summary into the metainfo files")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
