#!/usr/bin/env bash
# Checks docs/install.sh against a made-up release on disk.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

case "$(uname -s)" in Darwin) os=macos ;; *) os=linux ;; esac
case "$(uname -m)" in arm64 | aarch64) arch=aarch64 ;; *) arch=x86_64 ;; esac

name="keepsecretssafe-9.9.9-${arch}-${os}.tar.gz"
pkg="$work/pkg/keepsecretssafe-9.9.9"
out="$work/releases/download/v9.9.9"
mkdir -p "$pkg" "$out"
for s in install uninstall; do
  printf '#!/bin/sh\necho "%sed $*"\n' "$s" > "$pkg/$s.sh"
  chmod +x "$pkg/$s.sh"
done
tar -czf "$out/$name" -C "$work/pkg" keepsecretssafe-9.9.9
if command -v sha256sum > /dev/null; then
  (cd "$out" && sha256sum "$name" > "$name.sha256")
else
  (cd "$out" && shasum -a 256 "$name" > "$name.sha256")
fi

fail() {
  echo "FAIL: $1" >&2
  exit 1
}
# Piped, as it is when fetched with curl.
run() { KSS_RELEASES_URL="file://$work/releases" bash -s -- "$@" < "$root/docs/install.sh" 2>&1; }

got="$(run --version v9.9.9 --bin-dir "/tmp/a b")" || fail "install failed: $got"
[[ $got == *"installed --bin-dir /tmp/a b"* ]] || fail "install.sh not run with its arguments: $got"

got="$(run --version 9.9.9 --uninstall --dry-run)" || fail "uninstall failed: $got"
[[ $got == *"uninstalled --dry-run"* ]] || fail "uninstall.sh not run: $got"

if got="$(run --version 1.0.0)"; then fail "a missing release was accepted"; fi
[[ $got == *"has no download"* ]] || fail "unclear message: $got"

echo tampered >> "$out/$name"
if got="$(run --version 9.9.9)"; then fail "a bad checksum was accepted"; fi
[[ $got == *"does not match"* ]] || fail "unclear message: $got"
[[ $got != *installed* ]] || fail "installed despite a bad checksum"

echo "install-curl: ok"
