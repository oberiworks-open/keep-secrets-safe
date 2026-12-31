#!/usr/bin/env bash
# Installs what building kssui needs on an Ubuntu or macOS runner: Tauri's
# system libraries (macOS has its own), the wasm32 target, and Trunk. Trunk is a pinned release whose
# checksum is checked here, so a changed download fails the build instead of
# running. (Trunk itself fetches Tailwind, wasm-bindgen and wasm-opt, at the
# versions Trunk.toml and Cargo.lock name.)
set -euo pipefail

TRUNK_VERSION=0.21.14

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)
    target=x86_64-unknown-linux-musl
    sha=a67f4054b249fe9acc5fabc25de1aebf19783aca3ad6ff64bf34d7da44d0ea20
    ;;
  Linux-aarch64)
    target=aarch64-unknown-linux-musl
    sha=e8e2a2bb423ce6702ab9f4f02f8c9ae99d790f0301f7634e986b2dd8706019cc
    ;;
  Darwin-x86_64)
    target=x86_64-apple-darwin
    sha=f1ba0e3bbe24e0ae219c6d22c33e24e2825c1608dd27c2556e323495110f1a95
    ;;
  Darwin-arm64)
    target=aarch64-apple-darwin
    sha=764e299dd50d89442a4e96a236349f57961984b701e74d3dbdb39cd1c9f5101e
    ;;
  *)
    echo "install-kssui-build-deps: unsupported machine $(uname -s) $(uname -m)" >&2
    exit 1
    ;;
esac

if [ "$(uname -s)" = Linux ]; then
  sudo apt-get update
  sudo apt-get install -y --no-install-recommends \
    build-essential curl pkg-config \
    libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev \
    libayatana-appindicator3-dev librsvg2-dev
fi

rustup target add wasm32-unknown-unknown

tmp="$(mktemp -d)"
curl -fsSL \
  "https://github.com/trunk-rs/trunk/releases/download/v${TRUNK_VERSION}/trunk-${target}.tar.gz" \
  -o "$tmp/trunk.tar.gz"
if ! echo "$sha  $tmp/trunk.tar.gz" | shasum -a 256 --check --status; then
  echo "install-kssui-build-deps: the trunk download does not match its pinned checksum" >&2
  exit 1
fi
sudo tar -xzf "$tmp/trunk.tar.gz" -C /usr/local/bin trunk
trunk --version
