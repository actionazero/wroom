#!/usr/bin/env bash
# Validates the Flatpak manifest and builds/installs the local Flatpak when flatpak-builder is available.
# Usage: packaging/flatpak/build-local.sh [--check]
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
manifest="$root/packaging/flatpak/app.wroom.Wroom.yml"
mode="${1:-build}"
fail() { echo "Flatpak: $*" >&2; exit 1; }

[[ -f "$manifest" ]] || fail "manifeste introuvable : $manifest"
grep -q '^app-id: app\.wroom\.Wroom$' "$manifest" || fail "app-id manquant ou invalide"
grep -q '^runtime: org\.gnome\.Platform$' "$manifest" || fail "runtime GNOME Platform manquant"
grep -q '^command: wroom$' "$manifest" || fail "command: wroom manquant"
grep -q 'install -Dm755 desktop/src-tauri/target/release/wroom /app/bin/wroom' "$manifest" || fail "commande d'installation binaire manquante"
grep -q 'path: \.\./\.\.' "$manifest" || fail "source locale manquante"
python3 - "$root" <<'PY'
import pathlib, sys, xml.etree.ElementTree as ET
root = pathlib.Path(sys.argv[1])
ET.parse(root / "packaging/flatpak/app.wroom.Wroom.metainfo.xml")
desktop = (root / "packaging/flatpak/app.wroom.Wroom.desktop").read_text(encoding="utf-8")
for needle in ("[Desktop Entry]", "Exec=wroom", "Type=Application"):
    if needle not in desktop:
        raise SystemExit(f"Flatpak desktop file: {needle!r} manquant")
logo = root / "desktop/src/renderer/assets/logo.png"
if not logo.is_file():
    raise SystemExit("Flatpak: logo introuvable")
print("Flatpak: manifeste, metainfo, desktop et icône validés")
PY

if [[ "$mode" == "--check" ]]; then
  exit 0
fi

command -v flatpak >/dev/null 2>&1 || fail "flatpak absent (pacman -S flatpak)"
if ! command -v flatpak-builder >/dev/null 2>&1; then
  fail "flatpak-builder absent (pacman -S flatpak-builder) — validation seule effectuée ; installez aussi org.gnome.Sdk//48 et org.gnome.Platform//48 (flatpak install flathub org.gnome.Sdk//48 org.gnome.Platform//48)"
fi
flatpak-builder --user --install-deps-from=flathub --force-clean \
  --repo="$root/dist/flatpak-repo" \
  "$root/dist/flatpak-build" "$manifest"
flatpak build-bundle "$root/dist/flatpak-repo" "$root/dist/local-release/wroom.flatpak" app.wroom.Wroom
echo "Flatpak local prêt : $root/dist/local-release/wroom.flatpak"
