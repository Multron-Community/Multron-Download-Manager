#!/usr/bin/env python3
import argparse
import glob
import hashlib
import json
import os
import platform
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request

REPO = "Multron-Community/Multron-Download-Manager"
NAME = "multron-download-manager"
TITLE = "Multron Download Manager"
APPIMAGE = "Multron-Download-Manager.AppImage"
MIN_GLIBC = (2, 35)
ARCHES = {"x86_64": "amd64", "amd64": "amd64", "aarch64": "aarch64", "arm64": "aarch64"}

LIBRARY_PACKAGES = {
    "libGL.so.1": {"apt": "libgl1", "dnf": "libglvnd-glx", "zypper": "libglvnd", "pacman": "libglvnd"},
    "libEGL.so.1": {"apt": "libegl1", "dnf": "libglvnd-egl", "zypper": "libglvnd", "pacman": "libglvnd"},
    "libgbm.so.1": {"apt": "libgbm1", "dnf": "mesa-libgbm", "zypper": "libgbm1", "pacman": "mesa"},
    "libgtk-3.so.0": {"apt": "libgtk-3-0", "dnf": "gtk3", "zypper": "libgtk-3-0", "pacman": "gtk3"},
    "libgdk-3.so.0": {"apt": "libgtk-3-0", "dnf": "gtk3", "zypper": "libgtk-3-0", "pacman": "gtk3"},
    "libfontconfig.so.1": {"apt": "libfontconfig1", "dnf": "fontconfig", "zypper": "libfontconfig1", "pacman": "fontconfig"},
    "libfreetype.so.6": {"apt": "libfreetype6", "dnf": "freetype", "zypper": "libfreetype6", "pacman": "freetype2"},
    "libharfbuzz.so.0": {"apt": "libharfbuzz0b", "dnf": "harfbuzz", "zypper": "libharfbuzz0", "pacman": "harfbuzz"},
    "libfribidi.so.0": {"apt": "libfribidi0", "dnf": "fribidi", "zypper": "libfribidi0", "pacman": "fribidi"},
    "libX11.so.6": {"apt": "libx11-6", "dnf": "libX11", "zypper": "libX11-6", "pacman": "libx11"},
    "libwayland-client.so.0": {"apt": "libwayland-client0", "dnf": "libwayland-client", "zypper": "libwayland-client0", "pacman": "wayland"},
    "libdrm.so.2": {"apt": "libdrm2", "dnf": "libdrm", "zypper": "libdrm2", "pacman": "libdrm"},
    "libexpat.so.1": {"apt": "libexpat1", "dnf": "expat", "zypper": "libexpat1", "pacman": "expat"},
}
for _lib, _names in {
    "libX11-xcb.so.1": ("libx11-xcb1", "libX11-xcb", "libX11-xcb1", "libx11"),
    "libxcb.so.1": ("libxcb1", "libxcb", "libxcb1", "libxcb"),
    "libxkbcommon.so.0": ("libxkbcommon0", "libxkbcommon", "libxkbcommon0", "libxkbcommon"),
    "libwayland-egl.so.1": ("libwayland-egl1", "libwayland-egl", "libwayland-egl1", "wayland"),
    "libwayland-cursor.so.0": ("libwayland-cursor0", "libwayland-cursor", "libwayland-cursor0", "wayland"),
    "libcom_err.so.2": ("libcom-err2", "libcom_err", "libcom_err2", "e2fsprogs"),
    "libXext.so.6": ("libxext6", "libXext", "libXext6", "libxext"),
    "libXrender.so.1": ("libxrender1", "libXrender", "libXrender1", "libxrender"),
    "libXi.so.6": ("libxi6", "libXi", "libXi6", "libxi"),
    "libXrandr.so.2": ("libxrandr2", "libXrandr", "libXrandr2", "libxrandr"),
    "libXcursor.so.1": ("libxcursor1", "libXcursor", "libXcursor1", "libxcursor"),
    "libXinerama.so.1": ("libxinerama1", "libXinerama", "libXinerama1", "libxinerama"),
    "libXcomposite.so.1": ("libxcomposite1", "libXcomposite", "libXcomposite1", "libxcomposite"),
    "libXdamage.so.1": ("libxdamage1", "libXdamage", "libXdamage1", "libxdamage"),
    "libXfixes.so.3": ("libxfixes3", "libXfixes", "libXfixes3", "libxfixes"),
    "libepoxy.so.0": ("libepoxy0", "libepoxy", "libepoxy0", "libepoxy"),
}.items():
    LIBRARY_PACKAGES[_lib] = dict(zip(("apt", "dnf", "zypper", "pacman"), _names))
GTK_RUNTIME = "the GTK image loaders and MIME database"
RUNTIME_PACKAGES = {
    "apt": ["libgtk-3-0", "shared-mime-info", "librsvg2-common"],
    "dnf": ["gtk3", "shared-mime-info", "librsvg2"],
    "zypper": ["libgtk-3-0", "shared-mime-info", "gdk-pixbuf-loader-rsvg"],
    "pacman": ["gtk3", "shared-mime-info", "librsvg"],
    "emerge": ["x11-libs/gtk+:3", "x11-misc/shared-mime-info", "gnome-base/librsvg"],
}
FUSE_PACKAGES = {"apt": "fuse3", "dnf": "fuse3", "zypper": "fuse3", "pacman": "fuse3", "emerge": "sys-fs/fuse:3"}

def say(message=""):
    print(message, flush=True)

def fail(message):
    print("Error: " + message, file=sys.stderr, flush=True)
    sys.exit(1)

def home():
    return os.path.expanduser("~")

def xdg_data_home():
    return os.environ.get("XDG_DATA_HOME") or os.path.join(home(), ".local", "share")

def layout(system):
    if system:
        return {
            "dir": "/opt/" + NAME,
            "bin": "/usr/local/bin",
            "share": "/usr/local/share",
            "record": "/opt/%s/install.json" % NAME,
        }
    return {
        "dir": os.path.join(home(), "Applications"),
        "bin": os.path.join(home(), ".local", "bin"),
        "share": xdg_data_home(),
        "record": os.path.join(xdg_data_home(), NAME + "-appimage.json"),
    }

def package_manager():
    for tool in ("apt-get", "dnf", "zypper", "pacman", "emerge"):
        if shutil.which(tool):
            return "apt" if tool == "apt-get" else tool
    return None

def install_command(manager, packages):
    commands = {
        "apt": ["apt-get", "install", "-y"],
        "dnf": ["dnf", "install", "-y"],
        "zypper": ["zypper", "--non-interactive", "install"],
        "pacman": ["pacman", "-S", "--needed", "--noconfirm"],
        "emerge": ["emerge", "--noreplace"],
    }
    command = commands[manager] + sorted(set(packages))
    if os.geteuid() != 0:
        if not shutil.which("sudo"):
            return None
        command = ["sudo"] + command
    return command

def check_system():
    machine = platform.machine().lower()
    if not sys.platform.startswith("linux"):
        fail("this installer is for Linux. Windows and macOS have their own installers on the release page.")
    arch = ARCHES.get(machine)
    if not arch:
        fail("there is no AppImage for %s processors, only for x86_64 and arm64." % machine)
    try:
        libc = os.confstr("CS_GNU_LIBC_VERSION") or ""
    except (ValueError, OSError):
        libc = ""
    match = re.match(r"glibc (\d+)\.(\d+)", libc)
    if not match:
        fail("this system does not use glibc (musl systems such as Alpine cannot run the AppImage). "
             "Flatpak works there: https://github.com/%s#installation" % REPO)
    version = (int(match.group(1)), int(match.group(2)))
    if version < MIN_GLIBC:
        fail("this system has glibc %d.%d; the AppImage needs %d.%d or newer (Ubuntu 22.04, Debian 12, "
             "Fedora 36 or newer). Use the Flatpak or your distribution's package instead."
             % (version + MIN_GLIBC))
    return arch

def has_fuse():
    if not os.path.exists("/dev/fuse"):
        return False
    return bool(shutil.which("fusermount3") or shutil.which("fusermount"))

def fetch(url, accept=None):
    request = urllib.request.Request(url, headers={"User-Agent": NAME + "-installer"})
    if accept:
        request.add_header("Accept", accept)
    return urllib.request.urlopen(request, timeout=60)

def latest_version():
    try:
        with fetch("https://api.github.com/repos/%s/releases/latest" % REPO, "application/vnd.github+json") as response:
            return json.load(response)["tag_name"].lstrip("v")
    except (urllib.error.URLError, KeyError, ValueError):
        with fetch("https://github.com/%s/releases/latest" % REPO) as response:
            match = re.search(r"/tag/v?([0-9][^/?#]*)$", response.geturl())
        if not match:
            fail("could not find the latest release. Check the internet connection.")
        return match.group(1)

def download(url, target):
    try:
        with fetch(url) as response, open(target, "wb") as out:
            total = int(response.headers.get("Content-Length") or 0)
            done = 0
            shown = -1
            while True:
                chunk = response.read(1 << 20)
                if not chunk:
                    break
                out.write(chunk)
                done += len(chunk)
                if total and sys.stdout.isatty():
                    percent = done * 100 // total
                    if percent != shown:
                        shown = percent
                        sys.stdout.write("\r  %3d%%  %.1f of %.1f MB" % (percent, done / 1048576, total / 1048576))
                        sys.stdout.flush()
        if total and sys.stdout.isatty():
            say()
    except urllib.error.HTTPError as error:
        fail("%s: HTTP %d" % (url, error.code))
    except urllib.error.URLError as error:
        fail("%s: %s" % (url, error.reason))

def sha256_of(path):
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()

def get_appimage(version, arch, work):
    base = "https://github.com/%s/releases/download/v%s/" % (REPO, version)
    name = "Multron.Download.Manager_%s_%s.AppImage" % (version, arch)
    target = os.path.join(work, name)
    say("Downloading %s ..." % name)
    download(base + name, target)
    sums = os.path.join(work, "SHA256SUMS.txt")
    download(base + "SHA256SUMS.txt", sums)
    with open(sums) as f:
        wanted = {line.split()[-1].lstrip("*"): line.split()[0].lower() for line in f if len(line.split()) >= 2}
    expected = wanted.get(name)
    if not expected:
        fail("%s is not listed in the release's SHA256SUMS.txt" % name)
    if sha256_of(target) != expected:
        fail("the downloaded %s does not match its SHA-256 in SHA256SUMS.txt; it was not installed." % name)
    say("SHA-256 checked.")
    return target

def extract(appimage, work, pattern=None):
    args = [appimage, "--appimage-extract"] + ([pattern] if pattern else [])
    result = subprocess.run(args, cwd=work, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    if result.returncode != 0:
        fail("could not unpack the AppImage: %s" % result.stderr.decode(errors="replace").strip())
    return os.path.join(work, "squashfs-root")

def is_elf(path):
    try:
        with open(path, "rb") as f:
            return f.read(4) == b"\x7fELF"
    except OSError:
        return False

def system_has(library):
    if shutil.which("ldconfig") or os.path.exists("/sbin/ldconfig"):
        listing = output_of([shutil.which("ldconfig") or "/sbin/ldconfig", "-p"])
        if listing:
            return library in listing
    return bool(glob.glob("/usr/lib*/" + library) + glob.glob("/usr/lib/*/" + library) + glob.glob("/lib*/" + library))


def missing_libraries(appimage):
    if not shutil.which("ldd"):
        return []
    with tempfile.TemporaryDirectory(prefix="mdm-check-") as work:
        root = extract(appimage, work)
        libdirs = []
        for dirpath, dirnames, filenames in os.walk(os.path.join(root, "usr", "lib")):
            if any(".so" in f for f in filenames):
                libdirs.append(dirpath)
        env = dict(os.environ, LD_LIBRARY_PATH=":".join(libdirs))
        missing = set()
        candidates = [os.path.join(root, "usr", "bin", NAME)]
        for dirpath, _, filenames in os.walk(os.path.join(root, "usr", "lib")):
            for f in filenames:
                if f.startswith("WebKit") and is_elf(os.path.join(dirpath, f)):
                    candidates.append(os.path.join(dirpath, f))
        if not os.path.exists("/usr/share/mime/mime.cache") or not system_has("libgdk_pixbuf-2.0.so.0"):
            missing.add(GTK_RUNTIME)
        for binary in candidates:
            out = subprocess.run(["ldd", binary], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            for line in out.stdout.decode(errors="replace").splitlines():
                if "=> not found" in line:
                    missing.add(line.split("=>")[0].strip())
        return sorted(missing)

def output_of(command):
    try:
        result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=300)
        return result.stdout.decode(errors="replace")
    except (OSError, subprocess.SubprocessError):
        return ""

def find_package(manager, lib):
    provides = lib + "()(64bit)"
    if manager == "dnf":
        names = output_of(["dnf", "-q", "repoquery", "--whatprovides", provides, "--qf", "%{name}\n"]).split()
        return names[0] if names else None
    if manager == "zypper":
        for line in output_of(["zypper", "--non-interactive", "-q", "search", "--provides", "--match-exact",
                               "-t", "package", provides]).splitlines():
            cells = [c.strip() for c in line.split("|")]
            if len(cells) > 2 and cells[1] and cells[1] != "Name" and not cells[1].startswith("-"):
                return cells[1]
        return None
    if manager == "pacman":
        found = output_of(["pacman", "-Fq", lib]).split()
        return found[0].split("/")[-1] if found else None
    if manager == "apt" and shutil.which("apt-file"):
        for line in output_of(["apt-file", "search", "/" + lib]).splitlines():
            return line.split(":")[0]
    return None

def refresh_runtime():
    sudo = [] if os.geteuid() == 0 else (["sudo"] if shutil.which("sudo") else None)
    if sudo is None:
        return
    if shutil.which("update-mime-database") and os.path.isdir("/usr/share/mime/packages"):
        quiet(sudo + ["update-mime-database", "/usr/share/mime"])
    for query in glob.glob("/usr/bin/gdk-pixbuf-query-loaders*") + glob.glob("/usr/lib*/*/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders"):
        quiet(sudo + [query, "--update-cache"])
        break


def install_libraries(missing, auto):
    manager = package_manager()
    packages = []
    unknown = []
    for lib in missing:
        if lib == GTK_RUNTIME:
            packages += RUNTIME_PACKAGES.get(manager, [])
        elif LIBRARY_PACKAGES.get(lib, {}).get(manager):
            packages.append(LIBRARY_PACKAGES[lib][manager])
        else:
            unknown.append(lib)
    say("The AppImage needs what this system does not have: " + ", ".join(missing))
    if auto and unknown and manager:
        if manager == "pacman" and os.geteuid() == 0:
            quiet(["pacman", "-Fy", "--noconfirm"])
        for lib in list(unknown):
            found = find_package(manager, lib)
            if found:
                packages.append(found)
                unknown.remove(lib)
    command = install_command(manager, packages) if manager and packages else None
    if command:
        if auto:
            say("Installing: " + " ".join(command))
            if subprocess.run(command).returncode != 0:
                fail("installing the libraries failed. Run the command above by hand.")
            refresh_runtime()
        else:
            say("Install them with:\n  " + " ".join(command))
            say("or run this installer again with --install-deps.")
    if unknown:
        hints = {
            "apt": "apt-file search <library>",
            "dnf": "dnf provides '*/<library>'",
            "zypper": "zypper search --provides <library>",
            "pacman": "pacman -F <library>",
            "emerge": "e-file <library>",
        }
        say("Find the package for %s with: %s" % (", ".join(unknown), hints.get(manager, "your package manager")))

def write_file(path, text, mode=0o644):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = path + ".tmp"
    with open(tmp, "w") as f:
        f.write(text)
    os.chmod(tmp, mode)
    os.replace(tmp, path)

def install_icons(appimage, share):
    installed = []
    with tempfile.TemporaryDirectory(prefix="mdm-icons-") as work:
        root = extract(appimage, work, "usr/share/icons/*")
        icons = os.path.join(root, "usr", "share", "icons", "hicolor")
        if not os.path.isdir(icons):
            return installed
        for size in sorted(os.listdir(icons)):
            folder = os.path.join(icons, size, "apps")
            if not os.path.isdir(folder):
                continue
            for f in os.listdir(folder):
                if f.startswith(NAME + "."):
                    target = os.path.join(share, "icons", "hicolor", size, "apps", f)
                    os.makedirs(os.path.dirname(target), exist_ok=True)
                    shutil.copyfile(os.path.join(folder, f), target)
                    os.chmod(target, 0o644)
                    installed.append(target)
    return installed

def best_icon(icons):
    def rank(path):
        if path.endswith(".svg"):
            return 100000
        match = re.search(r"/(\d+)x\d+(@(\d+))?/", path)
        return int(match.group(1)) * int(match.group(3) or 1) if match else 0
    return max(icons, key=rank) if icons else None

def desktop_entry(launcher, icon):
    return "\n".join([
        "[Desktop Entry]",
        "Type=Application",
        "Version=1.0",
        "Name=" + TITLE,
        "GenericName=Download Manager",
        "Comment=Fast multi-connection, media and torrent download manager",
        "Keywords=download;downloader;download manager;accelerator;torrent;magnet;bittorrent;video;youtube;media;multron;",
        'Exec="%s" %%F' % launcher,
        "TryExec=" + launcher,
        "Icon=" + (icon or NAME),
        "Terminal=false",
        "StartupNotify=true",
        "Categories=Network;FileTransfer;",
        "MimeType=application/x-bittorrent;",
        "StartupWMClass=" + NAME,
        "",
    ])

def launcher_script(appimage, fuse):
    env = "" if fuse else "APPIMAGE_EXTRACT_AND_RUN=1 "
    return "#!/bin/sh\nexec env %s\"%s\" \"$@\"\n" % (env, appimage)

def read_record(paths):
    try:
        with open(paths["record"]) as f:
            return json.load(f)
    except (OSError, ValueError):
        return None

def remove_files(record):
    for path in record.get("files", []):
        try:
            os.remove(path)
        except FileNotFoundError:
            pass
        except OSError as error:
            say("Could not remove %s: %s" % (path, error))

def quiet(command):
    if shutil.which(command[0]):
        try:
            subprocess.run(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60)
        except (OSError, subprocess.SubprocessError):
            pass

def refresh_menus(share):
    applications = os.path.join(share, "applications")
    os.makedirs(applications, exist_ok=True)
    os.utime(applications, None)
    quiet(["update-desktop-database", "-q", applications])
    quiet(["gtk-update-icon-cache", "-q", "-t", "-f", os.path.join(share, "icons", "hicolor")])
    quiet(["xdg-desktop-menu", "forceupdate"])
    for kde in ("kbuildsycoca6", "kbuildsycoca5"):
        if shutil.which(kde):
            quiet([kde, "--noincremental"])
            break

def check_entry(desktop):
    tool = shutil.which("desktop-file-validate")
    if not tool:
        return
    result = subprocess.run([tool, desktop], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    problems = [l for l in result.stdout.decode(errors="replace").splitlines() if "error:" in l]
    if problems:
        say("The menu entry has problems:\n  " + "\n  ".join(problems))

def install(args, paths):
    arch = check_system()
    fuse = has_fuse()
    old = read_record(paths)
    with tempfile.TemporaryDirectory(prefix="mdm-install-") as work:
        if args.file:
            source = os.path.abspath(args.file)
            if not os.path.isfile(source):
                fail("%s does not exist" % args.file)
            match = re.search(r"_(\d+\.\d+\.\d+)_", os.path.basename(source))
            version = match.group(1) if match else "unknown"
        else:
            version = args.version or latest_version()
            if old and old.get("version") == version and os.path.isfile(old.get("appimage", "")) and not args.force:
                say("%s %s is already installed: %s" % (TITLE, version, old["appimage"]))
                return
            source = get_appimage(version, arch, work)

        os.makedirs(paths["dir"], exist_ok=True)
        target = os.path.join(paths["dir"], APPIMAGE)
        staged = target + ".new"
        shutil.copyfile(source, staged)
        os.chmod(staged, 0o755)
        os.replace(staged, target)

    files = [target]
    launcher = os.path.join(paths["bin"], NAME)
    write_file(launcher, launcher_script(target, fuse), 0o755)
    files.append(launcher)

    if not args.no_desktop:
        icons = install_icons(target, paths["share"])
        files += icons
        desktop = os.path.join(paths["share"], "applications", NAME + ".desktop")
        write_file(desktop, desktop_entry(launcher, best_icon(icons)))
        files.append(desktop)
        check_entry(desktop)
        refresh_menus(paths["share"])
        say("Added %s to the application menu and search (%s)." % (TITLE, desktop))

    record = {"version": version, "appimage": target, "launcher": launcher, "fuse": fuse, "files": files}
    write_file(paths["record"], json.dumps(record, indent=2) + "\n")
    if old:
        remove_files({"files": [f for f in old.get("files", []) if f not in files]})

    say("Installed %s %s: %s" % (TITLE, version, target))

    missing = [] if args.skip_check else missing_libraries(target)
    if missing:
        install_libraries(missing, args.install_deps)
        if args.install_deps:
            missing = missing_libraries(target)
            if missing:
                say("Still missing after the installation: " + ", ".join(missing))

    if not fuse:
        manager = package_manager()
        say("FUSE is not available, so the app is unpacked to a temporary folder each time it starts "
            "(slower). For faster starts install FUSE 3%s." %
            (": " + FUSE_PACKAGES[manager] if manager in FUSE_PACKAGES else ""))
    in_path = os.path.realpath(paths["bin"]) in [os.path.realpath(p) for p in os.environ.get("PATH", "").split(":") if p]
    if not in_path:
        say("%s is not in your PATH; start the app from the menu or with %s" % (paths["bin"], launcher))
    for packaged in ("/usr/bin/" + NAME,):
        if os.path.exists(packaged):
            say("Note: %s is also installed from a package (%s). Both copies share the same settings; "
                "remove one to avoid confusion." % (TITLE, packaged))
    say("Start it from the application menu or with: %s" % (NAME if in_path else launcher))
    say("The app updates the AppImage by itself; running this installer again does the same.")
    if missing:
        sys.exit(2)
    if args.launch:
        subprocess.Popen([launcher], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)

def uninstall(paths):
    record = read_record(paths)
    if not record:
        fail("no AppImage installation found (%s)." % paths["record"])
    remove_files(record)
    try:
        os.remove(paths["record"])
    except OSError:
        pass
    refresh_menus(paths["share"])
    say("Removed %s %s. Your downloads and settings are kept." % (TITLE, record.get("version", "")))

def status(paths):
    record = read_record(paths)
    if not record:
        say("%s is not installed as an AppImage here (%s)." % (TITLE, paths["record"]))
        return
    present = os.path.isfile(record.get("appimage", ""))
    say("%s %s%s" % (TITLE, record.get("version"), "" if present else " (the AppImage file is missing)"))
    for path in record.get("files", []):
        say("  " + path)

def main():
    parser = argparse.ArgumentParser(description="Install the %s AppImage." % TITLE)
    parser.add_argument("action", nargs="?", default="install", choices=["install", "update", "uninstall", "status"])
    parser.add_argument("--file", help="install this AppImage file instead of downloading one")
    parser.add_argument("--version", help="install this release (for example 1.1.11) instead of the latest")
    parser.add_argument("--system", action="store_true", help="install for all users (needs root)")
    parser.add_argument("--install-deps", action="store_true", help="install missing system libraries with the package manager")
    parser.add_argument("--no-desktop", action="store_true", help="do not add a menu entry and icons")
    parser.add_argument("--skip-check", action="store_true", help="do not check the system libraries")
    parser.add_argument("--force", action="store_true", help="install again even if this version is installed")
    parser.add_argument("--launch", action="store_true", help="start the app when done")
    args = parser.parse_args()

    if args.system and os.geteuid() != 0:
        fail("--system needs root: sudo python3 %s --system" % sys.argv[0])
    if not args.system and os.geteuid() == 0 and args.action in ("install", "update"):
        say("Running as root without --system installs it for the root user only.")
    paths = layout(args.system)

    if args.action == "uninstall":
        uninstall(paths)
    elif args.action == "status":
        status(paths)
    else:
        if args.action == "update" and not read_record(paths):
            fail("no AppImage installation found; run it without 'update' to install.")
        install(args, paths)

if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        fail("cancelled")
