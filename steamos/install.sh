#!/bin/bash
# Installs Minitoring for the current user of SteamOS. Nothing outside the home folder is touched.
#   ./install.sh            install, or update
#   ./install.sh --remove   remove; the settings stay
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
bin="$HOME/.local/bin"
unit="$HOME/.config/systemd/user/minitoring.service"
entry="$HOME/.local/share/applications/minitoring-settings.desktop"
icon="$HOME/.local/share/icons/hicolor/64x64/apps/minitoring.png"
config="$HOME/.config/minitoring/config.toml"

if [ "${1:-}" = --remove ]; then
    systemctl --user disable --now minitoring.service || true
    rm -f "$bin/minitoring-linux" "$bin/minitoring-settings" "$unit" "$entry" "$icon"
    systemctl --user daemon-reload
    echo "Removed. The settings are still in ~/.config/minitoring."
    exit
fi

# next to this file in a release, or built from the source
built="$here"
picture="$here/minitoring.png"
if [ ! -x "$built/minitoring-linux" ]; then
    built="$here/../target/release"
    picture="$here/../assets/minitoring-64.png"
fi
if [ ! -x "$built/minitoring-linux" ] || [ ! -x "$built/minitoring-settings" ]; then
    echo "Build it first: cargo build --release -p minitoring-linux -p minitoring-settings" >&2
    exit 1
fi
install -Dm755 "$built/minitoring-settings" "$bin/minitoring-settings"
install -Dm755 "$built/minitoring-linux" "$bin/minitoring-linux"
install -Dm644 "$here/minitoring.service" "$unit"
install -Dm644 "$picture" "$icon"
mkdir -p "$(dirname "$entry")"
# from the menu it also brings the overlay back after Quit
cat > "$entry" <<EOF
[Desktop Entry]
Type=Application
Name=Minitoring
Comment=FPS and hardware monitoring for games
Comment[ru]=Мониторинг FPS и железа для игр
Exec=sh -c 'systemctl --user start minitoring.service; exec "\$HOME/.local/bin/minitoring-settings"'
Icon=minitoring
Categories=System;Monitor;
StartupWMClass=minitoring-settings
EOF
systemctl --user daemon-reload
# switched off in the settings: an update doesn't switch it on again
if grep -qs '^autostart = false' "$config"; then
    systemctl --user disable minitoring.service
else
    systemctl --user enable minitoring.service
fi
systemctl --user restart minitoring.service
echo "Minitoring is running. The settings open with a click on the icon next to the clock."
