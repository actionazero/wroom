#!/usr/bin/env bash
# Déploiement automatisé vers un VPS Arch Linux (SSH + paquet Arch + service + auto-update).
# Variables : VPS_HOST (requis), VPS_USER (défaut root), VPS_PORT (défaut 22), VPS_SSH_KEY (optionnel),
#             WROOM_PKG (défaut : dernier paquet du bundle arch).
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
host="${VPS_HOST:?VPS_HOST requis}"
user="${VPS_USER:-root}"
port="${VPS_PORT:-22}"
pkg="${WROOM_PKG:-$(find "$root/desktop/src-tauri/target/release/bundle/arch" -maxdepth 1 -name 'wroom-*.pkg.tar.zst' -printf '%T@ %p\n' 2>/dev/null | sort -nr | head -n1 | cut -d' ' -f2-)}"
[[ -n "$pkg" && -f "$pkg" ]] || { echo "Paquet Arch introuvable (WROOM_PKG)." >&2; exit 1; }
ssh_opts=(-p "$port" -o StrictHostKeyChecking=accept-new -o ConnectTimeout=15)
scp_opts=(-P "$port" -o StrictHostKeyChecking=accept-new)
if [[ -n "${VPS_SSH_KEY:-}" ]]; then ssh_opts+=(-i "$VPS_SSH_KEY"); scp_opts+=(-i "$VPS_SSH_KEY"); fi
echo "Déploiement de $(basename "$pkg") vers ${user}@${host}…"
remote="/tmp/wroom-deploy-$$"
# shellcheck disable=SC2029
ssh "${ssh_opts[@]}" "${user}@${host}" "mkdir -p '$remote'"
scp "${scp_opts[@]}" "$pkg" "${root}/packaging/remote/setup-vps.sh" "${root}/packaging/remote/auto-update.sh" "${root}/packaging/remote/rollback-vps.sh" "${user}@${host}:${remote}/"
scp "${scp_opts[@]}" "${root}/packaging/remote/systemd/wroom-update.service" "${root}/packaging/remote/systemd/wroom-update.timer" "${user}@${host}:${remote}/"
# shellcheck disable=SC2029
ssh "${ssh_opts[@]}" "${user}@${host}" "set -euo pipefail
  SUDO=''; if [[ \$(id -u) -ne 0 ]]; then SUDO='sudo'; fi
  \$SUDO bash '${remote}/setup-vps.sh' '${remote}/$(basename "$pkg")'
  \$SUDO install -m755 '${remote}/auto-update.sh' /usr/local/bin/wroom-auto-update.sh
  \$SUDO install -m755 '${remote}/rollback-vps.sh' /usr/local/bin/wroom-rollback.sh
  \$SUDO install -m644 '${remote}/wroom-update.service' /etc/systemd/system/wroom-update.service
  \$SUDO install -m644 '${remote}/wroom-update.timer' /etc/systemd/system/wroom-update.timer
  \$SUDO systemctl daemon-reload
  \$SUDO systemctl enable --now wroom-update.timer
  rm -rf '${remote}'
  systemctl is-active wroom-vps.service"
echo "Déploiement VPS terminé et service actif."
