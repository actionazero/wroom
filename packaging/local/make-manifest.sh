#!/usr/bin/env bash
# Builds a signed local update manifest for the Arch package in a release folder.
# Usage: packaging/local/make-manifest.sh <version> <release-dir>
# The Ed25519 private key lives in ${XDG_CONFIG_HOME:-$HOME/.config}/wroom/update-signing-key.pem (mode 600).
set -euo pipefail
version="${1:?version requise}"
out="${2:?dossier de release requis}"
out="$(cd "$out" && pwd)"
key_dir="${XDG_CONFIG_HOME:-$HOME/.config}/wroom"
key="$key_dir/update-signing-key.pem"
mkdir -p "$key_dir"
chmod 700 "$key_dir"
if [[ ! -f "$key" ]]; then
  openssl genpkey -algorithm ED25519 -out "$key" >/dev/null 2>&1
  chmod 600 "$key"
fi
pkg="$(find "$out" -maxdepth 1 -name "wroom-${version}-1-*.pkg.tar.zst" -print -quit)"
if [[ -z "$pkg" || ! -f "$pkg" ]]; then
  echo "Paquet Arch introuvable dans $out" >&2
  exit 1
fi
sha="$(sha256sum "$pkg" | awk '{print $1}')"
bytes="$(stat -c %s "$pkg")"
pub_hex="$(openssl pkey -in "$key" -pubout -outform DER 2>/dev/null | tail -c 32 | od -An -tx1 -v | tr -d ' \n')"
tmp_dir="$(mktemp -d /tmp/wroom-manifest.XXXXXX)"
trap 'rm -rf "$tmp_dir"' EXIT
printf '%s\n%s' "$version" "$sha" > "$tmp_dir/payload.bin"
openssl pkeyutl -sign -inkey "$key" -rawin -in "$tmp_dir/payload.bin" -out "$tmp_dir/sig.bin" >/dev/null 2>&1
sig_hex="$(od -An -tx1 -v "$tmp_dir/sig.bin" | tr -d ' \n')"
if [[ ${#sig_hex} -ne 128 ]]; then
  echo "Signature Ed25519 invalide (${#sig_hex} caractères hex)" >&2
  exit 1
fi
manifest="$out/update-manifest.json"
python3 - "$manifest" "$version" "$sha" "$bytes" "$pkg" "$sig_hex" <<'PY'
import json, sys
path, version, sha, nbytes, pkg, sig = sys.argv[1:7]
data = {
    "version": version,
    "url": "file://" + pkg,
    "sha256": sha,
    "bytes": int(nbytes),
    "signature": sig,
    "notes": f"Mise à jour locale signée Wroom {version}",
    "page": None,
}
with open(path, "w", encoding="utf-8") as f:
    json.dump(data, f, ensure_ascii=False, indent=2)
PY
printf '%s\n' "$pub_hex" > "$out/UPDATE_PUBLIC_KEY.txt"
chmod 644 "$manifest" "$out/UPDATE_PUBLIC_KEY.txt"
echo "Manifeste signé : $manifest"
echo "Clé publique Ed25519 (à épingler dans Réglages › Mises à jour) : $pub_hex"
