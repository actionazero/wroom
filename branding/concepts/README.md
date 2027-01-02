# Wroom Toon Studio — planches de concept (direction 0.56)

Préfiguration de la direction artistique « Wroom Toon Studio » : mascotte van-studio Wroomy,
équipage de 8 avatars toon et thème clair/sombre « Atelier papier / Garage nocturne ».

Cette direction est intégrée dans Wroom 0.56.0 : logo/icônes, avatars, tokens CSS clair/sombre
et contrôles toon (boutons, pilules, cartes, barre latérale).

| Planche | Rendu | Source |
| --- | --- | --- |
| 01 — Marque & mascotte | `wroom-toon-brand-board.png` | `wroom-toon-brand-board.html` |
| 02 — Avatars & rôles | `wroom-toon-avatars-sheet.png` | `wroom-toon-avatars-sheet.html` |
| 03 — Aperçu UI clair / sombre | `wroom-toon-ui-preview.png` | `wroom-toon-ui-preview.html` |

Les personnages vectoriels sont générés par `vehicles.js` (`window.WROOM_TOON`, rôle →
couleurs, accessoire, visage) et réutilisés dans les trois planches ainsi que pour les assets de
l'application (`desktop/src/renderer/assets/logo.png` et `avatars/a0..a7.png`). Les sources HTML se
rendent avec Chromium (Playwright) en 1920 × 1080, polices Be Vietnam Pro locales.

## Direction

- **Mascotte** : Wroomy, van rétro indigo/crème, jantes violettes, visage expressif,
  accessoires créatifs sur le toit et volute d'encre historique en emblème.
- **Avatars** : Chercheur (menthe), Rédacteur (corail), Créatif (moutarde), Analyste (bleu
  ciel), Développeur (vert), Explorateur (bleu roi), Organisateur (violet) + Wroomy.
- **Palette** : encre `#1B1630`, crème `#F8F3E8`, papier `#FFFBF2`, violet `#6C5CE7`,
  corail `#FF7A59`, moutarde `#FFC857`, menthe `#2EC4B6`, bleu ciel `#5BB8FF`,
  framboise `#FF5D8F`.
- **UI** : cartes 20–30 px, contours encre 2 px, ombres décalées, boutons satinés, deux
  accents maximum par écran ; thème sombre « garage nocturne » indigo/violet/corail.

> Note : ces planches sont une préfiguration **vectorielle 2D** (le service de génération
> d'images était indisponible — credential invalide). Les rendus toon 3D finaux (volumes
> ronds, matériaux satinés, éclairage studio) seront produits à partir de cette grammaire
> une fois la direction validée.
