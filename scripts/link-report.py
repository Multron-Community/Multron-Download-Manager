#!/usr/bin/env python3
import json
import os
import sys
from pathlib import Path

GONE = {404, 410}


def escape(text):
    return str(text).replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def prop(text):
    return escape(text).replace(":", "%3A").replace(",", "%2C")


def shown(url):
    if not url.startswith("file://"):
        return url
    path = url[len("file://"):]
    base = os.getcwd().replace("\\", "/").rstrip("/") + "/"
    return path[len(base):] if path.startswith(base) else path


def level(url, status):
    if url.startswith("file://"):
        return "error"
    if status.get("code") in GONE:
        return "error"
    return "warning"


def findings(data):
    out = []
    for key in ("error_map", "timeout_map"):
        for source, items in (data.get(key) or {}).items():
            for item in items:
                url = item.get("url", "")
                status = item.get("status") or {}
                text = status.get("text") or status.get("details") or ("Timed out" if key == "timeout_map" else "Failed")
                span = item.get("span") or {}
                out.append({
                    "level": "warning" if key == "timeout_map" else level(url, status),
                    "source": source,
                    "line": span.get("line"),
                    "column": span.get("column"),
                    "url": shown(url),
                    "text": text,
                })
    return out


def annotate(f):
    where = [f"file={prop(f['source'])}"]
    if f["line"]:
        where.append(f"line={f['line']}")
    if f["column"]:
        where.append(f"col={f['column']}")
    if f["level"] == "error":
        where.append("title=Broken link")
        message = f"{f['url']} is broken: {f['text']}"
    else:
        where.append("title=Site not reachable")
        message = f"{f['url']} could not be reached from GitHub's servers ({f['text']}). It is not counted as broken; check it by hand if this repeats."
    print(f"::{f['level']} {','.join(where)}::{escape(message)}")


def summary(data, found):
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if not path:
        return
    errors = [f for f in found if f["level"] == "error"]
    warnings = [f for f in found if f["level"] == "warning"]
    lines = [
        "## Links in the documentation",
        "",
        f"{data.get('total', 0)} links checked: {len(errors)} broken, {len(warnings)} not reachable from GitHub's servers.",
        "",
    ]
    if found:
        lines += ["| | File | Line | Link | Reason |", "|---|---|---|---|---|"]
        for f in errors + warnings:
            mark = "❌ broken" if f["level"] == "error" else "⚠️ not reachable"
            cell = lambda v: str(v).replace("|", "\\|")
            lines.append(f"| {mark} | {cell(f['source'])} | {f['line'] or ''} | {cell(f['url'])} | {cell(f['text'])} |")
    with open(path, "a", encoding="utf-8") as out:
        out.write("\n".join(lines) + "\n")


def main():
    if len(sys.argv) != 2:
        print("usage: python scripts/link-report.py <lychee JSON report>")
        return 2
    report = Path(sys.argv[1])
    if not report.is_file():
        print(f"::error::{report} was not written, so the link check did not run")
        return 1
    data = json.loads(report.read_text(encoding="utf-8"))
    if not data.get("total"):
        print("::error::The link check found no links at all")
        return 1
    found = findings(data)
    for f in found:
        annotate(f)
    summary(data, found)
    errors = sum(1 for f in found if f["level"] == "error")
    warnings = len(found) - errors
    print(f"{data.get('total', 0)} links checked: {errors} broken, {warnings} not reachable from here")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
