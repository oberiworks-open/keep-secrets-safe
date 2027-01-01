#!/usr/bin/env bash
# Installs kss and kssui from the release archive. On Linux, with kssui's
# launcher entry and icon, which is also what gives its window an icon in the
# dock. On macOS, kss on your PATH and "Keep Secrets Safe" in /Applications, or
# in ~/Applications for an account that cannot write there.
#
#   ./install.sh [--bin-dir DIR]
#
# Without --bin-dir: over the kss already on PATH, else ~/.local/bin.
set -euo pipefail

usage() { echo "usage: install.sh [--bin-dir DIR]"; }
die() {
  printf 'error: %s\n' "$1" >&2
  exit 1
}

bin_dir=""
while [ $# -gt 0 ]; do
  case "$1" in
    --bin-dir)
      [ -n "${2:-}" ] || die "--bin-dir needs a directory"
      bin_dir="$2"
      shift
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *) die "unknown argument: $1" ;;
  esac
  shift
done

here="$(cd "$(dirname "$0")" && pwd)"
# The macOS archive holds kssui as an application.
app="Keep Secrets Safe.app"
if [ -d "$here/$app" ]; then
  needed=(kss "$app/Contents/MacOS/kssui")
else
  needed=(kss kssui kssui.desktop kssui.png)
fi
for f in "${needed[@]}"; do
  [ -f "$here/$f" ] || die "$f is not beside this script: run it from the unpacked release archive"
done

if [ -z "$bin_dir" ]; then
  found="$(command -v kss || true)"
  cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
  if [ -n "$found" ] && [ "$(dirname "$found")" != "$cargo_bin" ]; then
    bin_dir="$(dirname "$found")"
  else
    bin_dir="$HOME/.local/bin"
  fi
fi
mkdir -p "$bin_dir"
bin_dir="$(cd "$bin_dir" && pwd)"
# These would need escaping in the launcher entry.
case "$bin_dir" in
  *[\"\\\$\`%]*) die "$bin_dir: cannot write a launcher entry for a directory with that character in its name" ;;
esac

data="${XDG_DATA_HOME:-$HOME/.local/share}"

# An agent started by the old kss would keep running; make it start afresh.
if [ -x "$bin_dir/kss" ]; then
  "$bin_dir/kss" lock > /dev/null 2>&1 || true
fi

if [ -d "$here/$app" ]; then
  install -m 755 "$here/kss" "$bin_dir/"
  # /Applications is the folder Finder shows as Applications, but only
  # administrators can write it, and only the owner can replace a copy there.
  # KSS_APPS_DIR stands in for it in the tests.
  shared="${KSS_APPS_DIR:-/Applications}"
  apps="$HOME/Applications"
  if [ -w "$shared" ] && { [ ! -e "$shared/$app" ] || [ -w "$shared/$app/Contents" ]; }; then
    apps="$shared"
  elif [ -e "$shared/$app" ]; then
    echo "note: $shared/$app belongs to another account and is left as it is"
  fi
  mkdir -p "$apps"
  rm -rf "${apps:?}/$app"
  cp -R "$here/$app" "$apps/"
  # Earlier versions installed here; two copies would be easy to confuse.
  if [ "$apps" != "$HOME/Applications" ] && [ -d "$HOME/Applications/$app" ]; then
    rm -rf "${HOME:?}/Applications/$app"
    echo "Removed the older copy in $HOME/Applications."
  fi
  echo "Installed kss in $bin_dir and Keep Secrets Safe in $apps."
  # Finder's sidebar does not show this folder, so say how to find the app.
  if [ "$apps" = "$HOME/Applications" ]; then
    echo "Open it with Spotlight (Command-Space), or from the Applications folder in your home folder."
  fi
  echo "If Keep Secrets Safe is running, quit it and open it again."
  echo "Downloaded with a browser? macOS will not open it until you run:"
  echo "  xattr -dr com.apple.quarantine \"$apps/$app\" \"$bin_dir/kss\""
  case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *) echo "note: $bin_dir is not on your PATH" ;;
  esac
  exit 0
fi

install -m 755 "$here/kss" "$here/kssui" "$bin_dir/"
mkdir -p "$data/applications" "$data/icons/hicolor/128x128/apps"
install -m 644 "$here/kssui.png" "$data/icons/hicolor/128x128/apps/kssui.png"
# The full path: the desktop session's PATH need not include bin_dir.
while IFS= read -r line; do
  case "$line" in
    Exec=kssui*) line="Exec=\"$bin_dir/kssui\"${line#Exec=kssui}" ;;
  esac
  printf '%s\n' "$line"
done < "$here/kssui.desktop" > "$data/applications/kssui.desktop"

# An icon cache older than an icon makes the desktop miss it: GTK believes the
# cache unless the theme's own directory is newer, which adding a file further
# down does not make it.
hicolor="$data/icons/hicolor"
if [ -d "$hicolor" ]; then
  touch "$hicolor"
  if [ -f "$hicolor/icon-theme.cache" ] && command -v gtk-update-icon-cache > /dev/null; then
    gtk-update-icon-cache -f -t -q "$hicolor" || echo "note: could not rebuild the icon cache in $hicolor"
  fi
fi

echo "Installed kss and kssui in $bin_dir, and Keep Secrets Safe in your launcher."
echo "If kssui is running, quit it and start it again."
case ":$PATH:" in
  *":$bin_dir:"*) ;;
  *) echo "note: $bin_dir is not on your PATH" ;;
esac
