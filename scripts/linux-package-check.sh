#!/bin/sh
set -eu

dir=$1
pattern=$2
shift 2
launch=
installer=
desktop=
for opt in "$@"; do
  case "$opt" in
    --launch) launch=--launch ;;
    --installer) installer=1 ;;
    --desktop=*) desktop=${opt#--desktop=}; launch=--launch ;;
    *) echo "::error::unknown option $opt"; exit 1 ;;
  esac
done
here=$(cd "$(dirname "$0")" && pwd)
pkg=
for f in "$dir"/$pattern; do
  if [ -f "$f" ]; then pkg=$f; break; fi
done
if [ -z "$pkg" ]; then
  echo "::error::no package matching $pattern in $dir"
  exit 1
fi
pkg=$(cd "$(dirname "$pkg")" && pwd)/$(basename "$pkg")
echo "Package: $pkg"
distro=$(sed -n 's/^PRETTY_NAME="\{0,1\}\([^"]*\)"\{0,1\}$/\1/p' /etc/os-release 2>/dev/null || true)
[ -n "$distro" ] || distro=$(uname -sr)
echo "System: $distro"

with_retries() {
  for retry_attempt in 1 2 3 4; do
    "$@" && return 0
    retry_status=$?
    [ "$retry_attempt" = 4 ] && return "$retry_status"
    echo "::warning::'$*' failed with exit code $retry_status (attempt $retry_attempt of 4); the package mirrors may be busy, trying again"
    sleep $((retry_attempt * 20))
    if command -v zypper >/dev/null 2>&1; then
      zypper --non-interactive --gpg-auto-import-keys refresh --force || true
    elif command -v apt-get >/dev/null 2>&1; then
      apt-get update || true
    elif command -v dnf >/dev/null 2>&1; then
      dnf makecache --refresh || true
    fi
  done
}

install_tools() {
  if command -v zypper >/dev/null 2>&1; then
    with_retries zypper --non-interactive install "$@"
  elif command -v dnf >/dev/null 2>&1; then
    with_retries dnf install -y "$@"
  elif command -v pacman >/dev/null 2>&1; then
    with_retries pacman -S --noconfirm --needed "$@"
  elif command -v emerge >/dev/null 2>&1; then
    emerge --quiet-build --getbinpkg --noreplace "$@"
  else
    with_retries apt-get install -y --no-install-recommends "$@"
  fi
}

if command -v apt-get >/dev/null 2>&1; then
  rm -f /etc/apt/apt.conf.d/docker-clean
  echo 'Binary::apt::APT::Keep-Downloaded-Packages "true";' > /etc/apt/apt.conf.d/90keep
elif command -v dnf >/dev/null 2>&1; then
  grep -q '^keepcache' /etc/dnf/dnf.conf 2>/dev/null || echo 'keepcache=True' >> /etc/dnf/dnf.conf
elif command -v zypper >/dev/null 2>&1; then
  zypper --non-interactive modifyrepo --all --keep-packages >/dev/null 2>&1 || true
fi

if command -v apt-get >/dev/null 2>&1; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update
elif command -v pacman >/dev/null 2>&1; then
  pacman -Syu --noconfirm || { sleep 30; pacman -Syyu --noconfirm; }
fi

bin=
case "$pkg" in
  *.AppImage)
    if [ -n "$installer" ]; then
      if command -v zypper >/dev/null 2>&1; then
        install_tools file findutils python3 desktop-file-utils
      elif command -v dnf >/dev/null 2>&1; then
        install_tools file findutils python3 desktop-file-utils
      elif command -v pacman >/dev/null 2>&1; then
        install_tools file findutils python desktop-file-utils
      else
        install_tools file ca-certificates python3 desktop-file-utils
      fi
      home=$(mktemp -d)
      echo "Installing with install-appimage.py"
      if ! HOME="$home" python3 "$here/install-appimage.py" --file "$pkg" --install-deps; then
        echo "::error::install-appimage.py failed on $distro"
        exit 1
      fi
      for f in "$home/Applications/Multron-Download-Manager.AppImage" \
               "$home/.local/bin/multron-download-manager" \
               "$home/.local/share/applications/multron-download-manager.desktop"; do
        [ -e "$f" ] || { echo "::error::install-appimage.py did not create $f"; exit 1; }
      done
      ls "$home"/.local/share/icons/hicolor/*/apps/multron-download-manager.* >/dev/null 2>&1 ||
        { echo "::error::install-appimage.py did not install the icon"; exit 1; }
      entry="$home/.local/share/applications/multron-download-manager.desktop"
      if ! desktop-file-validate "$entry"; then
        echo "::error::the menu entry written by install-appimage.py is not valid"
        exit 1
      fi
      icon=$(sed -n 's/^Icon=//p' "$entry")
      [ -f "$icon" ] || { echo "::error::the menu entry points at a missing icon: $icon"; exit 1; }
      grep -q "^Keywords=.*torrent" "$entry" || { echo "::error::the menu entry has no search keywords"; exit 1; }
      echo "Menu entry:"; cat "$entry"
    elif command -v zypper >/dev/null 2>&1; then
      install_tools file findutils libgtk-3-0 libgbm1 Mesa-libEGL1 libglvnd
    elif command -v dnf >/dev/null 2>&1; then
      install_tools file findutils gtk3 mesa-libgbm mesa-libEGL libglvnd-glx
    elif command -v pacman >/dev/null 2>&1; then
      install_tools file findutils gtk3 mesa
    else
      install_tools file ca-certificates libgbm1 libegl1 libgl1
      if apt-cache show libgtk-3-0t64 >/dev/null 2>&1; then install_tools libgtk-3-0t64; else install_tools libgtk-3-0; fi
    fi
    work=$(mktemp -d)
    cp "$pkg" "$work/app.AppImage"
    chmod +x "$work/app.AppImage"
    (cd "$work" && ./app.AppImage --appimage-extract >/dev/null)
    name=$(basename "$pkg")
    files=$(find "$work/squashfs-root" -type f)
    bin=$(find "$work/squashfs-root/usr/bin" -maxdepth 1 -type f -name 'multron-download-manager' | head -n 1)
    appimage=$work/app.AppImage
    ;;
  *.rpm)
    if command -v zypper >/dev/null 2>&1; then
      with_retries zypper --non-interactive --gpg-auto-import-keys install --allow-unsigned-rpm "$pkg"
    else
      dnf install -y "$pkg"
    fi
    name=$(rpm -qp --qf '%{NAME}' "$pkg")
    files=$(rpm -ql "$name")
    bin=/usr/bin/$name
    ;;
  *.ebuild)
    overlay=$(cd "$(dirname "$pkg")/../.." && pwd)
    export FEATURES="-ipc-sandbox -network-sandbox -pid-sandbox"
    mkdir -p /etc/portage/repos.conf /etc/portage/package.accept_keywords /var/cache/distfiles /var/db/repos
    rm -rf /var/db/repos/multron
    cp -R "$overlay" /var/db/repos/multron
    printf '[multron]\nlocation = /var/db/repos/multron\n' > /etc/portage/repos.conf/multron.conf
    garch=$(portageq envvar ARCH)
    echo "net-misc/multron-download-manager-bin ~$garch" > /etc/portage/package.accept_keywords/multron
    eselect profile set "default/linux/$garch/23.0/desktop/gnome"
    if [ -n "${DEB_DIR:-}" ]; then
      for f in "$DEB_DIR"/*.deb; do
        [ -f "$f" ] || continue
        cp "$f" "/var/cache/distfiles/Multron.Download.Manager_$(basename "$f" | sed 's/.*_\([0-9][0-9.]*_[a-z0-9]*\.deb\)$/\1/')"
      done
    fi
    install_tools net-misc/multron-download-manager-bin
    name=multron-download-manager
    files=$(qlist net-misc/multron-download-manager-bin 2>/dev/null || find /usr/bin/$name "/usr/lib/Multron Download Manager" -type f)
    bin=/usr/bin/$name
    ;;
  *.deb)
    apt-get install -y "$pkg"
    name=$(dpkg-deb -f "$pkg" Package)
    files=$(dpkg -L "$name")
    bin=/usr/bin/$name
    ;;
  *)
    echo "::error::unknown package type: $pkg"
    exit 1
    ;;
esac

loader=
for l in /lib64/ld-linux-x86-64.so.2 /lib/ld-linux-aarch64.so.1 /lib64/ld-linux-aarch64.so.1; do
  if [ -x "$l" ]; then loader=$l; break; fi
done

list_libs() {
  if command -v ldd >/dev/null 2>&1; then
    ldd "$1"
  elif [ -n "$loader" ]; then
    "$loader" --list "$1"
  else
    echo "::error::neither ldd nor the dynamic loader was found"
    exit 1
  fi
}

checked=0
missing=0
list=$(mktemp)
printf '%s\n' "$files" > "$list"
while IFS= read -r f; do
  [ -f "$f" ] || continue
  magic=$(head -c 4 "$f" | od -An -tx1 | tr -d ' \n')
  [ "$magic" = "7f454c46" ] || continue
  case "$f" in
    *.so|*.so.*) [ -n "${appimage:-}" ] && continue ;;
  esac
  checked=$((checked + 1))
  if [ -n "${appimage:-}" ]; then
    out=$(LD_LIBRARY_PATH="$work/squashfs-root/usr/lib:${LD_LIBRARY_PATH:-}" list_libs "$f" 2>&1 || true)
  else
    out=$(list_libs "$f" 2>&1 || true)
  fi
  if echo "$out" | grep -q "not found"; then
    missing=1
    echo "$out" | grep "not found" | while read -r line; do
      echo "::error::$f needs a library this system does not have: $line"
    done
  fi
done < "$list"
rm -f "$list"

if [ "$checked" -eq 0 ]; then
  echo "::error::the package contains no programs to check"
  exit 1
fi
if [ "$missing" -ne 0 ]; then
  exit 1
fi
echo "All $checked programs in $name find their libraries."

[ "$launch" = "--launch" ] || exit 0

if command -v zypper >/dev/null 2>&1; then
  install_tools xorg-x11-server-Xvfb dbus-1 dbus-1-daemon procps
elif command -v dnf >/dev/null 2>&1; then
  install_tools xorg-x11-server-Xvfb dbus-daemon procps-ng
elif command -v pacman >/dev/null 2>&1; then
  install_tools xorg-server-xvfb dbus procps-ng
elif command -v emerge >/dev/null 2>&1; then
  USE=xvfb emerge --quiet-build --getbinpkg --oneshot --newuse x11-base/xorg-server
else
  install_tools xvfb dbus dbus-x11 procps
fi
desktop_packages() {
  if command -v dnf >/dev/null 2>&1; then
    m=dnf
  elif command -v pacman >/dev/null 2>&1; then
    m=pacman
  elif command -v apt-get >/dev/null 2>&1; then
    m=apt
  else
    echo "::error::--desktop is supported on apt, dnf and pacman systems only"
    exit 1
  fi
  case "$m:$1" in
    apt:gnome) echo mutter gnome-settings-daemon ;;
    dnf:gnome) echo mutter gnome-settings-daemon ;;
    pacman:gnome) echo mutter gnome-settings-daemon ;;
    apt:kde) echo kwin-wayland plasma-workspace xwayland ;;
    dnf:kde) echo kwin-wayland plasma-workspace xorg-x11-server-Xwayland ;;
    pacman:kde) echo kwin plasma-workspace xorg-xwayland ;;
    *:xfce) echo xfwm4 xfce4-panel xfce4-settings ;;
    *:mate) echo marco mate-panel mate-settings-daemon ;;
    *:cinnamon) echo cinnamon ;;
    *:lxqt) echo openbox lxqt-panel ;;
    *) echo "::error::unknown desktop $1 (gnome, kde, xfce, mate, cinnamon or lxqt)" >&2; exit 1 ;;
  esac
  case "$m" in
    apt) echo libgl1-mesa-dri x11-utils ;;
    dnf) echo mesa-dri-drivers xwininfo ;;
    pacman) echo mesa xorg-xwininfo ;;
  esac
}
if [ -n "$desktop" ]; then
  # shellcheck disable=SC2046
  install_tools $(desktop_packages "$desktop")
fi
for tool in Xvfb dbus-run-session timeout; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "::error::the test could not start the app: $tool is missing on $distro (a problem of this check, not of the package)"
    exit 1
  fi
done

home=${home:-$(mktemp -d)}
runtime=$(mktemp -d)
chmod 700 "$runtime"
log=$(mktemp)
case "$desktop" in
  gnome|kde) wayland=1 ;;
  *) wayland= ;;
esac
xvfb=
if [ -z "$wayland" ]; then
  Xvfb :99 -screen 0 1280x800x24 -nolisten tcp >/dev/null 2>&1 &
  xvfb=$!
  sleep 3
fi

if [ -n "$installer" ]; then
  start="$home/.local/bin/multron-download-manager"
elif [ -n "${appimage:-}" ]; then
  start="$appimage"
  export APPIMAGE_EXTRACT_AND_RUN=1
else
  start="$bin"
fi

session=$(mktemp)
cat > "$session" <<'EOS'
pids=
started() { pids="$pids $!"; }
mkdir -p /tmp/.X11-unix && chmod 1777 /tmp/.X11-unix
if [ -n "$WAYLAND" ]; then export XDG_SESSION_TYPE=wayland; else export XDG_SESSION_TYPE=x11; fi
case "$DESKTOP" in
  gnome) mutter --headless --wayland --no-x11 --virtual-monitor 1280x800 > "$DE_LOG" 2>&1 & started ;;
  kde) kwin_wayland --virtual --width 1280 --height 800 --socket wayland-0 > "$DE_LOG" 2>&1 & started ;;
  xfce) xfsettingsd > "$DE_LOG" 2>&1 & started; xfwm4 --compositor=off >> "$DE_LOG" 2>&1 & started; xfce4-panel >> "$DE_LOG" 2>&1 & started ;;
  mate) marco --no-composite > "$DE_LOG" 2>&1 & started; mate-panel >> "$DE_LOG" 2>&1 & started ;;
  cinnamon) cinnamon --replace > "$DE_LOG" 2>&1 & started ;;
  lxqt) openbox > "$DE_LOG" 2>&1 & started; lxqt-panel >> "$DE_LOG" 2>&1 & started ;;
esac
if [ -n "$WAYLAND" ]; then
  i=0
  until [ -S "$XDG_RUNTIME_DIR/wayland-0" ] || [ $i -ge 60 ]; do sleep 1; i=$((i + 1)); done
  export WAYLAND_DISPLAY=wayland-0 GDK_BACKEND=wayland
  unset DISPLAY
  if [ "$DESKTOP" = kde ]; then plasmashell >> "$DE_LOG" 2>&1 & fi
fi
[ -n "$DESKTOP" ] && sleep 8
for p in $pids; do
  if ! kill -0 "$p" 2>/dev/null; then
    echo "desktop-failed" > "$STATUS"
    wait "$p"
    echo "process $p of the desktop ended with exit code $?" >> "$DE_LOG"
  fi
done
timeout 30 "$START" > "$APP_LOG" 2>&1 &
app=$!
sleep 24
if [ -z "$WAYLAND" ] && command -v xwininfo >/dev/null 2>&1; then
  xwininfo -root -tree > "$WINDOWS" 2>&1
fi
wait "$app"
echo "$?" > "$CODE"
for p in $pids; do kill "$p" 2>/dev/null; done
EOS
case "$desktop" in
  gnome) current=GNOME ;;
  kde) current=KDE ;;
  xfce) current=XFCE ;;
  mate) current=MATE ;;
  cinnamon) current=X-Cinnamon ;;
  lxqt) current=LXQt ;;
  *) current= ;;
esac
status=$(mktemp)
windows=$(mktemp)
codefile=$(mktemp)
delog=$(mktemp)
set +e
env HOME="$home" XDG_RUNTIME_DIR="$runtime" DISPLAY=:99 RUST_LOG=info NO_COLOR=1 NO_AT_BRIDGE=1 \
  XDG_CURRENT_DESKTOP="$current" DESKTOP_SESSION="$desktop" DESKTOP="$desktop" WAYLAND="$wayland" \
  START="$start" APP_LOG="$log.raw" DE_LOG="$delog" STATUS="$status" WINDOWS="$windows" CODE="$codefile" \
  timeout 150 dbus-run-session -- sh "$session"
set -e
code=$(cat "$codefile" 2>/dev/null || echo 1)
[ -n "$code" ] || code=1
sed 's/\x1b\[[0-9;]*m//g' "$log.raw" > "$log"
[ -n "$xvfb" ] && kill "$xvfb" 2>/dev/null || true
if [ -n "$desktop" ]; then
  echo "----- $desktop desktop log -----"
  tail -n 60 "$delog"
  if grep -q desktop-failed "$status"; then
    echo "::error::the $desktop desktop did not keep running on $distro (a problem of this check, not of the package)"
    exit 1
  fi
fi

echo "----- log of the first 30 seconds -----"
cat "$log"
echo "---------------------------------------"

failed=0
if [ -z "$wayland" ] && [ -n "$desktop" ]; then
  if grep -q '"Multron Download Manager"' "$windows"; then
    echo "The Multron Download Manager window is shown on $desktop."
  else
    echo "::error::Multron Download Manager showed no window on $desktop ($distro)"
    failed=1
  fi
fi
where=$distro
[ -n "$desktop" ] && where="$distro with $desktop"
if [ "$code" -ne 124 ]; then
  echo "::error::Multron Download Manager quit after less than 30 seconds on $where (exit code $code)"
  failed=1
fi
crash="panicked at|SIGSEGV|Segmentation fault|core dumped|WebProcess CRASHED|terminated abnormally"
if grep -qE "$crash" "$log"; then
  grep -E "$crash" "$log" | while IFS= read -r line; do
    echo "::error::crash on $where: $line"
  done
  failed=1
fi
if grep -qE " ERROR " "$log"; then
  grep -E " ERROR " "$log" | while IFS= read -r line; do
    echo "::error::error logged on $where: $line"
  done
  failed=1
fi
if [ -n "${appimage:-}" ]; then
  grep -v "was not detected as an AppImage" "$log" > "$log.warn" || true
else
  cp "$log" "$log.warn"
fi
known="libayatana-appindicator is deprecated|gtk_widget_get_scale_factor: assertion 'GTK_IS_WIDGET \(widget\)' failed"
known_count=$(grep -cE "$known" "$log.warn" || true)
[ "${known_count:-0}" -gt 0 ] && echo "$known_count known library message(s) from the tray icon were left out of the warnings"
grep -E " WARN |^\(multron-download-manager:[0-9]+\): [A-Za-z-]+-(WARNING|CRITICAL) " "$log.warn" | grep -vE "$known" | while IFS= read -r line; do
  echo "::warning::warning logged on $where: $line"
done
if [ -n "$installer" ]; then
  if HOME="$home" python3 "$here/install-appimage.py" uninstall &&
     [ ! -e "$home/.local/bin/multron-download-manager" ] &&
     [ ! -e "$home/Applications/Multron-Download-Manager.AppImage" ]; then
    echo "install-appimage.py uninstall removed the app."
  else
    echo "::error::install-appimage.py uninstall left files behind on $where"
    failed=1
  fi
fi
if [ "$failed" -ne 0 ]; then
  exit 1
fi
echo "Multron Download Manager ran for 30 seconds on $where without errors."
