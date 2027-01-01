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
  les boutons voix (micro/synthèse), la vue navigateur en direct, la file d'attente hors ligne,
  le glisser-déposer et l'approbation depuis une notification push.
- **Recherche globale** : ouverture depuis la barre latérale, requête `search.global` et
  navigation vers la conversation trouvée.
- **Palette de commandes & accessibilité** (`e2e/features.spec.ts`) : Ctrl+K, filtrage/navigation
  clavier, exécution de commandes (sauvegarde), lien d'évitement.
- **Diagnostics** : santé complète, auto-test, export/import de clé de récupération, historique
  workspace (diff + restauration), point d'ancrage d'audit, export d'usage, réparation depuis
  sauvegarde.
- **Santé & performance 0.47** (`e2e/health47.spec.ts`) : score de santé, contrôles détaillés,
  métriques processus/démarrage, répartition du stockage, optimisation + VACUUM, analyse puis
  nettoyage des caches et benchmark local.
- **Média pro 0.48** (`e2e/mediapro48.spec.ts`) : retouche (auto-niveaux, luminosité, format),
  upscale ×3, format réseau social Instagram Reels, traitement par lot avec preset, animation
  image→vidéo (mouvement, personnage, format TikTok) et profils personnages + preset vidéo
  YouTube dans le composeur.
- **Organisation & création 0.49** (`e2e/org49.spec.ts`) : promptothèque (enregistrement,
  favori, utilisation, suppression), tri de la Bibliothèque, vue enregistrée (sauvegarde,
  application, suppression) et réutilisation du prompt d'un média.
- **Storyboard éditable & Activité** : modification/réordonnancement/ajout de scènes avant
  lancement, export d'ancrage d'audit et d'usage JSON/CSV.
- **Timeline vidéo** : ajout/undo/redo/réordonnancement de segments, génération de vignettes de
  keyframes (`video.frames`) et mixage de plusieurs pistes audio (`video.timeline`).
- **Bibliothèque 0.32** (`e2e/local32.spec.ts`) : collections, tags, métadonnées EXIF, édition
  d'image, détection/nettoyage des doublons, comparaison côte à côte et export ZIP.
- **Agent/accessibilité/mémoire/automatisations 0.32** : reprise d'un run échoué, clone jusqu'à un
  message, taille du texte + contraste élevé, aide raccourcis `?`, recherche/export/nettoyage
  mémoire, test à blanc et historique d'automatisations.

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
l'application, vérification du titre Wroom et parcours des écrans Studio, Connecteurs, Espaces,
Activité, Diagnostics, Objectifs, Automatisations, Bibliothèque et Studio.

`desktop/e2e-tauri/interactive.mjs` exécute ensuite un parcours interactif complet dans la vraie
application avec un **serveur LLM local mocké** (`mock-llm.mjs`, API Ollama) : configuration du
fournisseur, test de connexion, création d'un espace, sauvegarde vérifiée/restauration, run agent
déclenché par l'API avec **approbation d'outil `run_shell`** dans la WebView, vérification du
résultat et du journal d'audit, recherche FTS, diagnostics, auto-test, `/v1/health` et page PWA.
La CI lance les deux scripts contre le binaire release WebKitGTK réel.
