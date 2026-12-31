# Identité visuelle Wroom & Action Azero

Sources et rendus :

- `src/wroom-avatar.png` — logo Wroom : volute d'encre noire sur tuile blanche arrondie (rendu 1024 px, fond transparent hors coins arrondis).
  - Source d'origine : `src/wroom-avatar-source.webp` (image 1600 px générée dans Wroom), recadrée sur la volute puis centrée sur une tuile blanche aux coins arrondis.
  - Déclinaisons : `desktop/src/renderer/assets/logo.png` (512 px, sidebar/avatar/PWA) et `desktop/src-tauri/icons/*` (PNG 32→512, ICO, ICNS, logos Windows/Store, générés avec `npx tauri icon branding/src/wroom-avatar.png`).
- `src/action-azero-avatar.svg` — compagnon « complice » Action Azero (renard-robot clin d'œil).
- `src/action-azero-mark.svg` — version simplifiée pour petites tailles (sidebar, favicon).

Les fichiers Action Azero sont rendus avec `rsvg-convert -w 1024 -h 1024`, puis déclinés :

- Action Azero : `desktop/src/renderer/assets/brand/action-azero-logo.png` (512) et `action-azero-mark.png` (128).

Les copies des sources sont aussi dans `desktop/src/renderer/assets/brand/src/`.
