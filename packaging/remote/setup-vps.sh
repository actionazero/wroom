#!/usr/bin/env bash
# Installe Wroom comme runtime permanent sur un VPS Arch Linux (fenêtre masquée dans Xvfb).
set -euo pipefail
pkg="${1:-}"
if [[ "$(id -u)" -ne 0 ]]; then echo "Lancez ce script avec sudo." >&2; exit 1; fi
if [[ -z "$pkg" || ! -f "$pkg" ]]; then echo "Usage: sudo $0 /chemin/wroom-<version>-1-x86_64.pkg.tar.zst" >&2; exit 1; fi
pacman -Syu --needed --noconfirm xorg-server-xvfb chromium bubblewrap python tesseract tesseract-data-fra espeak-ng ffmpeg
if pacman -Q wroom >/dev/null 2>&1; then
  old_ver="$(pacman -Q wroom | awk '{print $2}')"
  old_pkg="/var/cache/pacman/pkg/wroom-${old_ver}-x86_64.pkg.tar.zst"
  if [[ -f "$old_pkg" ]]; then
    install -d -m 0750 /var/lib/wroom
    install -m 0640 "$old_pkg" /var/lib/wroom/previous.pkg.tar.zst
  fi
fi
pacman -U --noconfirm "$pkg"
cat >/etc/systemd/system/wroom-vps.service <<'UNIT'
[Unit]
Description=Wroom agent runtime (background in Xvfb)
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=/usr/bin/xvfb-run -a /usr/bin/wroom --background
Restart=on-failure
RestartSec=5
Environment=WROOM_BACKGROUND=1

[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload
systemctl enable --now wroom-vps.service
echo "Wroom VPS actif. Tunnel SSH local : ssh -L 47821:127.0.0.1:47821 $(logname 2>/dev/null || echo user)@<serveur>"
echo "Puis ouvrez http://127.0.0.1:47821/app ou l'interface locale pour activer l'API et créer une clé staff."
