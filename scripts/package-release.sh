#!/usr/bin/env bash
# Puts kss and kssui, built from the same source, into the one release archive,
# with the release notes and the uninstall script.
#
#   scripts/package-release.sh VERSION ARCH KSS-BINARY KSSUI-BINARY OUT-DIR
#
# Writes OUT-DIR/keepsecretssafe-VERSION-ARCH-linux.tar.gz and its .sha256.
# With KSS_OS=macos the archive is ...-ARCH-macos.tar.gz, and kssui is in
# "Keep Secrets Safe.app" with a kss of its own beside it. On a Mac the app is
# signed ad hoc, which Apple silicon needs; it is not notarised.
# Everything in the archive is under a keepsecretssafe-VERSION/ directory.
set -euo pipefail

usage="usage: package-release.sh VERSION ARCH KSS-BINARY KSSUI-BINARY OUT-DIR"
version="${1:?$usage}"
arch="${2:?$usage}"
kss="${3:?$usage}"
kssui="${4:?$usage}"
out="${5:?$usage}"
os="${KSS_OS:-linux}"
case "$os" in
  linux | macos) ;;
  *)
    echo "error: KSS_OS must be linux or macos, not $os" >&2
    exit 1
    ;;
esac
root="$(cd "$(dirname "$0")/.." && pwd)"

stage="$(mktemp -d)"
trap 'rm -r "$stage"' EXIT
name="keepsecretssafe-${version}"
dir="$stage/$name"
mkdir -p "$dir" "$out"

install -m 755 "$kss" "$dir/kss"
install -m 644 "$root/LICENSE" "$root/NOTICE" "$root/README.md" "$root/RELEASE_NOTES.md" "$dir/"
install -m 755 "$root/scripts/install.sh" "$root/scripts/uninstall.sh" "$dir/"
if [ "$os" = linux ]; then
  install -m 755 "$kssui" "$dir/kssui"
  install -m 644 "$root/kssui/packaging/kssui.desktop" "$dir/"
  install -m 644 "$root/kssui/icons/128x128.png" "$dir/kssui.png"
else
  app="$dir/Keep Secrets Safe.app/Contents"
  mkdir -p "$app/MacOS" "$app/Resources"
  install -m 755 "$kss" "$app/MacOS/kss"
  install -m 755 "$kssui" "$app/MacOS/kssui"
  install -m 644 "$root/kssui/icons/icon.icns" "$app/Resources/icon.icns"
  sed "s/@VERSION@/$version/g" "$root/kssui/packaging/Info.plist" > "$app/Info.plist"
  if command -v codesign > /dev/null; then
    codesign --force --sign - "$app/MacOS/kss"
    codesign --force --sign - "$dir/Keep Secrets Safe.app"
  fi
fi

archive="${name}-${arch}-${os}.tar.gz"
tar -czf "$out/$archive" -C "$stage" "$name"
# macOS has shasum; not every version has sha256sum.
if command -v sha256sum > /dev/null; then
  (cd "$out" && sha256sum "$archive" > "$archive.sha256")
else
  (cd "$out" && shasum -a 256 "$archive" > "$archive.sha256")
fi
cat "$out/$archive.sha256"
