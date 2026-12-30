# Tests E2E Playwright — Wroom

La suite E2E (`desktop/e2e/`) pilote le **vrai bundle renderer** (React, routage, i18n, CSP) dans
Chromium headless, avec le pont Tauri `window.muse` remplacé par un bridge déterministe
(`e2e/helpers.ts`) injecté avant le chargement de l'application. Elle couvre :

- **Studio** : état vide, envoi d'une génération d'image puis d'une vidéo, timeline alimentée par
  les événements `job`, réglages de durée/format.
- **Agent** : route `/agent` → Studio mode Agent, envoi d'un objectif, réponse affichée,
  approbations agent (« 1 heure » → `agent.grantTool` + résolution), approbations Computer Use
  avec aperçu et refus.
- **Connecteurs** : création/test/suppression d'un connecteur webhook (secrets transmis),
  onglet runtime : sauvegardes complètes, chiffrement par mot de passe, restauration, auto-test,
  navigateur piloté (démarrer/pause/reprise/arrêt), voix (TTS, download Piper), tunnel public et
  URL PWA, enregistrement des réglages egress.
- **Espaces** : création, exécution du HTML sandboxé (`iframe srcdoc`), persistance d'état par
  `postMessage` → `space.setState`, partage en édition, mise à jour, historique/restauration,
  suppression.
- **Activité** : filtres (recherche, statut, période), statistiques, export JSON (téléchargement
  Chromium réel, contenu vérifié), export CSV, suppression d'une entrée et effacement complet.
- **PWA mobile** (`e2e/pwa.spec.ts`) : le HTML PWA réel est extrait de `api_server.rs` et servi via
  le routage Playwright ; les endpoints `/v1/*` sont mockés pour tester la connexion par clé,
  l'approbation distante, l'envoi de pièces jointes, le streaming SSE de l'exécution agent,
  les boutons voix (micro/synthèse), et la vue navigateur en direct.
- **Recherche globale** : ouverture depuis la barre latérale, requête `search.global` et
  navigation vers la conversation trouvée.

Les téléchargements Chromium de Wroom (quarantaine des extensions dangereuses) et l'injection du
pont des espaces partagés sont couverts par les tests Rust (`browser.rs`, `api_server.rs`).

## Exécution locale

```bash
cd desktop
npm install
npx playwright install chromium   # ou PLAYWRIGHT_CHROMIUM_PATH=/usr/bin/chromium
npm run build
npm run test:e2e
```

Par défaut, Playwright utilise Chromium système s'il est présent (`/usr/bin/chromium`,
`chromium-browser`, `google-chrome`) ou la variable `PLAYWRIGHT_CHROMIUM_PATH`. En CI, Chromium
Playwright est installé via `npx playwright install --with-deps chromium`.

## Limites

Le bridge Tauri est mocké côté renderer : les commandes Rust réelles sont couvertes par les tests
`cargo test --lib` et par la CI Rust (base, connecteurs, worker, proxy egress, sauvegardes, PWA,
approbations). Le serveur Vite preview sert le bundle statique ; il n'embarque pas le WebView
Tauri ni le serveur API Rust.


## E2E Tauri réel (WebKitWebDriver)

`desktop/e2e-tauri/smoke.mjs` pilote la **vraie WebView Tauri** via `tauri-driver` et
`WebKitWebDriver` (workflow `.github/workflows/tauri-e2e.yml`, Xvfb) : démarrage de
l'application, vérification du titre Wroom, navigation vers l'écran Connecteurs et contrôle du
rendu. Le workflow Playwright reste la suite fonctionnelle complète (rapide, déterministe) ; le
smoke Tauri valide la chaîne WebView/WebDriver réelle.
