#!/usr/bin/env bash
# Tests the install, uninstall and packaging scripts in a throwaway home.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -r "$work"' EXIT

failures=0
check() {
  local name="$1"
  shift
  if "$@"; then
    printf 'ok   %s\n' "$name"
  else
    printf 'FAIL %s\n' "$name"
    failures=$((failures + 1))
  fi
}
gone() { [ ! -e "$1" ]; }

printf '#!/bin/sh\nexit 0\n' > "$work/fake"
"$root/scripts/package-release.sh" 1.2.3 x86_64 "$work/fake" "$work/fake" "$work/out" > /dev/null
(cd "$work/out" && sha256sum -c --quiet ./*.sha256)
mkdir "$work/unpacked"
tar -xzf "$work/out/keepsecretssafe-1.2.3-x86_64-linux.tar.gz" -C "$work/unpacked"
bundle="$work/unpacked/keepsecretssafe-1.2.3"
for f in kss kssui install.sh uninstall.sh RELEASE_NOTES.md LICENSE NOTICE README.md kssui.desktop kssui.png; do
  check "the bundle holds $f" test -f "$bundle/$f"
done

KSS_OS=macos "$root/scripts/package-release.sh" 1.2.3 aarch64 "$work/fake" - "$work/mac" > /dev/null
mac_files="$(tar -tzf "$work/mac/keepsecretssafe-1.2.3-aarch64-macos.tar.gz")"
in_mac() { grep -qx "keepsecretssafe-1.2.3/$1" <<< "$mac_files"; }
not_in_mac() { ! in_mac "$1"; }
check "the macOS bundle holds kss" in_mac kss
check "and not the Linux install script" not_in_mac install.sh

home="$work/home"
bin="$home/bin"
share="$home/.local/share"
mkdir -p "$bin" "$share/applications" "$share/keepsecretssafe" "$home/.config/keepsecretssafe"
install_fake() {
  cp "$bundle/kss" "$bundle/kssui" "$bin/"
  cp "$bundle/kssui.desktop" "$share/applications/"
  touch "$share/keepsecretssafe/a.age" "$home/.config/keepsecretssafe/identity" "$bin/other"
}
run() {
  env -u XDG_DATA_HOME -u XDG_CONFIG_HOME -u KSS_STORE -u CARGO_HOME \
    HOME="$home" PATH="$bin:/usr/bin:/bin" "$bundle/uninstall.sh" "$@" > /dev/null
}

install_fake
run --dry-run
check "a dry run removes nothing" test -f "$bin/kss"

run
check "kss is found on PATH and removed" gone "$bin/kss"
check "kssui is removed" gone "$bin/kssui"
check "the launcher entry is removed" gone "$share/applications/kssui.desktop"
check "the store is kept" test -f "$share/keepsecretssafe/a.age"
check "the key is kept" test -f "$home/.config/keepsecretssafe/identity"
check "other programs are kept" test -f "$bin/other"
check "running it again is fine" run --bin-dir "$bin"

runi() {
  env -u XDG_DATA_HOME -u CARGO_HOME HOME="$home" PATH="/usr/bin:/bin" "$bundle/install.sh" "$@" > /dev/null
}
entry="$share/applications/kssui.desktop"
# A cache from before kssui, as another application's installer leaves behind.
hicolor="$share/icons/hicolor"
mkdir -p "$hicolor/128x128/apps"
touch "$hicolor/128x128/apps/other.png"
if command -v gtk-update-icon-cache > /dev/null; then
  gtk-update-icon-cache -f -t -q "$hicolor"
else
  touch "$hicolor/icon-theme.cache"
fi
touch -d '2020-01-01' "$hicolor/icon-theme.cache" "$hicolor"
# GTK ignores a cache older than the theme directory; a rebuilt one lists kssui.
cache_sees_kssui() {
  [ "$hicolor" -nt "$hicolor/icon-theme.cache" ] || grep -qa kssui "$hicolor/icon-theme.cache"
}

check "install with nothing on PATH works" runi
check "a stale icon cache does not hide the icon" cache_sees_kssui
check "it installs to ~/.local/bin" test -x "$home/.local/bin/kssui"
check "the launcher runs that copy" grep -qx "Exec=\"$home/.local/bin/kssui\"" "$entry"
check "so does the panel action" grep -qx "Exec=\"$home/.local/bin/kssui\" --panel" "$entry"
check "the icon is installed" test -f "$share/icons/hicolor/128x128/apps/kssui.png"
check "install takes a directory" runi --bin-dir "$bin"
check "and installs there" test -x "$bin/kss"
run --bin-dir "$bin"
check "uninstall removes the icon" gone "$share/icons/hicolor/128x128/apps/kssui.png"

mkdir -p "$home/.cargo/bin"
touch "$home/.cargo/bin/kss"
refused() { ! run --bin-dir "$home/.cargo/bin" 2> /dev/null; }
check "cargo's copy is left to cargo" refused
check "and is still there" test -f "$home/.cargo/bin/kss"

[ "$failures" -eq 0 ]
