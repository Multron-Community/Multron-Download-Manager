#!/bin/sh
# Installs a built .deb or .rpm in a clean container of the distribution it is meant for and
# fails when one of its programs needs a library that the distribution does not provide.
#   sh scripts/linux-package-check.sh <folder> '<pattern>'      e.g. pkg '*.rpm'
set -eu

dir=$1
pattern=$2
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

if command -v zypper >/dev/null 2>&1; then
  zypper --non-interactive --gpg-auto-import-keys install --allow-unsigned-rpm "$pkg"
  name=$(rpm -qp --qf '%{NAME}' "$pkg")
  files=$(rpm -ql "$name")
elif command -v dnf >/dev/null 2>&1; then
  dnf install -y "$pkg"
  name=$(rpm -qp --qf '%{NAME}' "$pkg")
  files=$(rpm -ql "$name")
elif command -v apt-get >/dev/null 2>&1; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update
  apt-get install -y "$pkg"
  name=$(dpkg-deb -f "$pkg" Package)
  files=$(dpkg -L "$name")
else
  echo "::error::no supported package manager in this container"
  exit 1
fi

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
  checked=$((checked + 1))
  out=$(list_libs "$f" 2>&1 || true)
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
