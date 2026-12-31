#!/usr/bin/env bash
# Builds every Wroom package locally without GitHub Actions:
# Arch package, .deb, .rpm, AppImage, portable tar.gz and SHA256SUMS.txt.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
version="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' "$root/desktop/package.json")"
echo "Construction locale de Wroom $version…"
cd "$root/desktop"
npm run build
cd "$root"
./packaging/arch/build-pkg.sh
cd "$root/desktop"
APPIMAGE_EXTRACT_AND_RUN=1 npx tauri build --bundles deb,rpm,appimage
bundle="$root/desktop/src-tauri/target/release/bundle"
out="$root/dist/local-release/wroom-$version"
rm -rf "$out"
mkdir -p "$out"
cp "$bundle"/arch/wroom-"$version"-1-*.pkg.tar.zst "$out"/
cp "$bundle"/deb/Wroom_"$version"_*.deb "$out"/
cp "$bundle"/rpm/Wroom-"$version"-*.rpm "$out"/
cp "$bundle"/appimage/Wroom_"$version"_*.AppImage "$out"/
tar -czf "$out/wroom-v$version-linux-x86_64.tar.gz" -C "$root/desktop/src-tauri/target/release" wroom
(
  cd "$out"
  python3 - <<'PY'
import hashlib, pathlib
out = pathlib.Path(".")
lines = []
for p in sorted(x for x in out.iterdir() if x.is_file() and x.name not in ("SHA256SUMS.txt", "update-manifest.json", "UPDATE_PUBLIC_KEY.txt")):
    h = hashlib.sha256()
    with p.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    lines.append(f"{h.hexdigest()}  {p.name}")
(out / "SHA256SUMS.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
PY
  sha256sum -c SHA256SUMS.txt
)
"$root/packaging/local/make-manifest.sh" "$version" "$out"
echo "Artefacts locaux prêts : $out"
ls -lh "$out"
