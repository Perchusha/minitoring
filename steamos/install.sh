#!/bin/bash
# Installs Minitoring for the current user of SteamOS. Nothing outside the home folder is touched.
#   ./steamos/install.sh            install, or update
#   ./steamos/install.sh --remove   remove; the settings stay
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
bin="$HOME/.local/bin/minitoring-linux"
unit="$HOME/.config/systemd/user/minitoring.service"

if [ "${1:-}" = --remove ]; then
    systemctl --user disable --now minitoring.service || true
    rm -f "$bin" "$unit"
    systemctl --user daemon-reload
    echo "Removed. The settings are still in ~/.config/minitoring."
    exit
fi

built="$here/../target/release/minitoring-linux"
if [ ! -x "$built" ]; then
    echo "Build it first: cargo build --release -p minitoring-linux" >&2
    exit 1
fi
install -Dm755 "$built" "$bin"
install -Dm644 "$here/minitoring.service" "$unit"
systemctl --user daemon-reload
systemctl --user enable minitoring.service
systemctl --user restart minitoring.service
echo "Minitoring is running. Settings: ~/.config/minitoring/config.toml"
