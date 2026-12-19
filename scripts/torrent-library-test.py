#!/usr/bin/env python3
import argparse
import hashlib
import io
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PATCHES = ROOT / "src-tauri" / "patches"
LIBRARIES = {
    "librqbit": ("9.1.0", "4e35a06e481e854f69141928d067406397b3ad7a47bfdc095bc31325f44f5d13"),
    "librqbit-dualstack-sockets": ("0.7.0", "f7189f1ff66ca75055137a38b062ba7df9691d071b7172e5090997c62eb4b4de"),
}
DEV_DEPENDENCIES = 'pollster = "1"\ntokio-test = "0.4"\ntracing-subscriber = { version = "0.3", features = ["env-filter"] }\n'
USE_THE_OTHER = '\n[patch.crates-io]\nlibrqbit-dualstack-sockets = { path = "../librqbit-dualstack-sockets" }\n'


def original(name):
    version, sha256 = LIBRARIES[name]
    url = f"https://static.crates.io/crates/{name}/{name}-{version}.crate"
    for attempt in range(1, 4):
        try:
            request = urllib.request.Request(url, headers={"User-Agent": "torrent-library-test"})
            with urllib.request.urlopen(request, timeout=60) as answer:
                data = answer.read()
            break
        except OSError as e:
            if attempt == 3:
                raise SystemExit(f"could not download {url}: {e}")
            time.sleep(attempt * 10)
    found = hashlib.sha256(data).hexdigest()
    if found != sha256:
        raise SystemExit(f"{url} has SHA-256 {found}, expected {sha256}")
    return tarfile.open(fileobj=io.BytesIO(data), mode="r:gz")


def prepare(work):
    for name, (version, _) in LIBRARIES.items():
        shutil.rmtree(work / name, ignore_errors=True)
        shutil.copytree(PATCHES / name, work / name)
        manifest = (work / name / "Cargo.toml").read_text(encoding="utf-8")
        if f'version = "{version}"' not in manifest:
            raise SystemExit(f"src-tauri/patches/{name} is no longer version {version}; update LIBRARIES in this script")
    library = work / "librqbit"
    prefix = f"librqbit-{LIBRARIES['librqbit'][0]}/"
    with original("librqbit") as archive:
        for member in archive.getmembers():
            path = member.name.removeprefix(prefix)
            if member.isfile() and path.startswith(("src/tests/", "resources/")) and ".." not in path:
                target = library / path
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(archive.extractfile(member).read())
    manifest = library / "Cargo.toml"
    text = manifest.read_text(encoding="utf-8")
    manifest.write_text(text.replace("[dev-dependencies]\n", "[dev-dependencies]\n" + DEV_DEPENDENCIES, 1) + USE_THE_OTHER, encoding="utf-8")
    with open(library / "src" / "lib.rs", "a", encoding="utf-8") as f:
        f.write("\n#[cfg(test)]\nmod tests;\n")
    for name in LIBRARIES:
        shutil.copy(ROOT / "src-tauri" / "Cargo.lock", work / name / "Cargo.lock")


def run(work, name, extra, least, attempts=2):
    env = {**os.environ, "CARGO_TARGET_DIR": str(work / "target")}
    print(f"== {name}", flush=True)
    for attempt in range(1, attempts + 1):
        done = subprocess.run(["cargo", "test", "--lib", *extra], cwd=work / name, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                              encoding="utf-8", errors="replace", timeout=1200)
        result = re.search(r"test result: (\w+)\. (\d+) passed; (\d+) failed", done.stdout)
        passed = int(result[2]) if result else 0
        if done.returncode == 0 and passed >= least:
            print(result[0], flush=True)
            return True
        print(done.stdout[-12000:])
        print(f"{name}: {passed} passed, at least {least} expected (attempt {attempt} of {attempts})", flush=True)
    return False


def main():
    ap = argparse.ArgumentParser(description="Runs the tests of the two changed torrent libraries in src-tauri/patches, together with the original "
                                 "librqbit tests from crates.io, which start real torrents on this computer.")
    ap.add_argument("--work", metavar="DIR", help="folder to copy and build in, kept for the next run (default: a temporary one)")
    args = ap.parse_args()
    work = Path(args.work).resolve() if args.work else Path(tempfile.mkdtemp(prefix="torrent-library-"))
    work.mkdir(parents=True, exist_ok=True)
    try:
        prepare(work)
        good = [run(work, "librqbit-dualstack-sockets", [], 1), run(work, "librqbit", ["--features", "rust-tls"], 50)]
    finally:
        if not args.work:
            shutil.rmtree(work, ignore_errors=True)
    if not all(good):
        sys.exit(1)
    print("Torrent library test passed")


if __name__ == "__main__":
    main()
