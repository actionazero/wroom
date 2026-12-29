# Identité visuelle Wroom & Action Azero

Sources vectorielles originales (SVG) et rendus 1024 px :

- `src/wroom-avatar.svg` — mascotte Wroom : petit esprit/robot lumineux (avatar d'application).
- `src/action-azero-avatar.svg` — compagnon « complice » Action Azero (renard-robot clin d'œil).
- `src/action-azero-mark.svg` — version simplifiée pour petites tailles (sidebar, favicon).

Les fichiers sont rendus avec `rsvg-convert -w 1024 -h 1024`, puis déclinés :

- Wroom : `desktop/src/renderer/assets/logo.png`, `desktop/src-tauri/icons/*` (PNG 32→512, ICO, ICNS, logos Windows/Store).
- Action Azero : `desktop/src/renderer/assets/brand/action-azero-logo.png` (512) et `action-azero-mark.png` (128).

Les copies des sources sont aussi dans `desktop/src/renderer/assets/brand/src/`.
