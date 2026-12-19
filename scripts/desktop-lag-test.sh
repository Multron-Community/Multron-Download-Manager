#!/usr/bin/env bash
set -u
usage() {
  echo "usage: desktop-lag-test.sh [--install] <desktop> <bundle> [webkit-lag-test.py options]"
  echo "Runs scripts/webkit-lag-test.py in a Fedora container inside a real desktop without a screen."
  echo "desktops: gnome kde sway labwc xfce cinnamon mate"
  echo "example: docker run --rm -v \"\$PWD:/w:ro\" fedora:43 bash /w/scripts/desktop-lag-test.sh --install gnome /w/lag-bundle"
  exit 2
}
install=0
[ "${1:-}" = --install ] && { install=1; shift; }
[ $# -ge 2 ] || usage
desktop=$1
bundle=$2
shift 2
size=${LAG_SCREEN:-3840x2160}
width=${size%x*}
height=${size#*x}

case "$desktop" in
  gnome) packages="gnome-shell dbus-daemon python3-dbusmock" ;;
  kde) packages="kwin kwin-wayland dbus-daemon" ;;
  sway) packages="sway dbus-daemon" ;;
  labwc) packages="labwc xorg-x11-server-Xwayland wlr-randr dbus-daemon" ;;
  xfce) packages="xfwm4 xfce4-settings xorg-x11-server-Xvfb dbus-daemon dbus-x11" ;;
  cinnamon) packages="cinnamon cinnamon-settings-daemon xorg-x11-server-Xvfb dbus-daemon dbus-x11" ;;
  mate) packages="marco mate-settings-daemon xorg-x11-server-Xvfb dbus-daemon dbus-x11" ;;
  *) usage ;;
esac

if [ "$install" = 1 ]; then
  read -ra list <<< "$packages"
  for i in 1 2 3; do
    dnf -y -q --setopt=install_weak_deps=False install python3-gobject gobject-introspection gtk3 webkit2gtk4.1 mesa-dri-drivers mesa-libEGL \
      procps-ng xprop "${list[@]}" > /tmp/install.log 2>&1 && break
    [ "$i" = 3 ] && { tail -n 20 /tmp/install.log; exit 1; }
    sleep $((i * 15))
  done
fi

export XDG_RUNTIME_DIR=/tmp/lag-runtime
mkdir -p "$XDG_RUNTIME_DIR" /run/dbus
chmod 700 "$XDG_RUNTIME_DIR"
[ -S /run/dbus/system_bus_socket ] || dbus-daemon --system --fork 2> /dev/null
if [ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ]; then
  DBUS_SESSION_BUS_ADDRESS=$(dbus-daemon --session --fork --print-address)
  export DBUS_SESSION_BUS_ADDRESS
fi
log=/tmp/desktop.log

without_capabilities() {
  cp "$(command -v "$1")" "/tmp/$1" && echo "/tmp/$1"
}

wait_for() {
  for _ in $(seq 100); do
    for path in "$@"; do [ -S "$path" ] && return 0; done
    sleep 0.2
  done
  echo "$desktop did not start"
  tail -n 30 "$log"
  exit 1
}

wayland() {
  export GDK_BACKEND=wayland WAYLAND_DISPLAY="$1" XDG_SESSION_TYPE=wayland
  wait_for "$XDG_RUNTIME_DIR/$1"
}

x11() {
  Xvfb :77 -screen 0 "${size}x24" -nolisten tcp > /tmp/xvfb.log 2>&1 &
  wait_for /tmp/.X11-unix/X77
  export DISPLAY=:77 GDK_BACKEND=x11 XDG_SESSION_TYPE=x11
}

manager_runs() {
  for _ in $(seq 100); do
    xprop -root _NET_SUPPORTING_WM_CHECK 2> /dev/null | grep -q 'window id' && return 0
    sleep 0.2
  done
  echo "the window manager of $desktop did not start"
  tail -n 30 "$log"
  exit 1
}

case "$desktop" in
  gnome)
    export XDG_CURRENT_DESKTOP=GNOME
    python3 -m dbusmock --system --template logind > /tmp/logind.log 2>&1 &
    sleep 2
    gnome-shell --headless --wayland --no-x11 --wayland-display wayland-lag --virtual-monitor "$size" > "$log" 2>&1 &
    wayland wayland-lag ;;
  kde)
    export XDG_CURRENT_DESKTOP=KDE
    "$(without_capabilities kwin_wayland)" --virtual --no-lockscreen --width "$width" --height "$height" --scale 2 --socket wayland-lag > "$log" 2>&1 &
    wayland wayland-lag ;;
  sway)
    export XDG_CURRENT_DESKTOP=sway WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman
    printf 'output HEADLESS-1 mode %s scale 2\n' "$size" > /tmp/sway.conf
    "$(without_capabilities sway)" -c /tmp/sway.conf > "$log" 2>&1 &
    wayland wayland-1 ;;
  labwc)
    export XDG_CURRENT_DESKTOP=LXQt WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman
    labwc > "$log" 2>&1 &
    wayland wayland-0
    wlr-randr --output HEADLESS-1 --custom-mode "$size" --scale 2 ;;
  xfce)
    x11
    export XDG_CURRENT_DESKTOP=XFCE
    xfsettingsd --no-daemon > /dev/null 2>&1 &
    xfwm4 --compositor=on > "$log" 2>&1 &
    manager_runs ;;
  cinnamon)
    x11
    export XDG_CURRENT_DESKTOP=X-Cinnamon
    cinnamon > "$log" 2>&1 &
    manager_runs ;;
  mate)
    x11
    export XDG_CURRENT_DESKTOP=MATE
    marco --composite > "$log" 2>&1 &
    manager_runs ;;
esac
sleep 3
desktop_pid=$!
echo "desktop: $desktop ($XDG_SESSION_TYPE), $size"
python3 "$bundle/webkit-lag-test.py" --bundle "$bundle" --seconds 2 --size 1900x1000 --scenes "sidebar response,sidebar hover" \
  --variants wallpaper,wallpaper-empty,wallpaper-short --check --min-fps 0 --response-ratio 1.3 --label "$desktop" "$@"
result=$?
if ! kill -0 "$desktop_pid" 2> /dev/null; then
  echo "$desktop ended during the test"
  tail -n 30 "$log"
  exit 1
fi
exit "$result"
