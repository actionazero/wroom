# Wroom

**Wroom** est une application de bureau locale-first (Tauri 2 + Rust + React) qui sert de passerelle entre des agents IA (Claude, Cursor, n8n, REST, MCP) et des comptes Muse, avec des « employés » IA (identité, mémoire, compétences), des tâches, une file d'attente, une bibliothèque et une API locale.

- Langues de l'interface : **français** (par défaut) et **anglais**.
- Projet indépendant, non affilié à Meta ni à Muse.
- Licence MIT — © 2026 Action Azero (voir `LICENSE`).

## Fonctionnalités

- **Backend Rust (Tauri 2)** : état local persistant (`~/.local/share/wroom/state.json`), événements temps réel, dispatcher IPC complet (application/fenêtre, réglages, comptes, proxys, file d'attente, lots, références, chat, chaînes vidéo, bibliothèque, employés/tâches, API, skill, diagnostics).
- **Comptes & proxys** : ajout/renommage/suppression/pause, proxy par compte, mode d'exécution, connexion Muse via une fenêtre webview dédiée (profil par compte) avec détection de session (`/api/session`), import de proxys, test TCP, connexion directe.
- **Employés** : profils en fichiers Markdown (`IDENTITY.md`, `SOUL.md`, `MEMORY.md`, `memory/`, `workspace/custom-skills/`, `config/`), éditeur de fichiers avec contrôle de conflit, sauvegardes, restauration, export/import ZIP, changement de compte.
- **Tâches** : attribution idempotente, codes `V-0001…`, réponses, relance, annulation, suppression, journal.
- **API locale REST + MCP** (axum) : `/v1/status`, `/v1/jobs`, `/v1/jobs/{id}`, `/v1/jobs/{id}/cancel`, `/v1/chat`, `/v1/employees`, `/v1/tasks`, `/mcp` (outils `wroom_status`, `wroom_generate`, `wroom_chat`, `wroom_get_job`, `wroom_list_jobs`, `wroom_cancel_job`, `wroom_list_employees`, `wroom_assign_task`), clés `wsk_…` hachées SHA-256.
- **Médias** : protocole `wroom-media://`, bibliothèque, favoris, corbeille.
- **Skill agent Wroom** : installation dans `~/.claude/skills/wroom` et export ZIP.
- **Interface** : React 19 + Tailwind 4, thème clair, fenêtre sans cadre avec boutons min/max/fermer, logo et identité Action Azero.

## Limites connues

- Le moteur d'automatisation du site Muse (exécution des jobs image/vidéo/chat, lecture des quotas) n'est pas branché : les jobs créés restent en file d'attente. La fenêtre de connexion Muse et la détection de session fonctionnent.
- Non portés : tunnel Cloudflare, domaine/Caddy, mise à jour automatique, OAuth MCP, CLI `wroom`, synchronisation du profil employé vers Muse.
- Le Guide intégré est en anglais (le contenu documentaire n'a pas été traduit en français).

## Prérequis (Arch Linux / Mainstream OS)

- WebKitGTK 4.1, GTK 3, libsoup 3, librsvg, openssl, `base-devel`.
- Rust (`rustc`/`cargo`) et Node.js + npm.

## Développement

```bash
cd desktop
npm install
npm run tauri dev
```

## Build

```bash
cd desktop
npm run tauri build
```

Sorties :
- `desktop/src-tauri/target/release/wroom`
- `desktop/src-tauri/target/release/bundle/deb/Wroom_0.1.0_amd64.deb`
- `desktop/src-tauri/target/release/bundle/rpm/Wroom-0.1.0-1.x86_64.rpm`

## Structure

```
wroom/
├── agent-kit/wroom/        # skill agent (SKILL.md + références)
├── content/                # contenu partagé (guide, fiches)
├── desktop/
│   ├── src/renderer/       # UI React
│   ├── src/shared/         # types et règles partagés (TS) + i18n fr/en
│   ├── package.json        # frontend + CLI Tauri
│   └── src-tauri/          # backend Rust (Tauri 2)
│       ├── src/models.rs   # modèle de données sérialisé (camelCase)
│       ├── src/store.rs    # état, persistance, vues snapshot
│       ├── src/commands.rs # dispatcher IPC + commandes app/comptes/proxys/api…
│       ├── src/jobs.rs     # jobs, lots, références, chat, chaînes, bibliothèque
│       ├── src/staff.rs    # employés, profils, tâches
│       ├── src/api_server.rs # serveur REST + MCP (axum)
│       ├── src/login.rs    # fenêtre de connexion Muse + détection de session
│       └── src/lib.rs      # setup Tauri, protocole wroom-media, heartbeat
├── LICENSE
└── README.md
```
