# Identité visuelle Wroom & Action Azero

## Wroom Toon Studio (0.56)

- **`concepts/`** — planches de direction artistique : `wroom-toon-brand-board.png` (mascotte,
  logotype, icône, palette, équipage), `wroom-toon-avatars-sheet.png` (8 avatars) et
  `wroom-toon-ui-preview.png` (thèmes clair/sombre). Sources HTML/CSS/SVG dans le dossier.
- **`src/wroom-avatar.png`** — icône Wroom 1024 px : Wroomy (van-studio toon) sur squircle
  violet, coins transparents. Déclinée en `desktop/src/renderer/assets/logo.png` (512 px),
  `docs/assets/img/wroom-logo.png`, favicons et icônes Tauri `desktop/src-tauri/icons/*`
  (`npx tauri icon branding/src/wroom-avatar.png`).
- **`src/wroom-toon-mascot.png`** — mascotte Wroomy complète, 1024 × 896, fond transparent.
- **Avatars** — `desktop/src/renderer/assets/avatars/a0.png` … `a7.png` (512 px, tuiles studio
  pastel) : Wroomy, Chercheur, Rédacteur, Créatif, Analyste, Développeur, Explorateur,
  Organisateur. Générés depuis `concepts/vehicles.js` (même grammaire que les planches).
- **Palette** : encre `#1B1630`, crème `#F8F3E8`, papier `#FFFBF2`, violet `#6C5CE7`, corail
  `#FF7A59`, moutarde `#FFC857`, menthe `#2EC4B6`, bleu ciel `#5BB8FF`, framboise `#FF5D8F`.
  Thème sombre « Garage nocturne » : `#0F0E18`, surface `#1B1930`, accents `#8F86FF` / `#4FD8C9`.
- Les anciennes sources de la volute d'encre restent dans l'historique Git ; `src/wroom-avatar-source.webp`
  est conservé comme archive de la première identité.

## Action Azero

- `src/action-azero-avatar.svg` — compagnon « complice » Action Azero (renard-robot clin d'œil).
- `src/action-azero-mark.svg` — version simplifiée pour petites tailles (sidebar, favicon).
- Rendus avec `rsvg-convert -w 1024 -h 1024`, déclinés dans `desktop/src/renderer/assets/brand/` :
  `action-azero-logo.png` (512) et `action-azero-mark.png` (128), copies dans `assets/brand/src/`.
