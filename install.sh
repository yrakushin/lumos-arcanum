#!/bin/sh
set -eu

repo="yrakushin/lumos-arcanum"
version="${LUMOS_VERSION:-v0.1.1}"
os="$(uname -s)"
arch="$(uname -m)"

case "$os-$arch" in
  Darwin-arm64) asset="lumos-arcanum-macos-arm64" ;;
  *)
    echo "No prebuilt binary for $os $arch. Install Rust and run: cargo run --release -- install" >&2
    exit 1
    ;;
esac

tmpdir="$(mktemp -d)"
trap 'rm -rf "$tmpdir"' EXIT

url="https://github.com/$repo/releases/download/$version/$asset"
echo "Downloading Lumos Arcanum $version..."
curl -fsSL "$url" -o "$tmpdir/lumos-arcanum"
chmod +x "$tmpdir/lumos-arcanum"
"$tmpdir/lumos-arcanum" install
