#!/usr/bin/env bash
# Automatic Wroom update for VPS/Docker hosts.
# Usage: auto-update.sh [--check-only] [--channel stable]
# Downloads the latest release manifest (GitHub Releases API or WROOM_UPDATE_MANIFEST_URL),
# verifies the SHA-256 of the Arch package, installs it and restarts wroom-vps.service.
set -euo pipefail

check_only=0
manifest_url="${WROOM_UPDATE_MANIFEST_URL:-https://api.github.com/repos/actionazero/wroom/releases/latest}"
for arg in "$@"; do
  case "$arg" in
    --check-only) check_only=1 ;;
    --manifest) shift; manifest_url="${1:-$manifest_url}" ;;
    -h|--help) echo "Usage: $0 [--check-only] [--manifest URL]"; exit 0 ;;
  esac
done

tmp="$(mktemp -d /tmp/wroom-update.XXXXXX)"
trap 'rm -rf "$tmp"' EXIT
manifest="$tmp/manifest.json"
curl -fsSL --max-time 30 "$manifest_url" -o "$manifest"

# GitHub Releases API uses assets[]; a generic manifest may use url/sha256.
python3 - "$manifest" "$tmp" <<'PY'
import json, sys
m = json.load(open(sys.argv[1]))
out = sys.argv[2]
if isinstance(m.get("assets"), list):
    for a in m["assets"]:
        n = a.get("name", "")
        if n.endswith(".pkg.tar.zst"):
            open(out + "/url", "w").write(a["browser_download_url"])
            open(out + "/sha", "w").write((a.get("digest") or "").removeprefix("sha256:") or a.get("sha256", ""))
            open(out + "/name", "w").write(n)
            break
else:
    open(out + "/url", "w").write(m.get("url", ""))
    open(out + "/sha", "w").write(m.get("sha256", ""))
    open(out + "/name", "w").write(m.get("name", "wroom-update.pkg.tar.zst"))
PY
url="$(cat "$tmp/url")"
expected="$(cat "$tmp/sha")"
name="$(cat "$tmp/name")"
[[ -n "$url" && -n "$expected" ]] || { echo "Manifeste incomplet (url/sha256)." >&2; exit 1; }

pkg="$tmp/$name"
curl -fsSL --max-time 300 "$url" -o "$pkg"
actual="$(sha256sum "$pkg" | awk '{print $1}')"
[[ "$actual" == "$expected" ]] || { echo "SHA-256 invalide pour $name" >&2; exit 1; }
echo "Mise à jour prête : $name ($actual)"
if [[ "$check_only" -eq 1 ]]; then exit 0; fi

# Save the currently installed package as a rollback point before upgrading.
if pacman -Q wroom >/dev/null 2>&1; then
  old_ver="$(pacman -Q wroom | awk '{print $2}')"
  old_pkg="/var/cache/pacman/pkg/wroom-${old_ver}-x86_64.pkg.tar.zst"
  if [[ -f "$old_pkg" ]]; then
    install -d -m 0750 /var/lib/wroom
    install -m 0640 "$old_pkg" /var/lib/wroom/previous.pkg.tar.zst
  fi
fi

# Install (packaging/remote/systemd/wroom-update.service runs as root, so no pkexec needed there).
if [[ "$(id -u)" -eq 0 ]]; then
  pacman -U --noconfirm "$pkg"
  systemctl restart wroom-vps.service 2>/dev/null || systemctl restart wroom.service 2>/dev/null || true
else
  pkexec pacman -U --noconfirm "$pkg"
  systemctl --user restart wroom.service 2>/dev/null || true
fi
echo "Wroom mis à jour."
