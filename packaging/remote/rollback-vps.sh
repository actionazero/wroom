#!/usr/bin/env bash
# Rollback Wroom on a VPS/Docker host to the previously installed Arch package.
# Usage: rollback-vps.sh [--package /path/to/wroom-<old>.pkg.tar.zst]
set -euo pipefail

previous="/var/lib/wroom/previous.pkg.tar.zst"
pkg="$previous"
for arg in "$@"; do
  case "$arg" in
    --package)
      shift
      pkg="${1:-}"
      ;;
    -h|--help)
      echo "Usage: $0 [--package /chemin/wroom-<version>.pkg.tar.zst]"
      exit 0
      ;;
    *)
      echo "Argument inconnu : $arg" >&2
      exit 2
      ;;
  esac
done

if [[ "$(id -u)" -ne 0 ]]; then
  echo "Lancez ce script avec sudo ou root." >&2
  exit 1
fi

if [[ ! -f "$pkg" ]]; then
  echo "Aucun paquet précédent trouvé ($pkg)." >&2
  echo "Passez --package /chemin/vers/wroom-<ancienne-version>.pkg.tar.zst." >&2
  exit 1
fi

if [[ -f "$pkg.sha256" ]]; then
  expected="$(awk '{print $1}' "$pkg.sha256")"
  actual="$(sha256sum "$pkg" | awk '{print $1}')"
  if [[ "$expected" != "$actual" ]]; then
    echo "SHA-256 invalide pour $pkg" >&2
    exit 1
  fi
fi

# Preserve the currently installed package as the new rollback point when available.
if pacman -Q wroom >/dev/null 2>&1; then
  current_ver="$(pacman -Q wroom | awk '{print $2}')"
  current_pkg="/var/cache/pacman/pkg/wroom-${current_ver}-x86_64.pkg.tar.zst"
  if [[ -f "$current_pkg" && "$current_pkg" != "$pkg" ]]; then
    install -d -m 0750 /var/lib/wroom
    install -m 0640 "$current_pkg" "$previous.next"
    mv -f "$previous.next" "$previous"
  fi
fi

pacman -U --noconfirm "$pkg"
systemctl restart wroom-vps.service 2>/dev/null || systemctl restart wroom.service 2>/dev/null || true
systemctl is-active wroom-vps.service 2>/dev/null || systemctl is-active wroom.service 2>/dev/null || true
echo "Rollback effectué : $(pacman -Q wroom 2>/dev/null || echo 'wroom réinstallé')."
