#!/bin/sh
set -u

usage() {
  echo "Usage: sh scripts/docker-package-tests.sh [tag] [--work dir] [--only name] [--jobs] [--no-gentoo]"
  echo "Runs the Linux package, desktop, AppImage installer and Gentoo checks of package-tests.yml"
  echo "in Docker on this machine, against a published release (default: the latest)."
  exit 2
}

here=$(cd "$(dirname "$0")" && pwd)
root=$(dirname "$here")
repo=Multron-Community/Multron-Download-Manager
tag=
work="$HOME/multron-package-tests"
only=
gentoo=1
while [ $# -gt 0 ]; do
  case "$1" in
    --work) work=$2; shift ;;
    --only) only=$2; shift ;;
    --no-gentoo) gentoo= ;;
    -h|--help) usage ;;
    v*) tag=$1 ;;
    *) usage ;;
  esac
  shift
done

command -v docker >/dev/null 2>&1 || { echo "Docker is needed."; exit 1; }
command -v curl >/dev/null 2>&1 || { echo "curl is needed."; exit 1; }

if [ -z "$tag" ]; then
  tag=$(curl -fsSL "https://api.github.com/repos/$repo/releases/latest" | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1)
fi
[ -n "$tag" ] || { echo "Could not find the latest release."; exit 1; }
version=${tag#v}
echo "Testing the packages of $tag in $work"

mkdir -p "$work/logs" "$work/scripts"
cp "$here/linux-package-check.sh" "$here/install-appimage.py" "$work/scripts/"
pk="$work/packages-$version"
urls=$(curl -fsSL "https://api.github.com/repos/$repo/releases/tags/$tag" | sed -n 's/.*"browser_download_url": *"\([^"]*\)".*/\1/p')

fetch() {
  dir=$1 pattern=$2
  [ -n "$(ls "$pk/$dir" 2>/dev/null)" ] && return 0
  url=$(printf '%s\n' "$urls" | grep -E "$pattern" | head -n 1)
  [ -n "$url" ] || { echo "No asset matches $pattern in $tag"; return 1; }
  mkdir -p "$pk/$dir"
  echo "Downloading ${url##*/}"
  curl -fsSL -o "$pk/$dir/${url##*/}" "$url"
}
fetch ubuntu '/Multron[.-]Download[.-]Manager_[0-9.]+_amd64\.deb$' || exit 1
fetch deb12 '_debian12_amd64\.deb$' || exit 1
fetch fedora '_fedora_x86_64\.rpm$' || exit 1
fetch suse '_opensuse_x86_64\.rpm$' || exit 1
fetch appimage '_amd64\.AppImage$' || exit 1

: > "$work/logs/results.txt"

check() {
  name=$1 image=$2 cache=$3 dir=$4 pattern=$5
  shift 5
  case ",$only," in ,,|*",$name,"*) ;; *) return 0 ;; esac
  started=$(date +%s)
  # shellcheck disable=SC2086
  docker run --rm --cap-add SYS_NICE --label multron-package-test=1 --memory 4g $cache \
    -v "$pk/$dir:/pkg:ro" -v "$work/scripts:/s:ro" "$image" \
    sh /s/linux-package-check.sh /pkg "$pattern" --launch "$@" > "$work/logs/$name.log" 2>&1
  code=$?
  echo "$name exit=$code $(( $(date +%s) - started ))s" >> "$work/logs/results.txt"
  echo "$name: $( [ $code -eq 0 ] && echo passed || echo "FAILED, see $work/logs/$name.log")"
}

apt_u="-v multron-apt-ubuntu2404:/var/cache/apt/archives"
apt_u22="-v multron-apt-ubuntu2204:/var/cache/apt/archives"
apt_d="-v multron-apt-debian12:/var/cache/apt/archives"
apt_d13="-v multron-apt-debian13:/var/cache/apt/archives"
dnf_f="-v multron-dnf-fedora43:/var/cache/libdnf5"
dnf_f42="-v multron-dnf-fedora42:/var/cache/libdnf5"
pac_a="-v multron-pacman-arch:/var/cache/pacman/pkg"
pac_c="-v multron-pacman-cachyos:/var/cache/pacman/pkg"
pac_m="-v multron-pacman-manjaro:/var/cache/pacman/pkg"
zyp_t="-v multron-zypp-tumbleweed:/var/cache/zypp/packages"
zyp_l="-v multron-zypp-leap16:/var/cache/zypp/packages"

(
  check ubuntu2404 ubuntu:24.04 "$apt_u" ubuntu '*.deb'
  check installer-ubuntu2404 ubuntu:24.04 "$apt_u" appimage '*.AppImage' --installer
  check gnome-ubuntu ubuntu:24.04 "$apt_u" ubuntu '*.deb' --desktop=gnome
  check cinnamon-ubuntu ubuntu:24.04 "$apt_u" ubuntu '*.deb' --desktop=cinnamon
  check mate-ubuntu ubuntu:24.04 "$apt_u" ubuntu '*.deb' --desktop=mate
) &
(
  check ubuntu2204 ubuntu:22.04 "$apt_u22" ubuntu '*.deb'
  check appimage-ubuntu2204 ubuntu:22.04 "$apt_u22" appimage '*.AppImage'
) &
(
  check debian12 debian:12 "$apt_d" deb12 '*.deb'
  check xfce-debian debian:12 "$apt_d" deb12 '*.deb' --desktop=xfce
  check lxqt-debian debian:12 "$apt_d" deb12 '*.deb' --desktop=lxqt
) &
( check debian13 debian:13 "$apt_d13" ubuntu '*.deb' ) &
(
  check fedora43 fedora:43 "$dnf_f" fedora '*.rpm'
  check installer-fedora43 fedora:43 "$dnf_f" appimage '*.AppImage' --installer
  check gnome-fedora fedora:43 "$dnf_f" fedora '*.rpm' --desktop=gnome
  check kde-fedora fedora:43 "$dnf_f" fedora '*.rpm' --desktop=kde
  check cinnamon-fedora fedora:43 "$dnf_f" fedora '*.rpm' --desktop=cinnamon
) &
( check fedora42 fedora:42 "$dnf_f42" fedora '*.rpm' ) &
(
  check installer-arch archlinux:latest "$pac_a" appimage '*.AppImage' --installer
  check kde-arch-installer archlinux:latest "$pac_a" appimage '*.AppImage' --installer --desktop=kde
) &
( check installer-cachyos cachyos/cachyos:latest "$pac_c" appimage '*.AppImage' --installer ) &
( check installer-manjaro manjarolinux/base:latest "$pac_m" appimage '*.AppImage' --installer ) &
(
  check tumbleweed registry.opensuse.org/opensuse/tumbleweed:latest "$zyp_t" suse '*.rpm'
  check installer-tumbleweed registry.opensuse.org/opensuse/tumbleweed:latest "$zyp_t" appimage '*.AppImage' --installer
) &
( check leap16 registry.opensuse.org/opensuse/leap:16.0 "$zyp_l" suse '*.rpm' ) &
if [ -n "$gentoo" ] && { [ -z "$only" ] || case ",$only," in *,gentoo,*) true ;; *) false ;; esac; }; then
  (
    command -v node >/dev/null 2>&1 || { echo "gentoo exit=skipped (node is needed)" >> "$work/logs/results.txt"; exit 0; }
    started=$(date +%s)
    node "$root/scripts/gentoo-overlay.mjs" "$version" "$work/overlay" --debs "$pk/ubuntu" > "$work/logs/gentoo-overlay.log" 2>&1
    docker volume create multron-gentoo-binpkgs >/dev/null
    docker rm -f multron-portage-tree >/dev/null 2>&1
    docker create --name multron-portage-tree gentoo/portage:latest /bin/true >/dev/null
    docker run --rm --label multron-package-test=1 --memory 6g --volumes-from multron-portage-tree \
      -v multron-gentoo-binpkgs:/var/cache/binpkgs -e DEB_DIR=/pkg -v "$pk/ubuntu:/pkg:ro" \
      -v "$work/overlay:/overlay:ro" -v "$work/scripts:/s:ro" gentoo/stage3:latest \
      sh /s/linux-package-check.sh /overlay/net-misc/multron-download-manager-bin '*.ebuild' --launch > "$work/logs/gentoo.log" 2>&1
    code=$?
    docker rm -f multron-portage-tree >/dev/null 2>&1
    echo "gentoo exit=$code $(( $(date +%s) - started ))s" >> "$work/logs/results.txt"
    echo "gentoo: $( [ $code -eq 0 ] && echo passed || echo "FAILED, see $work/logs/gentoo.log")"
  ) &
fi
wait

echo
sort "$work/logs/results.txt"
failed=$(grep -cv ' exit=0 \| exit=skipped' "$work/logs/results.txt")
echo
if [ "$failed" -eq 0 ]; then
  echo "All checks passed."
else
  echo "$failed check(s) failed. Logs are in $work/logs."
  exit 1
fi
