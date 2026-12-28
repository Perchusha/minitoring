#!/bin/bash
# Builds the overlay and packs it, with its installer, into dist/Minitoring-SteamOS.tar.gz.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
# keeps the builder's user name out of the program
sep=$(printf '\x1f')
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~${sep}--remap-path-prefix=$root=minitoring"
cargo build --release --locked -p minitoring-linux -p minitoring-settings --target-dir target/package

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
to="$tmp/minitoring-steamos"
install -Dm755 target/package/release/minitoring-linux "$to/minitoring-linux"
install -m755 target/package/release/minitoring-settings "$to/minitoring-settings"
install -m644 assets/minitoring-64.png "$to/minitoring.png"
install -m755 steamos/install.sh "$to/install.sh"
install -m644 steamos/minitoring.service "$to/minitoring.service"
install -Dm644 LICENSE "$to/licenses/Minitoring-MIT.txt"
install -m644 assets/fonts/OFL.txt "$to/licenses/NotoSans-OFL.txt"
install -m644 assets/THIRD-PARTY-SteamOS.txt "$to/licenses/THIRD-PARTY.txt"

mkdir -p dist
tar -C "$tmp" --owner=0 --group=0 --numeric-owner --sort=name -czf dist/Minitoring-SteamOS.tar.gz minitoring-steamos
ls -l dist/Minitoring-SteamOS.tar.gz
