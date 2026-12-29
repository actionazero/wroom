# Wroom 0.4.1

**Wroom** est une application de bureau locale-first (Tauri 2 + Rust + React) pour générer des images et des vidéos, discuter avec des IA et faire travailler des employés IA (identité, mémoire, compétences). Elle ne dépend d'aucun service imposé : vous choisissez vos propres fournisseurs.

- Interface : **français** (par défaut) et **anglais**.
- Licence MIT — © 2026 Action Azero (voir `LICENSE`).

## Fournisseurs IA (sans compte externe obligatoire)

- **Ollama (local)** : chat et employés IA avec un modèle installé localement (par défaut `gemma4:e2b`, service `ollama` d'Arch Linux).
- **OpenRouter** : images (`google/gemini-3.1-flash-image`), vidéos (`meta/muse-video-2`, génération et extension) et chat de secours ; clé API à renseigner dans l'application.
- **DeepSeek** et **NVIDIA NIM** : chat via API compatible OpenAI.
- Tout autre fournisseur **compatible OpenAI** peut être ajouté (URL de base, clé, modèle).

Les fournisseurs se configurent dans l'écran **Fournisseurs** (test de connexion, activation, modèles, clés stockées dans le trousseau système).

## Fonctionnalités

- **Studio** : génération d'images, de vidéos et chat. Les tâches sont exécutées en arrière-plan par le moteur Rust (file d'attente, plusieurs tâches en parallèle, annulation, relance, reprise des échecs).
- **Images et vidéos** enregistrées dans la bibliothèque (`~/Pictures/Wroom/AAAA/MM/`), avec vignettes vidéo et lecture intégrée (ffmpeg/GStreamer), dimensions, durée, favoris, corbeille, recherche et filtres.
- **Options vidéo** : durée (4, 5, 6, 8 ou 10 s), résolution (480p / 720p / 1080p) et format (16:9, 9:16, 1:1) réglables dans le Studio.
- **Extension de vidéo (« Prolonger »)** : chaînes d'étapes (par nombre d'étapes ou durée cible, jusqu'à 6 par défaut) avec assemblage automatique source + segment via ffmpeg ; disponible pour les vidéos générées via OpenRouter.
- **Employés IA** : profils en fichiers Markdown (`IDENTITY.md`, `SOUL.md`, `MEMORY.md`, `memory/`, …), éditeur de fichiers, sauvegardes/restauration, export/import ZIP, tâches assignées et réponses générées via le fournisseur de chat actif.
- **File d'attente et lots** : suivi des tâches, lots de prompts, export CSV, nombre de générations simultanées réglable (1–8) dans Réglages › File d'attente.
- **Computer Use (Wayland)** : capture d'écran et pilotage clavier/souris pour les agents (5 outils : `screenshot`, `cursor_move`, `click`, `type_text`, `press_key`). Backends : `grim`/`spectacle` pour la capture, `wtype` + `wlrctl` (Hyprland/wlroots) ou `ydotool` (KDE Plasma, repli wlroots). Désactivé par défaut dans **Réglages › Computer Use**, portée d'approbation « demander à chaque action » ou « toujours autoriser », dialogue d'approbation dans l'application, captures confinées à `~/.local/share/wroom/screenshots`. Exposé via REST `/v1/computer/*` et MCP (`wroom_computer_status`, `wroom_screenshot`, `wroom_cursor_move`, `wroom_click`, `wroom_type_text`, `wroom_press_key`), avec clé API de portée `staff`. Voir `docs/COMPUTER_USE.md`.
- **API locale REST + MCP** (axum) : `/v1/status`, `/v1/jobs`, `/v1/jobs/{id}`, `/v1/jobs/{id}/cancel`, `/v1/chat`, `/v1/employees`, `/v1/tasks`, `/v1/computer/status`, `/v1/computer/tool`, `/mcp` (outils `wroom_status`, `wroom_generate`, `wroom_chat`, `wroom_get_job`, `wroom_list_jobs`, `wroom_cancel_job`, `wroom_list_employees`, `wroom_assign_task`, `wroom_computer_status`, `wroom_screenshot`, `wroom_cursor_move`, `wroom_click`, `wroom_type_text`, `wroom_press_key`), clés `wsk_…` hachées SHA-256.
- **Skill agent Wroom** : installation dans `~/.claude/skills/wroom` et export ZIP.
- **Téléchargement de modèles Ollama** depuis l'écran Fournisseurs (progression en direct, modèle défini automatiquement comme modèle de chat).
- **Mode vidéo « à partir d'une image »** : image de référence envoyée en `input_references` (repli automatique si le modèle refuse `frame_images`), testé en réel avec `meta/muse-video-2`.
- **Tests automatisés** : 23 tests Rust (`cargo test --lib`) + 19 tests UI/TS (Vitest + Testing Library) + CI GitHub Actions (`.github/workflows/ci.yml`).
- **Guide intégré** en français/anglais.
- **Clés API sécurisées** : stockées dans le trousseau système (GNOME Keyring / Secret Service), jamais dans `state.json` ; repli fichier `secrets.json` (permissions 600) si le trousseau est indisponible.
- **API locale simplifiée** : accès « Ce PC uniquement » ou « Réseau local » (les options Cloudflare/tunnel/domaine non prises en charge ont été retirées de l'interface).
- **Annulation fiable** : une tâche annulée pendant sa génération n'est plus écrasée par le résultat tardif du fournisseur.
- **Notifications système** : à la fin d'une génération ou en cas d'échec (désactivables dans Réglages › Notifications).
- **Réglages nettoyés** : onglets Sécurité/Diagnostic/À propos/File d'attente/API & agent sans restes de l'ancienne version, suppression des options Cloudflare/domaine non prises en charge, page Employés simplifiée (plus de gestion de comptes).

## Prérequis (Arch Linux / Mainstream OS)

- WebKitGTK 4.1, GTK 3, libsoup 3, librsvg, openssl, `base-devel`.
- Rust (`rustc`/`cargo`), Node.js + npm.
- Ollama (service `ollama.service`, modèle `gemma4:e2b` installé) pour le chat local ; clé OpenRouter pour les images et vidéos.
- GStreamer (`gst-plugins-base/good/bad/ugly`, `gst-libav`) pour la lecture vidéo dans l'application.
- Computer Use (optionnel, Wayland uniquement) : `grim` + `wtype` + `wlrctl` (Hyprland/wlroots, `wlrctl` est sur l'AUR) ou `spectacle` + `ydotool` (KDE Plasma). Wroom bascule automatiquement sur `ydotool` si `wlrctl` manque. Voir `docs/COMPUTER_USE.md`.

## Installation native (Arch Linux / Mainstream OS)

Le paquet Arch est construit à partir du binaire release et installé proprement par `pacman` (binaire `/usr/bin/wroom`, lanceur et icônes dans `/usr/share`, suivi des mises à jour et désinstallation via `pacman -R wroom`) :

```bash
./packaging/arch/build-pkg.sh --install   # compile, fabrique le paquet et l'installe via pkexec pacman -U
pacman -Q wroom                           # vérifie l'installation
wroom --version                           # affiche la version
```

- `packaging/arch/build-pkg.sh` utilise `makepkg` et écrit le paquet dans `desktop/src-tauri/target/release/bundle/arch/`.
- Options de ligne de commande : `wroom --version`, `wroom --help`, `wroom --quit` (arrête l'instance en cours) ; une seconde instance sans option ramène simplement la fenêtre existante au premier plan.

## Tests

```bash
cd desktop
npm test                      # tests UI / i18n / parseur de lots (Vitest)
cd src-tauri && cargo test --lib   # tests Rust (fournisseurs, snapshot, jobs, batch, moteur, Computer Use, MCP)
```

La CI GitHub Actions (`.github/workflows/ci.yml`) exécute le typecheck, les tests UI, le build frontend et les tests Rust sur chaque push/PR.

## Développement et build

```bash
cd desktop
npm install
npm run tauri dev
npm run tauri build
```

Sorties :
- `desktop/src-tauri/target/release/wroom`
- `desktop/src-tauri/target/release/bundle/deb/Wroom_0.4.1_amd64.deb`
- `desktop/src-tauri/target/release/bundle/rpm/Wroom-0.4.1-1.x86_64.rpm`
- paquet Arch : `./packaging/arch/build-pkg.sh --skip-build` → `desktop/src-tauri/target/release/bundle/arch/wroom-0.4.1-1-x86_64.pkg.tar.zst`

## Structure

```
wroom/
├── agent-kit/wroom/        # skill agent (SKILL.md + références)
├── docs/COMPUTER_USE.md    # Computer Use Wayland (outils, prérequis, sécurité)
├── packaging/arch/         # PKGBUILD, wroom.desktop et build-pkg.sh (paquet Arch/Mainstream OS)
├── desktop/
│   ├── src/renderer/       # UI React (écrans : Studio, File d'attente, Bibliothèque, Employés, Fournisseurs, Réglages, Guide)
│   ├── src/shared/         # types et règles partagés (TS) + i18n fr/en
│   ├── package.json
│   └── src-tauri/          # backend Rust (Tauri 2)
│       ├── src/models.rs   # modèle de données sérialisé (camelCase)
│       ├── src/store.rs    # état, persistance, vues snapshot, fournisseurs
│       ├── src/commands.rs # dispatcher IPC + commandes
│       ├── src/engine.rs   # moteur de génération (Ollama, OpenRouter images/vidéos, OpenAI-compatible)
│       ├── src/jobs.rs     # jobs, lots, références, chat, bibliothèque
│       ├── src/staff.rs    # employés, profils, tâches
│       ├── src/api_server.rs # serveur REST + MCP (axum)
│       ├── src/computer.rs # Computer Use Wayland (outils, approbations, backends)
│       └── src/lib.rs      # setup Tauri, protocole wroom-media, heartbeat
├── LICENSE
└── README.md
```
