#!/usr/bin/env bash
# Removes kss, kssui and kssui's launcher entry and icon (on macOS, the
# application in /Applications and ~/Applications). It never touches your
# store, your key or your settings.
#
#   ./uninstall.sh [--bin-dir DIR] [--dry-run]
#
# Without --bin-dir, the directory is the one holding the kss (or kssui) on PATH.
set -euo pipefail

usage() { echo "usage: uninstall.sh [--bin-dir DIR] [--dry-run]"; }
die() {
  printf 'error: %s\n' "$1" >&2
  exit 1
}

bin_dir=""
dry_run=false
while [ $# -gt 0 ]; do
  case "$1" in
    --bin-dir)
      [ -n "${2:-}" ] || die "--bin-dir needs a directory"
      bin_dir="$2"
      shift
      ;;
    --dry-run) dry_run=true ;;
    -h | --help)
      usage
      exit 0
      ;;
    *) die "unknown argument: $1" ;;
  esac
  shift
done

if [ -z "$bin_dir" ]; then
  found="$(command -v kss || command -v kssui || true)"
  [ -n "$found" ] || die "neither kss nor kssui is on PATH: say where they are with --bin-dir DIR"
  bin_dir="$(dirname "$found")"
fi
[ -d "$bin_dir" ] || die "$bin_dir: no such directory"

# cargo keeps its own record of what it installed, so let it do the removing.
if [ "$(cd "$bin_dir" && pwd -P)" = "$(cd "${CARGO_HOME:-$HOME/.cargo}/bin" 2> /dev/null && pwd -P)" ]; then
  die "$bin_dir belongs to cargo: run 'cargo uninstall keepsecretssafe kssui', then this with --bin-dir for any other copy"
fi

data="${XDG_DATA_HOME:-$HOME/.local/share}"
files=(
  "$bin_dir/kss"
  "$bin_dir/kssui"
  "$data/applications/kssui.desktop"
  "$data/icons/kssui.png"
  "$data/icons/hicolor/128x128/apps/kssui.png"
)

# Do not leave an unlock agent holding the key after kss has gone.
if [ "$dry_run" = false ] && [ -x "$bin_dir/kss" ]; then
  "$bin_dir/kss" lock > /dev/null 2>&1 || echo "note: could not lock the store; if it was unlocked, it locks on its timer"
fi

removed=0
for f in "${files[@]}"; do
  [ -f "$f" ] || [ -L "$f" ] || continue
  if [ "$dry_run" = true ]; then
    echo "would remove $f"
  else
    rm -- "$f"
    echo "removed $f"
  fi
  removed=$((removed + 1))
done

# KSS_APPS_DIR stands in for /Applications in the tests.
for apps in "${KSS_APPS_DIR:-/Applications}" "$HOME/Applications"; do
  app="$apps/Keep Secrets Safe.app"
  [ -d "$app" ] || continue
  # Checked before dry run, so that it says what a real run would do.
  if [ ! -w "$apps" ] || [ ! -w "$app/Contents" ]; then
    echo "note: $app belongs to another account and is left as it is"
    continue
  fi
  if [ "$dry_run" = true ]; then
    echo "would remove $app"
  else
    rm -rf -- "$app"
    echo "removed $app"
  fi
  removed=$((removed + 1))
done

[ "$removed" -gt 0 ] || echo "nothing to remove in $bin_dir"

# So that the desktop does not go on listing an icon that has gone.
hicolor="$data/icons/hicolor"
if [ "$dry_run" = false ] && [ -d "$hicolor" ]; then
  touch "$hicolor"
  if [ -f "$hicolor/icon-theme.cache" ] && command -v gtk-update-icon-cache > /dev/null; then
    gtk-update-icon-cache -f -t -q "$hicolor" || echo "note: could not rebuild the icon cache in $hicolor"
  fi
fi

cat << MSG

Kept: your store (${KSS_STORE:-$data/keepsecretssafe}), your key and settings
(${XDG_CONFIG_HOME:-$HOME/.config}/keepsecretssafe).
A git-backed store has a pre-commit hook that runs kss, so commits there will
fail until kss is installed again or the hook is removed.
If kssui is still running, quit it.
MSG
