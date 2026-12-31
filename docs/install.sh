#!/usr/bin/env bash
# Installs the latest released kss and kssui on Linux or macOS:
#
#   curl -fsSL https://oberiworks-open.github.io/keep-secrets-safe/install.sh | bash
#   curl -fsSL .../install.sh | bash -s -- [--version X.Y.Z] [--bin-dir DIR]
#   curl -fsSL .../install.sh | bash -s -- --uninstall [--dry-run]
#
# It downloads the release archive for this machine, checks its SHA-256 and
# runs the install.sh (or uninstall.sh) inside it. Your store and key are
# never touched.
set -euo pipefail

releases="${KSS_RELEASES_URL:-https://github.com/oberiworks-open/keep-secrets-safe/releases}"
tmp=""

die() {
  printf 'error: %s\n' "$1" >&2
  exit 1
}

# Everything is in main, called on the last line, so that a download cut off
# half way runs nothing.
main() {
  local version="" script=install.sh os arch name latest
  local pass=()
  while [ $# -gt 0 ]; do
    case "$1" in
      --version)
        [ -n "${2:-}" ] || die "--version needs a version, such as 0.15.0"
        version="${2#v}"
        shift
        ;;
      --bin-dir)
        [ -n "${2:-}" ] || die "--bin-dir needs a directory"
        pass+=("$1" "$2")
        shift
        ;;
      --dry-run) pass+=("$1") ;;
      --uninstall) script=uninstall.sh ;;
      *) die "unknown argument: $1" ;;
    esac
    shift
  done

  case "$(uname -s)" in
    Linux) os=linux ;;
    Darwin) os=macos ;;
    *) die "Keep Secrets Safe runs on Linux and macOS, not $(uname -s)" ;;
  esac
  case "$(uname -m)" in
    x86_64 | amd64) arch=x86_64 ;;
    arm64 | aarch64) arch=aarch64 ;;
    *) die "there is no download for $(uname -m) processors" ;;
  esac
  command -v curl > /dev/null || die "curl is needed"

  if [ -z "$version" ]; then
    # releases/latest redirects to the newest release's tag, with no API limit.
    latest="$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$releases/latest")" ||
      die "could not reach $releases"
    version="${latest##*/v}"
    case "$version" in
      "" | *[!0-9.]*) die "could not work out the latest version from $latest" ;;
    esac
  fi

  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  name="keepsecretssafe-${version}-${arch}-${os}.tar.gz"
  echo "Downloading $name"
  curl -fsSL -o "$tmp/$name" "$releases/download/v${version}/$name" ||
    die "release ${version} has no download for ${os} on ${arch}: see $releases"
  curl -fsSL -o "$tmp/$name.sha256" "$releases/download/v${version}/$name.sha256" ||
    die "release ${version} has no checksum for $name"
  if command -v sha256sum > /dev/null; then
    (cd "$tmp" && sha256sum -c "$name.sha256" > /dev/null) || die "$name does not match its checksum"
  else
    (cd "$tmp" && shasum -a 256 -c "$name.sha256" > /dev/null) || die "$name does not match its checksum"
  fi
  tar -xzf "$tmp/$name" -C "$tmp"
  "$tmp/keepsecretssafe-${version}/$script" ${pass[@]+"${pass[@]}"}
}

main "$@"
