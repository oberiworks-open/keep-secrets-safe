#!/usr/bin/env bash
# Puts kss and kssui, built from the same source, into the one release archive,
# with the release notes and the uninstall script.
#
#   scripts/package-release.sh VERSION ARCH KSS-BINARY KSSUI-BINARY OUT-DIR
#
# Writes OUT-DIR/keepsecretssafe-VERSION-ARCH-linux.tar.gz and its .sha256.
# Everything in the archive is under a keepsecretssafe-VERSION/ directory.
set -euo pipefail

usage="usage: package-release.sh VERSION ARCH KSS-BINARY KSSUI-BINARY OUT-DIR"
version="${1:?$usage}"
arch="${2:?$usage}"
kss="${3:?$usage}"
kssui="${4:?$usage}"
out="${5:?$usage}"
root="$(cd "$(dirname "$0")/.." && pwd)"

stage="$(mktemp -d)"
trap 'rm -r "$stage"' EXIT
name="keepsecretssafe-${version}"
dir="$stage/$name"
mkdir -p "$dir" "$out"

install -m 755 "$kss" "$dir/kss"
install -m 755 "$kssui" "$dir/kssui"
install -m 755 "$root/scripts/install.sh" "$root/scripts/uninstall.sh" "$dir/"
install -m 644 "$root/LICENSE" "$root/NOTICE" "$root/README.md" "$root/RELEASE_NOTES.md" \
  "$root/kssui/packaging/kssui.desktop" "$dir/"
install -m 644 "$root/kssui/icons/128x128.png" "$dir/kssui.png"

archive="${name}-${arch}-linux.tar.gz"
tar -czf "$out/$archive" -C "$stage" "$name"
(cd "$out" && sha256sum "$archive" > "$archive.sha256")
cat "$out/$archive.sha256"
