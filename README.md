<div align="center">

<img src="docs/assets/img/wroom-logo.png" width="96" alt="Logo Wroom">

# Wroom

**Votre studio IA, en local.**  
Images · Vidéos · Discussion multi-modèles · Agent autonome · Connecteurs Meta

[![Site officiel](https://img.shields.io/badge/site-actionazero.github.io%2Fwroom-7c6cff?style=flat-square)](https://actionazero.github.io/wroom/)
[![Documentation](https://img.shields.io/badge/documentation-FR%20%2F%20EN-8b7bff?style=flat-square)](https://actionazero.github.io/wroom/documentation/)
[![Licence MIT](https://img.shields.io/badge/licence-MIT-5be0b4?style=flat-square)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.56.0-ffb16e?style=flat-square)](desktop/package.json)
[![Plateforme](https://img.shields.io/badge/Linux-x86__64-17142b?style=flat-square)](#téléchargements)

[**Site vitrine**](https://actionazero.github.io/wroom/) · [**Documentation (FR)**](https://actionazero.github.io/wroom/documentation/) · [**Docs (EN)**](https://actionazero.github.io/wroom/en/documentation/) · [**Téléchargements**](https://github.com/actionazero/wroom/releases) · [**Signaler un bug**](https://github.com/actionazero/wroom/issues)

</div>

![Wroom — Studio créatif en mode Auto](docs/assets/screens/studio.webp)

**Wroom** est une application de bureau **local-first** (Tauri 2 + Rust + React) pour créer des images et des vidéos, discuter avec plusieurs modèles, organiser une bibliothèque média pro, publier sur Instagram et Facebook, et déléguer des tâches à un agent autonome. Elle n'impose aucun service : vous choisissez vos fournisseurs, vos clés restent dans le trousseau système et vos données vivent sur votre machine.

- Interface **française** (par défaut) et **anglaise**, thèmes **sombre / clair / système**.
- Licence **MIT** — © 2026 Action Azero.
- Site officiel & documentation complète : **https://actionazero.github.io/wroom/** (sources dans [`docs/`](docs/), déployé par [`.github/workflows/pages.yml`](.github/workflows/pages.yml)).

## Aperçu

| Bibliothèque média pro | Agent autonome | Publication Instagram / Facebook |
| :---: | :---: | :---: |
| ![Bibliothèque Wroom](docs/assets/screens/library.webp) | ![Agent Wroom](docs/assets/screens/agent.webp) | ![Publier sur Instagram](docs/assets/screens/publish.webp) |
| **Connecteurs Meta & outils** | **Santé & diagnostics** | **Fournisseurs & modèles** |
| ![Connecteurs Wroom](docs/assets/screens/connectors.webp) | ![Diagnostics Wroom](docs/assets/screens/diagnostics.webp) | ![Fournisseurs Wroom](docs/assets/screens/providers.webp) |

![Mission Control & Inbox Wroom](docs/assets/screens/mission.webp)

![Objectifs orchestrés & capacités Sentinel Wroom](docs/assets/screens/goals.webp)

![Compétences auto-apprises & apprentissage continu Wroom](docs/assets/screens/skills.webp)

![Équipe d'agents spécialisés & orchestration parallèle Wroom](docs/assets/screens/team.webp)

![Évaluations & rejeu Wroom](docs/assets/screens/evals.webp)

![Coffre de connexions Wroom](docs/assets/screens/vault.webp)

![Wroom Toon Studio — mascotte, avatars et palette](branding/concepts/wroom-toon-brand-board.png)

## Fonctionnalités clés

- **Studio créatif** — modes **Auto**, **Images**, **Vidéo**, **Discuter** et **Agent** dans un composeur unique. Génération d'images (texte ou référence, personnages, presets sociaux, promptothèque), vidéos de 4–10 s jusqu'à 30 s selon le modèle (480p/720p/1080p, 16:9, 9:16, 1:1), storyboard multi-scènes, prolongation par étapes, streaming et comparateur de deux modèles.
- **Bibliothèque média pro** — stockage dans `~/Pictures/Wroom/AAAA/MM/`, filtres, collections, tags, favoris, tri, vues enregistrées, recherche par prompt, corbeille, doublons SHA-256, EXIF, comparaison, export ZIP. Édition d'image (Transformer, Retouche, **upscale Lanczos ×2–×4**, 10 formats sociaux), animation image → vidéo, timeline vidéo multi-pistes, sous-titres Whisper, audio et voix off.
- **Agent autonome** — plan, appels d'outils, approbations fines (une fois / tâche / site / toujours), checkpoints et reprise, RAG local, mémoire, profils d'agents spécialisés, sous-agents partageant mémoire et procédures, mode plan, sources citées, sessions par projet, export Markdown. Outils : fichiers, sandbox bubblewrap shell/Python, web, navigateur Chromium/CDP, documents PDF/DOCX/XLSX/PPTX, OCR, voix locale, connecteurs et MCP.
- **Agent multimédia & vision (0.50)** — outils natifs `generate_image`, `generate_video`, `edit_image` (retouche, upscale, formats sociaux), `media_job_status`, `library_search` et `library_publish` (approbation requise). Les captures navigateur, Computer Use et les médias générés/édités sont joints au modèle multimodal (jusqu'à 4 images, redimensionnées et compressées) avec repli texte automatique pour les modèles sans vision ; les checkpoints ne stockent jamais le base64.
- **Mission Control & Inbox (0.50)** — nouvel écran **Mission** : missions actives avec plan coché, derniers appels d'outils, durée, tokens et coût ; arrêt et ouverture dans l'Agent ; **Inbox** actionnable (approbations avec portées une fois / tâche / site / toujours, résultats, échecs, suggestions « Confier à l'agent ») ; lancement rapide de campagnes, brief du matin ou tri de Bibliothèque ; aperçu des derniers médias et du navigateur piloté.
- **Objectifs orchestrés & Sentinel (0.51)** — décomposition d'un objectif en **tâches DAG** (planification IA ou édition manuelle, dépendances validées sans cycle), orchestration **manuelle ou automatique** en arrière-plan (application ou service 24/7) avec session continue, résultats des dépendances transmis, pause/reprise, réessai et reprise après crash rattachée à la tâche. **Capacités Sentinel** : pré-autorisation bornée par outil et site, quota d'utilisations et expiration, révocation immédiate, audit signé. Les achats et paiements restent toujours soumis à approbation humaine.
- **Compétences & apprentissage continu (0.52)** — après une mission réussie avec au moins deux outils, Wroom extrait automatiquement une **procédure réutilisable** (source Auto / Apprise / Manuel, version, activation, statistiques d'usage et de réussite, détail des instructions). Le code des procédures est injecté dans le prompt système, trié par usage ; les compétences désactivées sont exclues des prompts et outils. L'Inbox Mission signale les compétences apprises et ouvre directement Connecteurs › Outils & skills. Les **sous-agents** héritent de la mémoire, des préférences, de la position et des procédures, et appliquent les mêmes politiques et capacités Sentinel que l'agent principal.
- **Équipe d'agents & parallélisme (0.53)** — **profils d'agents spécialisés** persistants (nom, rôle, instructions, fournisseur/modèle, outils autorisés, étapes max, couleur, activation) avec modèles prédéfinis Chercheur / Rédacteur / Créatif / Analyste / Développeur. Les tâches DAG peuvent être assignées à un profil (proposé par le planificateur IA ou choisi dans l'éditeur de plan) : le profil impose ses instructions, son modèle, ses outils et sa limite d'étapes, et son badge apparaît dans Objectifs et Mission Control. Les branches indépendantes du DAG s'exécutent en parallèle (2 tâches par défaut, réglable de 1 à 4).
- **Évaluations, rejeu & briefing audio (0.54)** — onglet **Activité › Évaluations** : scénarios de test (prompt, outils attendus/interdits, texte attendu, profil d'agent, fournisseur/modèle), lancement réel avec vérification automatique par critères, KPI (taux de réussite, coût, durée), résultats détaillés et **rejeu** d'exécution. **Briefing audio** généré depuis Mission Control (résumé des objectifs/activités, script parlé, synthèse Piper ou espeak-ng, lecture et transcription). **Notes vocales entrantes** Telegram et WhatsApp transcrites localement (ffmpeg + whisper.cpp) avant traitement par l'agent.
- **Coffre de connexions (0.55)** — **Connecteurs › Coffre** : tous les secrets de connexion (connecteurs, jetons OAuth, en-têtes et variables MCP, clés API des fournisseurs, webhooks) sont centralisés dans `~/.config/wroom/connections-vault.json`, chiffré en **AES-256-GCM** avec métadonnées (création, mise à jour, dernière utilisation, nombre d'utilisations). Deux modes : **déverrouillage automatique** par le trousseau système (service 24/7) ou **phrase secrète** (clé maîtresse chiffrée par **Argon2id**, verrouillage manuel, verrouillage automatique après inactivité, déverrouillage explicite). Rotation/révocation d'un secret, vérification d'intégrité, export/import chiffré, migration transparente des anciennes entrées du trousseau et de `secrets.json`. Le secret d'audit et les clés SQLCipher restent dans une zone système déverrouillée au démarrage ; le worker isolé n'accède qu'aux secrets de la portée de son connecteur (`connector:<id>` / `mcp:<id>`) et refuse explicitement les accès hors portée ou coffre verrouillé.
- **Identité Wroom Toon Studio (0.56)** — nouvelle mascotte **Wroomy** (van-studio rétro toon, logo et icônes d'application), **8 avatars toon** (Wroomy, Chercheur, Rédacteur, Créatif, Analyste, Développeur, Explorateur, Organisateur) pour les comptes, employés, profils et l'agent, et thème complet **« Atelier papier »** (clair) / **« Garage nocturne »** (sombre) : palette crème/indigo/violet/corail/moutarde/menthe, cartes et boutons à contour encre avec ombres décalées, pastilles et contrôles toon. Planches de concept et sources dans `branding/concepts/`. Accessibilité (contrastes, contraste élevé, réduction des animations) conservée.
- **Connecteurs Meta** — **Instagram** (profil, médias, publication photo/Reels), **Facebook Page** (post, statistiques, publication photo/vidéo en multipart local), **Meta Ads** (insights et campagnes en lecture seule), **WhatsApp Business** (envoi + webhook entrant signé). Publication directe depuis la Bibliothèque avec légende éditable, URL publique temporaire (1 h) pour Instagram, conversion JPEG/Reels automatique et audit `publish`.
- **Autres connecteurs** — e-mail SMTP/IMAP (OAuth2 Google/Microsoft), calendrier (ICS, CalDAV, Google, Microsoft), Telegram, Discord, Slack, webhooks, GitHub, Notion, RSS, HubSpot, Xero, Google Drive, Dropbox, Stripe, PayPal, Poppy, VM SSH, HTTP personnalisé/OpenAPI et serveurs MCP (HTTP + stdio).
- **Mémoire, compétences, voix & rappels** — préférences, intérêts, souvenirs et position modifiables ou effaçables (Réglages › Mémoire), réflexion automatique, apprentissage continu de procédures, équipe d'agents spécialisés, briefing audio et notes vocales transcrites localement, embeddings Ollama avec repli mots-clés. Rappels en langage naturel (« rappelle-moi demain à 10 h », « dans 30 minutes », « lundi 9 h », dates ISO, répétition daily/weekly), automatisations intervalle / quotidien / cron / RSS / webhook / e-mail / calendrier, objectifs DAG orchestrés, heartbeat et service 24/7.
- **Local-first & sécurité** — aucun serveur Wroom ; **coffre de connexions chiffré AES-256-GCM** (trousseau système ou phrase secrète Argon2id, verrouillage automatique, accès par portée, repli `vault.key` 600) ; `agent.db` et workspace chiffrés en continu avec **SQLCipher AES-256** ; coffre volontaire et clé de récupération ; audit signé HMAC-SHA256 avec points d'ancrage ; anti-SSRF, proxy egress L4/L7 avec DNS pinning ; anti-injection FR/EN ; capacités **Sentinel** bornées (quota + expiration) et garde-fou achats ; worker connecteurs isolé ; sauvegardes vérifiées SHA-256 et restauration live ; Computer Use Wayland désactivé par défaut ; mises à jour signées **Ed25519**.
- **Santé & performances** — écran Diagnostics avec **score /100** et neuf contrôles, optimisation (`ANALYZE`, `PRAGMA optimize`, checkpoint WAL), `VACUUM`, nettoyage sécurisé des caches en deux temps, benchmark local, métriques processus/démarrage/commandes IPC lentes, index SQLite v10 et `GET /v1/health` enrichi.
- **API locale, MCP & PWA** — REST et MCP sur `127.0.0.1:47821` avec clés `wsk_…` (portées `read` / `staff`), PWA mobile installable (`/app`) avec file hors ligne, approbations à distance et notifications Web Push, déploiement Docker/VPS et kit agent (`agent-kit/wroom`).

## Téléchargements

Les paquets Linux x86_64 sont publiés dans les [GitHub Releases](https://github.com/actionazero/wroom/releases) (workflow `.github/workflows/release.yml` à chaque tag `v*`), avec `SHA256SUMS.txt` :

| Format | Distributions | Installation |
| --- | --- | --- |
| **Arch** `.pkg.tar.zst` | Arch Linux / Mainstream OS | `./packaging/arch/build-pkg.sh --install` (build local + `pkexec pacman -U`) |
| **Debian** `.deb` | Debian, Ubuntu, Linux Mint… | `sudo apt install ./Wroom_0.56.0_amd64.deb` |
| **Fedora** `.rpm` | Fedora, RHEL, Rocky, Alma, openSUSE | `sudo dnf install ./Wroom-0.56.0-1.x86_64.rpm` |
| **AppImage** | Toutes distributions x86_64 | `chmod +x Wroom_0.56.0_amd64.AppImage && ./Wroom_0.56.0_amd64.AppImage` |
| **Archive** `.tar.gz` | Toutes distributions x86_64 | `tar -xzf wroom-v0.56.0-linux-x86_64.tar.gz && ./wroom` |

Construire tous les paquets localement (Arch, `.deb`, `.rpm`, AppImage, archive, `SHA256SUMS.txt`, manifeste signé) :

```bash
./packaging/local/build-all.sh
# → dist/local-release/wroom-0.56.0/
```

Guide détaillé (prérequis, compilation, chemins de données, mises à jour) : [Installation & mise en route](https://actionazero.github.io/wroom/documentation/#installation).

## Documentation

- **Site & guide complet** : [Français](https://actionazero.github.io/wroom/documentation/) · [English](https://actionazero.github.io/wroom/en/documentation/)
- **Références dans le dépôt** : [`docs/AGENT.md`](docs/AGENT.md) (plateforme agent, outils, connecteurs, MCP, audit) · [`docs/COMPUTER_USE.md`](docs/COMPUTER_USE.md) (Wayland, outils, sécurité) · [`docs/E2E.md`](docs/E2E.md) (tests Playwright et WebDriver Tauri).
- **Pages du site** : [`docs/index.html`](docs/index.html) (FR), [`docs/en/index.html`](docs/en/index.html) (EN), [`docs/documentation/index.html`](docs/documentation/index.html) (FR), [`docs/en/documentation/index.html`](docs/en/documentation/index.html) (EN). Vérification locale : `node scripts/check-site.mjs`.

## Développement & tests

```bash
cd desktop
npm install
npm run tauri dev             # lancement en développement
npm run tauri build           # binaire + paquets Tauri
npm test                      # tests UI / i18n / logique (Vitest)
npm run build && npm run test:e2e   # E2E Playwright (app réelle + PWA)
cd src-tauri && cargo test --lib     # tests Rust
```

CI locale complète (sans GitHub) : `./scripts/check-all.sh` (fmt, clippy, tests Rust, typecheck, Vitest, build, Playwright, shellcheck, smoke + E2E Tauri WebDriver réels). CI GitHub Actions : `.github/workflows/ci.yml`, `release.yml`, `docker.yml`, `tauri-e2e.yml` et `pages.yml`.

Prérequis principaux : WebKitGTK 4.1, GTK 3, libsoup 3, librsvg, openssl, `base-devel`, Rust, Node.js 22, npm ; Ollama (chat local), `ffmpeg` + GStreamer (vidéo), `bubblewrap` + `python3` (agent), `chromium` (navigateur piloté), `tesseract` (OCR), `whisper-cpp` / Piper / `espeak-ng` (voix), `cloudflared` ou Tailscale (tunnel). Voir [Installation](https://actionazero.github.io/wroom/documentation/#installation).

## Structure

```text
wroom/
├── docs/                         # Site GitHub Pages (HTML/CSS/JS, FR + EN, captures) + docs/AGENT.md, COMPUTER_USE.md, E2E.md
├── scripts/check-site.mjs        # Vérification des liens, ancres et assets du site
├── .github/workflows/pages.yml   # Workflow GitHub Actions Pages
├── agent-kit/wroom/              # Skill agent (SKILL.md + références)
├── branding/                     # Sources SVG/PNG des avatars Wroom & Action Azero
├── packaging/                    # Arch, AppImage/deb/rpm, Docker, Flatpak, VPS, manifeste signé
└── desktop/
    ├── src/renderer/             # UI React (Studio, Bibliothèque, Agent, Connecteurs, Diagnostics…)
    ├── src/shared/               # Types, règles partagées, i18n FR/EN
    ├── e2e/                      # Tests Playwright
    └── src-tauri/                # Backend Rust (moteur, agent, connecteurs, API, chiffrement…)
```

## Licence

Wroom est distribué sous **licence MIT** — © 2026 Action Azero. Voir [`LICENSE`](LICENSE).
