#!/usr/bin/env bash
# Construit le paquet Arch/Mainstream OS wroom-<version>-1-x86_64.pkg.tar.zst
# à partir du build release local (binaire + lanceur + icônes + licence).
# Usage : ./packaging/arch/build-pkg.sh [--skip-build] [--install]
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
skip_build=0
install_pkg=0

for arg in "$@"; do
  case "$arg" in
    --skip-build) skip_build=1 ;;
    --install) install_pkg=1 ;;
    -h|--help)
      echo "Usage : $0 [--skip-build] [--install]"
      echo "  --skip-build  réutilise desktop/src-tauri/target/release/wroom déjà compilé"
      echo "  --install     installe le paquet avec pkexec pacman -U"
      exit 0
      ;;
    *) echo "Option inconnue : $arg" >&2; exit 1 ;;
  esac
done

version="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' "$root/desktop/package.json")"

if [[ "$skip_build" -eq 0 ]]; then
  (cd "$root/desktop" && npm run tauri build)
fi

bin="$root/desktop/src-tauri/target/release/wroom"
[[ -x "$bin" ]] || { echo "Binaire release introuvable : $bin" >&2; exit 1; }

work="$(mktemp -d /tmp/wroom-pkg.XXXXXX)"
trap 'rm -rf "$work"' EXIT

stage="$work/stage"
install -Dm755 "$bin" "$stage/usr/bin/wroom"
install -Dm644 "$here/wroom.desktop" "$stage/usr/share/applications/wroom.desktop"
icons="$root/desktop/src-tauri/icons"
install -Dm644 "$icons/32x32.png" "$stage/usr/share/icons/hicolor/32x32/apps/wroom.png"
install -Dm644 "$icons/64x64.png" "$stage/usr/share/icons/hicolor/64x64/apps/wroom.png"
install -Dm644 "$icons/128x128.png" "$stage/usr/share/icons/hicolor/128x128/apps/wroom.png"
install -Dm644 "$icons/128x128@2x.png" "$stage/usr/share/icons/hicolor/256x256/apps/wroom.png"
install -Dm644 "$icons/icon.png" "$stage/usr/share/icons/hicolor/512x512/apps/wroom.png"
install -Dm644 "$root/LICENSE" "$stage/usr/share/licenses/wroom/LICENSE"
install -Dm644 "$root/README.md" "$stage/usr/share/doc/wroom/README.md"

tar -czf "$work/wroom-$version.tar.gz" -C "$stage" .
sha="$(sha256sum "$work/wroom-$version.tar.gz" | awk '{print $1}')"

build="$work/build"
mkdir -p "$build"
cp "$here/PKGBUILD" "$build/PKGBUILD"
cp "$work/wroom-$version.tar.gz" "$build/"
python3 - "$build/PKGBUILD" "$version" "$sha" <<'PY'
import re, sys
path, version, sha = sys.argv[1:4]
text = open(path).read()
text = re.sub(r'^pkgver=.*$', f'pkgver={version}', text, flags=re.M)
text = re.sub(r'^sha256sums=.*$', f"sha256sums=('{sha}')", text, flags=re.M)
open(path, 'w').write(text)
PY

(cd "$build" && makepkg -f --nodeps >/dev/null)
pkg="$(ls "$build"/wroom-"$version"-*.pkg.tar.zst | head -n1)"
out="$root/desktop/src-tauri/target/release/bundle/arch"
mkdir -p "$out"
cp "$pkg" "$out/"
echo "Paquet créé : $out/$(basename "$pkg")"

if [[ "$install_pkg" -eq 1 ]]; then
  pkexec pacman -U --noconfirm "$out/$(basename "$pkg")"
fi
