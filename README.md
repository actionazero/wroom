# Wroom 0.29.0

**Wroom** est une application de bureau locale-first (Tauri 2 + Rust + React) pour générer des images et des vidéos, discuter avec des IA et faire travailler des employés IA (identité, mémoire, compétences). Elle ne dépend d'aucun service imposé : vous choisissez vos propres fournisseurs.

- Interface : **français** (par défaut) et **anglais**.
- Licence MIT — © 2026 Action Azero (voir `LICENSE`).

## Fournisseurs IA (sans compte externe obligatoire)

- **Ollama (local)** : chat et employés IA avec un modèle installé localement (par défaut `gemma4:e2b`, service `ollama` d'Arch Linux).
- **OpenRouter** : images (`google/gemini-3.1-flash-image`), vidéos (`meta/muse-video-2`, génération et extension) et chat de secours ; clé API à renseigner dans l'application.
- **DeepSeek** et **NVIDIA NIM** : chat via API compatible OpenAI.
- Tout autre fournisseur **compatible OpenAI** peut être ajouté (URL de base, clé, modèle).

Les fournisseurs se configurent dans l'écran **Fournisseurs** : test de connexion, **détection automatique des modèles** (`/api/tags` pour Ollama, `/models` pour OpenRouter/OpenAI-compatible, avec catégorisation chat/image/vidéo), sélection des modèles détectés et **mode « Forcer les modèles »** pour utiliser des noms absents de la liste détectée (passerelles sans `/models`, modèles image/vidéo personnalisés). Les clés restent dans le trousseau système.

## Fonctionnalités

- **Studio** : génération d'images, de vidéos et chat. Les tâches sont exécutées en arrière-plan par le moteur Rust (file d'attente, plusieurs tâches en parallèle, annulation, relance, reprise des échecs).
- **Images et vidéos** enregistrées dans la bibliothèque (`~/Pictures/Wroom/AAAA/MM/`), avec vignettes vidéo et lecture intégrée (ffmpeg/GStreamer), dimensions, durée, favoris, corbeille, recherche et filtres.
- **Options vidéo** : durée (4, 5, 6, 8 ou 10 s), résolution (480p / 720p / 1080p) et format (16:9, 9:16, 1:1) réglables dans le Studio.
- **Extension de vidéo (« Prolonger »)** : chaînes d'étapes (par nombre d'étapes ou durée cible, jusqu'à 6 par défaut) avec assemblage automatique source + segment via ffmpeg ; disponible pour les vidéos générées via OpenRouter.
- **Employés IA** : profils en fichiers Markdown (`IDENTITY.md`, `SOUL.md`, `MEMORY.md`, `memory/`, …), éditeur de fichiers, sauvegardes/restauration, export/import ZIP, tâches assignées et réponses générées via le fournisseur de chat actif.
- **File d'attente et lots** : suivi des tâches, lots de prompts, export CSV, nombre de générations simultanées réglable (1–8) dans Réglages › File d'attente.
- **Computer Use (Wayland)** : capture d'écran et pilotage clavier/souris pour les agents (5 outils : `screenshot`, `cursor_move`, `click`, `type_text`, `press_key`). Backends : `grim`/`spectacle` pour la capture, `wtype` + `wlrctl` (Hyprland/wlroots) ou `ydotool` (KDE Plasma, repli wlroots). Désactivé par défaut dans **Réglages › Computer Use**, portée d'approbation « demander à chaque action » ou « toujours autoriser », dialogue d'approbation dans l'application, captures confinées à `~/.local/share/wroom/screenshots`. Exposé via REST `/v1/computer/*` et MCP (`wroom_computer_status`, `wroom_screenshot`, `wroom_cursor_move`, `wroom_click`, `wroom_type_text`, `wroom_press_key`), avec clé API de portée `staff`. Voir `docs/COMPUTER_USE.md`.
- **API locale REST + MCP** (axum) : `/v1/status`, `/v1/jobs`, `/v1/jobs/{id}`, `/v1/jobs/{id}/cancel`, `/v1/chat`, `/v1/employees`, `/v1/tasks`, `/v1/computer/status`, `/v1/computer/tool`, `/v1/agent/runs`, `/v1/agent/runs/{id}`, `/v1/agent/tools`, `/v1/agent/audit`, `/v1/goals`, `/v1/workflows`, `/v1/workflows/{id}/run`, `/v1/hooks/{secret}`, `/mcp` (outils `wroom_status`, `wroom_generate`, `wroom_chat`, `wroom_get_job`, `wroom_list_jobs`, `wroom_cancel_job`, `wroom_list_employees`, `wroom_assign_task`, `wroom_computer_status`, `wroom_screenshot`, `wroom_cursor_move`, `wroom_click`, `wroom_type_text`, `wroom_press_key`, `wroom_agent_run`, `wroom_agent_status`, `wroom_audit`, `wroom_goal_list`, `wroom_goal_add`, `wroom_workflow_list`, `wroom_workflow_run`), clés `wsk_…` hachées SHA-256.
- **Skill agent Wroom** : installation dans `~/.claude/skills/wroom` et export ZIP.
- **Téléchargement de modèles Ollama** depuis l'écran Fournisseurs (progression en direct, modèle défini automatiquement comme modèle de chat).
- **Mode vidéo « à partir d'une image »** : image de référence envoyée en `input_references` (repli automatique si le modèle refuse `frame_images`), testé en réel avec `meta/muse-video-2`.
- **Plateforme agent complète (0.5.0)** : boucle agentique avec appels d'outils (tool calling) sur Ollama **local** (gemma4:e2b vérifié) et fournisseurs compatibles OpenAI, plan visible, sessions persistantes, mémoire long terme avec embeddings, objectifs, automatisations (intervalle, quotidien, cron, RSS, webhook), proactivité (heartbeat), journal d'audit, politiques d'approbation, boîte à outils locale (fichiers, sandbox bubblewrap shell/Python, web, navigateur Chromium/CDP, documents PDF/DOCX/XLSX/PPTX, OCR, voix whisper.cpp + espeak-ng, skills personnalisés, Computer Use), connecteurs (e-mail SMTP/IMAP, calendrier ICS, Telegram, Discord, Slack, GitHub, Notion, RSS/Atom, webhooks, WhatsApp Business) et client MCP (HTTP + stdio). Voir `docs/AGENT.md`.
- **Identité visuelle (0.6.0)** : nouvel avatar mascotte Wroom et compagnon « complice » Action Azero (SVG sources dans `branding/src`, déclinés en icônes d’application, sidebar, écran À propos et paquet Arch).
- **Sécurité & fiabilité (0.6.0)** : garde anti-SSRF (localhost/adresses privées bloqués par défaut, option « réseau local »), webhooks signés HMAC-SHA256 + rotation du secret + rate-limit API, annulation immédiate des exécutions agent, approbations avec aperçu d’écran, notification critique et « Toujours autoriser cet outil », sauvegarde SQLite + export diagnostique enrichi, secrets MCP (env + en-têtes) au trousseau, limites sandbox, filtre `days` du calendrier, test IMAP réel, téléchargement du modèle Whisper depuis l’UI.
- **Durcissement des limites 0.29.0** : **clés de repli hors du dossier de données** (`~/.config/wroom/secrets.json` 600, migration automatique depuis `~/.local/share/wroom`), **synchronisation workspace toutes les 250 ms** + synchronisation immédiate après fichiers/shell/Python/outils/worker/API, **Slack Socket Mode persistant** (jeton `xapp-` dans le worker isolé, ack enveloppes, messages → agent → réponse Slack) et **Discord Gateway persistant** (WebSocket, heartbeat, IDENTIFY intents messages, MESSAGE_CREATE → agent → réponse Discord) avec file d'événements drainée par le processus principal, **smoke test Tauri WebDriver étendu** à Connecteurs, Espaces, Activité, Objectifs, Automatisations, Bibliothèque et Studio.
- **Chiffrement continu au repos 0.28.0** : **SQLCipher (AES-256)** activé pour `agent.db` (clé `agentDbKey` au trousseau, migration automatique des bases SQLite en clair via `sqlcipher_export`) et **workspace chiffré en continu** dans `workspace.db` SQLCipher (clé `workspaceDbKey`) avec vue de travail transparente en mémoire tmpfs (`$XDG_RUNTIME_DIR`/`/dev/shm`), synchronisation périodique (2 s), après outils/worker et à la fermeture, migration automatique de l'ancien dossier `workspace/` en clair, compatibilité de déverrouillage des coffres 0.26. Aucun fichier workspace en clair n'est écrit sur disque.
- **Lot « profondeur » 0.27.0** :
  - **C2PA signé réel** : certificat X.509 + clé privée PEM de l'utilisateur au trousseau (`provenance.setCertificate`/`clearCertificate`/`status`, section dans Connecteurs › Runtime) ; signature SHA-256 via openssl des manifestes de chaque média généré/dérivé, vérification de la signature et de l'empreinte dans `asset.provenance`/visionneuse.
  - **Événements entrants Slack/Discord** : `POST /v1/connectors/slack/events` (vérification HMAC `v0=` du signing secret Slack, URL verification, message → run agent + réponse Slack) et `POST /v1/connectors/discord/interactions` (vérification Ed25519 de la clé publique Discord, PING, commandes → run agent + réponse), avec réponse automatique de l'agent vers Slack/Discord.
  - **Gmail/Outlook complets** : libellés, threads/conversations, brouillons (liste, création, envoi) Gmail API et Microsoft Graph, en plus de liste/lecture/envoi.
  - **Timeline vidéo avancée** : commande `video.timeline` (jusqu'à 12 segments, transitions xfade fondu/dissolution/voile/glissement/coupe, piste audio du workspace, rendu ffmpeg), `video.frames` (extraction multiple d'images clés), interface visuelle dans la visionneuse (bande proportionnelle, segments, transition, audio, timestamps multiples).
  - **Docker & VPS** : workflow GitHub Actions `docker.yml` (build de l'image, smoke test `wroom --version`, publication GHCR `latest` + `sha-*`), `.dockerignore`, script `packaging/remote/deploy-vps.sh` (déploiement SSH du paquet + service + timer auto-update), documentation.
  - **E2E Tauri réels** : script WebDriver `desktop/e2e-tauri/smoke.mjs` + workflow `tauri-e2e.yml` lançant Wroom dans WebKitGTK via `tauri-driver`/`WebKitWebDriver` sous Xvfb (titre Wroom + navigation vers Connecteurs dans la vraie WebView).
- **Lot « valeur ajoutée » 0.26.0** :
  - **PWA complète** : pièces jointes mobiles (jusqu'à 5 fichiers, 10 Mo, base64 → workspace `uploads/`), **streaming SSE en direct** (`GET /v1/agent/runs/{id}/stream` + fallback polling), dictée via `/v1/voice/transcribe` + MediaRecorder, lecture des réponses par synthèse vocale du navigateur (bouton 🔊), indications de frappe en direct dans le chat PWA.
  - **Médias avancés** : **storyboard automatique multi-scènes** (`media.storyboard`, plan déterministe 2–6 scènes avec continuité personnage/style, dialogue dans le Studio + lancement des scènes vidéo), **édition vidéo keyframe/timestamp** (`video.trim` ffmpeg + `video.frame` image clé, dialogue dans la visionneuse), **cohérence personnage/style** (champs persistants ajoutés au prompt), **provenance C2PA locale** (manifeste `*.c2pa.json` SHA-256 non signé écrit près de chaque média généré, commande `asset.provenance`, aperçu et vérification d'empreinte).
  - **Sécurité** : **chiffrement au repos** volontaire de `agent.db` + `workspace/` (coffre AES-256 openssl, phrase secrète au trousseau, verrouillage à la fermeture propre/déverrouillage au démarrage, commandes `vault.*` et réglage UI), **classificateur anti-injection avancé** (normalisation zero-width/bidi, 17 familles FR/EN : fuite de prompt, exfiltration de secrets, contournement d'approbation, coercition d'outil, spoof système, payloads encodés…), **journal d'audit signé et inaltérable** (chaîne HMAC-SHA256 `prev_hash`/`hash` en migration v8, vérification `agent.auditVerify`, bouton « Vérifier l'intégrité » dans Activité, re-signature après suppression légitime).
  - **Confort** : **recherche globale FTS5** (index plein texte conversations/messages/souvenirs/espaces/objectifs/automatisations/audit/connecteurs, reconstruction sur dirty-triggers, bouton barre latérale + navigation vers le résultat), **projets & tags** sur les conversations (`agent.sessionMeta`, filtre/recherche, champs dans le mode Agent), **observabilité tokens/coûts par modèle** (table `usage`, estimation de coût par modèle, résumé 30 jours dans Activité), **rétention fine** par catégorie (messages, audit, exécutions, sauvegardes) avec commande `agent.prune` et planificateur.
  - **Écosystème** : connecteurs natifs supplémentaires — Slack/Discord **entrants** (`slack_read_messages`, `discord_read_messages`) + envoi par bot en plus du webhook, **Gmail/Outlook API** (`gmail_list/read/send`, `outlook_list/read/send`), **Google Drive** (`drive_list/download/upload`), **Dropbox** (`dropbox_list/download/upload`), **Stripe** (`stripe_list_customers/payments`), **PayPal** (`paypal_transactions`), **client Poppy** (`poppy_manifest`, `poppy_call` via `poppy.json`), avec politiques d'approbation adaptées (lectures autorisées, envois/écritures soumis à approbation). **Docker/VPS** : `packaging/docker/` (Dockerfile multi-stage Arch, compose, entrypoint Xvfb + variables d'environnement `WROOM_API_*`/`WROOM_BOOTSTRAP_API_KEY`), script **auto-update** VPS (`packaging/remote/auto-update.sh` + unités systemd timer quotidiennes) avec vérification SHA-256.
- **Suite E2E Playwright 0.25.0** : 8 scénarios E2E Chromium couvrant **Studio** (image + vidéo, timeline), **Agent** (route `/agent`, réponse, approbations agent avec portée 1 h, Computer Use), **Connecteurs** (création/test/suppression webhook, runtime : sauvegardes, chiffrement AES, restauration, auto-test, navigateur piloté, voix, tunnel public/PWA), **Espaces** (création, exécution du HTML sandboxé avec persistance d'état via postMessage, partage en édition, actualisation, historique, suppression), **Activité** (filtres, statistiques, export JSON téléchargé et vérifié dans Chromium, export CSV, suppressions), et **PWA mobile** (HTML réel extrait du serveur Rust : connexion, approbation distante, exécution agent avec polling, vue navigateur en direct). Bridge Tauri mocké de façon déterministe (`e2e/helpers.ts`), serveur de prévisualisation Vite, exécution en CI avec Chromium Playwright. Corrige au passage deux bugs révélés par les tests : pont `window.wroomSpace` injecté avant les scripts (UI + pages partagées Rust) et CSP autorisant les scripts inline uniquement dans les espaces sandboxés (`script-src-attr 'none'` maintenu).
- **Voix temps réel & barge-in 0.24.0** : synthèse **phrase par phrase** (Piper/espeak, découpage intelligent et lecture dès la première phrase), **écoute continue pendant la lecture** avec détection de parole (VAD), transcription whisper et **barge-in automatique** : si l'utilisateur parle pendant que l'assistant lit, la lecture est immédiatement interrompue (processus audio arrêté) et la parole transcrite est envoyée à l'agent. Un filtre compare le transcript au texte en cours de lecture pour ignorer l'écho du haut-parleur (sans AEC matériel). Si micro/whisper/pilote audio manquent, la lecture reste disponible (`bargeInAvailable`). **Avatar enrichi** dans le mode Agent : anneaux d'écoute, rotation de réflexion, halo + barres d'égaliseur animées pendant la parole, regard/inclinaison selon l'état, libellé d'état accessible, indicateur « Parlez pour interrompre » et pastille barge-in dans Connecteurs › Voix.
- **Proxy egress L4/L7 0.23.0** : proxy local `127.0.0.1` démarré avec l'application (HTTP L7 + tunnel `CONNECT` L4) par lequel transitent le navigateur Chromium (`--proxy-server`, boucle locale forcée, QUIC et WebRTC UDP désactivés), `web_fetch`/`web_search`, les connecteurs (y compris via le worker), les serveurs MCP distants et le shell réseau (`HTTP(S)_PROXY`/`ALL_PROXY`). Règles dynamiques : `blockedDomains`, liste blanche optionnelle `egressAllowedDomains`, méthodes bloquées `egressBlockedMethods` (TRACE/TRACK toujours refusés), autorisation réseau local `allowPrivateNetwork`. **DNS pinning** : résolution unique, rejet si une adresse résolue est privée/locale/link-local, connexion sur l'adresse validée ; redirections jamais suivies par le proxy et revérifiées à chaque requête. Journal d'audit `egress` (méthode, hôte, port, chemin sans requête ni en-tête, décision, statut, durée) consultable et filtrable dans Activité ; réglages et état du proxy dans Connecteurs › Runtime, `GET /v1/status` (`egress`) et commande `egress.status`.
- **Isolation connecteurs 0.22.0** : l'exécution des connecteurs et l'accès à leurs secrets (trousseau système / `secrets.json`) sont déportés dans un **processus worker dédié** (`wroom --connector-worker`, protocole JSON-lines multiplexé sur stdin/stdout, relance automatique en cas de crash, délais par requête). Le processus principal ne manipule plus que des **références** de secrets (`connector:<id>:<champ>`) et des métadonnées de présence ; l'échange OAuth, la vérification des webhooks WhatsApp (comparaison à temps constant, signature HMAC) et les appels d'outils connecteurs s'effectuent dans le worker, avec refus d'exécution hors contexte worker.
- **Sauvegardes vérifiées 0.21.1** : empreinte SHA-256 calculée et stockée à côté de chaque archive (`*.sha256`), vérifiée avant toute restauration ; une archive corrompue ou modifiée est refusée. Test dédié de détection de falsification.
- **Outils parallèles 0.21.0** : les appels d'outils **lecture seule autorisés par politique** d'un même tour (web_fetch, web_search, browser_read, browser_snapshot, calendar_upcoming, email_list/read, rss_latest, etc.) sont exécutés **en parallèle** (join_all) avec audit `allowed_parallel`, tout en conservant l'ordre des résultats ; les outils nécessitant approbation ou actionnant l'état restent séquentiels.
- **Activité 0.20.0** : filtres avancés (statut, type, outil, période, recherche incluant run/session), statistiques (OK, erreurs, refusés, alertes, durée cumulée), détails enrichis (run, session, id, arguments, résultat), export JSON en plus du CSV, et **suppression** : entrée individuelle, entrées filtrées, ou tout le journal avec confirmation (commandes `agent.auditDelete`, `agent.auditDeleteMany`, `agent.auditClear`, `agent.auditStats`).
- **Téléchargements navigateur 0.19.0** : téléchargements redirigés vers `~/.local/share/wroom/downloads`, outil `browser_downloads` listant les fichiers et mettant automatiquement en **quarantaine** les extensions dangereuses (exe, bat, cmd, ps1, sh, run, AppImage, jar, desktop, msi, dll, vbs, js, py…), contenu traité comme non fiable.
- **Navigateur — pause prise en main 0.18.0** : bouton **« Mettre en pause (prise en main) » / « Reprendre l'agent »** dans Connecteurs, commandes `browser.pause`/`browser.resume`, blocage des actions agent pendant la pause (les captures PWA restent disponibles), statut `paused`.
- **Presets créatifs 0.17.0** : nouvelles suggestions Studio prêtes à l'emploi — **photo produit packshot**, **essai virtuel vêtement** (avec image de référence), **portrait studio**, **mini-film 3 scènes** (vidéo multi-scènes jusqu'à 30 s selon modèle).
- **Espaces collaboratifs 0.16.0** : partage en **édition** (`space.share {editable:true}`), jeton d'édition `edit_token` (migration SQLite v7), endpoint `POST /v1/spaces/share/{token}` authentifié par jeton d'édition pour modifier HTML/titre/état, persistance collaborative de l'état depuis la page partagée (`window.wroomSpace.save` → API), révocation des deux jetons par `space.unshare`, UI « Partager en édition » et pastille de statut.
- **Navigateur & auto-test 0.15.0** : nouvel outil **`browser_snapshot`** (arbre d'accessibilité compact rôle/nom via CDP `Accessibility.getFullAXTree`, contenu marqué non fiable), et commande/UI **Auto-test** (`agent.selfTest`) vérifiant base SQLite, heuristique anti-prompt-injection, garde-fou achats, filtre e-mail OTP, import OpenAPI, trousseau, bubblewrap, Chromium, Whisper, TTS et openssl.
- **Navigateur/OpenAPI/VPS 0.14.0** : **vue navigateur en direct dans la PWA** (bouton 📺, capture PNG via `/v1/browser/screenshot`, statut `/v1/browser/status`), **import OpenAPI JSON** dans le connecteur HTTP personnalisé (bouton « Importer OpenAPI », conversion automatique jusqu'à 40 opérations en outils `custom_*`), **kit de déploiement VPS** (`packaging/remote/setup-vps.sh` + README, service systemd Xvfb pour un runtime permanent accessible par tunnel SSH/cloudflared/Tailscale).
- **Agent avancé 0.13.0** : **swarm de sous-agents parallèles** (`delegate_tasks`, jusqu'à 5 sous-agents simultanés), **compactage automatique du contexte** (seuil `contextMaxTokens`, résumé des anciens messages via le modèle utilitaire), **routage multi-modèles** (le modèle explicite n'est appliqué qu'au fournisseur choisi ; les fournisseurs de repli utilisent leur propre modèle de chat), **modèle utilitaire configurable** pour réflexion/idées/compactage, **permissions à durée limitée** dans la modale d'approbation (Session / 1 heure / Toujours), API `agent.grantTool`/`agent.grants`/`agent.revokeGrants`.
- **Voix locale 0.12.1** : réglage de la **vitesse de la voix** (0.5–2.0, Piper `length_scale` / espeak `-s`) et choix d'une **voix espeak** (ex. `fr+f3`) dans Connecteurs › Voix ; l'avatar expressif du mode Agent reste animé selon l'état.
- **Parité Muse 0.12.0** :
  - **Approbations à distance/PWA** : métadonnées des approbations en attente, API staff `GET /v1/agent/approvals` et `POST /v1/agent/approvals/{id}`, panneau d'approbation dans la PWA mobile (Autoriser / Refuser) pour l'agent et Computer Use.
  - **Sous-agents** : outil `delegate_task` (contexte isolé, outils restreignables, max 20 étapes, mêmes politiques/approbations/audit, sans récursion).
  - **Chats latéraux et branches** : `agent.sessionFork` (copie de l'historique jusqu'à un message), `agent.sessionRename`, recherche de conversations, export Markdown, badges latéral/branche dans l'UI Agent.
  - **Connecteur HTTP personnalisé** : kind `customHttp` avec URL de base, en-tête/jeton d'authentification, outils JSON (méthode, chemin, paramètres query/body/path), test de connexion, politiques d'approbation et exécution générique — permet de brancher n'importe quelle API sans attendre un connecteur natif.
  - **Espaces vivants** : partage public en lecture seule (`space.share`/`space.unshare`, route `/v1/spaces/share/{token}`), historique de versions avec restauration (`space.versions`/`space.restoreVersion`), rafraîchissement planifié par l'agent (`space.setRefresh`, `space.refreshNow`, planificateur), mise à jour en direct de l'UI (`space.updated`).
  - **Sécurité & sauvegardes** : heuristique de détection de prompt injection sur les contenus externes (attribut `suspicious`, audit `security`), filtrage des codes OTP/mots de passe/liens de réinitialisation dans les e-mails lus, sauvegardes complètes automatiques (state.json + agent.db + workspace dans un ZIP, chiffrement AES-256 optionnel via openssl, rétention, liste/restauration appliquée au redémarrage), réglages UI associés.
  - **Médias & voix** : durées vidéo étendues jusqu'à 30 s dans le Studio (selon modèle), avatar expressif animé dans le mode Agent (écoute/réflexion/parole).
- **Agent — longues tâches 0.11.2** : limite d'étapes par défaut portée de **12 à 30** (réglable jusqu'à **100**), budget de tokens par défaut porté de **60 000 à 120 000** (jusqu'à 4 000 000), migration automatique des anciennes valeurs par défaut enregistrées. Si la limite d'étapes est malgré tout atteinte, l'agent effectue une **synthèse finale sans outils** avec les informations déjà recueillies (plus d'échec sec « Nombre maximal d'étapes atteint »).
- **Dictée 0.11.1** : la dictée n'est plus limitée à 5 secondes. Bouton **« Activer la dictée » / « Désactiver la dictée »** (mode Agent et Connecteurs › Voix) : l'enregistrement démarre et continue aussi longtemps que nécessaire, puis la transcription whisper est insérée à l'arrêt. Commandes `voice.recordStart`, `voice.recordStop`, `voice.recordCancel` (annulation au démontage/fermeture, arrêt propre SIGINT et WAV finalisé).
- **Studio / Agent 0.11.0** : **recherche de modèle** dans le sélecteur du mode Agent (champ de filtrage par fournisseur ou modèle, liste groupée par fournisseur, navigation clavier Entrée/Échap, portail non tronqué) et **effort de raisonnement** (`Auto / Faible / Moyen / Élevé`) par exécution : sélecteur dans la barre Agent, réglage par défaut dans Connecteurs › Navigateur, voix & agent, persisté dans `runs.reasoning_effort` (migration SQLite v4) et transmis au fournisseur (`reasoning_effort` pour OpenAI-compatible, `reasoning.effort` pour OpenRouter, `think` pour Ollama ; `Auto` = défaut du fournisseur).
- **Studio / Agent 0.10.2** : le sélecteur de modèle du mode Agent liste désormais **tous les modèles détectés (et le modèle configuré) de chaque fournisseur activé**, groupés par fournisseur, et envoie le `providerId` + `model` choisis (n'importe quel modèle, pas seulement le modèle de chat par défaut). Design du mode Agent intégré resserré : barre d'en-tête compacte et responsive, panneau de sessions réduit, sélecteur de modèle borné, indication d'approbation non dupliquée.
- **File d'attente 0.10.1** : **suppression des tâches terminées** (réussies, en échec ou annulées) : bouton « Supprimer les terminées » avec confirmation (respecte la recherche en cours), suppression des tâches sélectionnées dans la barre d'actions multiples, commandes `job.delete` et `job.clearFinished`. Les fichiers générés restent dans la Bibliothèque ; les tours de tâches d'employés et les étapes de prolongation en cours sont protégés. Les listes et compteurs se mettent à jour en direct (`job.deleted`).
- **Fournisseurs 0.10.0** : **détection des modèles** par fournisseur (bouton « Détecter les modèles », liste `availableModels` stockée avec date et erreur éventuelle, catégories chat/image/vidéo, validation des modèles configurés lors du test de connexion) et **forçage des modèles** (`forceModels` : utiliser les modèles saisis même s'ils ne figurent pas dans la liste détectée ; champs image/vidéo disponibles pour tout fournisseur non-Ollama ; sélecteur de modèles détectés avec avertissement des modèles absents). Commandes `provider.detectModels` et `provider.setModels`.
- **Studio unifié 0.9.2** : l'onglet **Agent** est retiré de la barre latérale ; le Studio propose désormais 4 modes dans son sélecteur (**Images / Vidéo / Discuter / Agent**). Le mode **Agent** intégré affiche les sessions, le plan, les appels d'outils, le streaming, les approbations, la voix continue, le choix du modèle et des employés, avec le même composer unifié que Studio (envoi par `agent.start`). Les liens « Confier à l'agent » (Idées) ouvrent directement le Studio en mode Agent, et l'ancienne route `/agent` y redirige. Le moteur agent reste inchangé pour Objectifs, Automatisations, Connecteurs, PWA, API et service 24/7.
- **Correctif 0.9.1** : enregistrement vocal finalisé proprement (SIGINT au lieu de SIGKILL sur `pw-record`/`parecord`/`arecord`) pour éviter les WAV au header incomplet refusés par whisper-cli ; sortie whisper silencieuse (`-np`) et message d'erreur affichant la fin utile du journal au lieu du début tronqué.
- **Agent 0.9.0** : **service 24/7** systemd utilisateur (`wroom --background`, fenêtre masquée, gestion depuis l'UI et CLI `--service-install/--service-uninstall/--service-status`), **notifications Web Push PWA** (VAPID, endpoints `/v1/push/*`, service worker `push`), notifications Telegram/WhatsApp à la fin des exécutions, **Espaces interactifs** (dashboards/trackers/guides HTML sandboxés avec état persistant, outils `space_*`), **Idées** (onglet dédié, génération proactive par LLM, conversion en objectif ou lancement agent, outils `idea_*`), **mémoire éditable** (ajout/modification), **nom et personnalité de l'assistant**, connecteurs **Microsoft 365/Outlook OAuth2** (mail + Microsoft Calendar Graph), **Meta Ads**, **Facebook Page**, **HubSpot CRM**, **Xero**, **voix continue** avec détection de silence et interruption de lecture.
- **Agent 0.8.0** : VM/serveur distant **SSH** (`vm_status`, `vm_exec`, `vm_upload`, `vm_download`), **Google OAuth2 interactif** (bouton « Se connecter avec Google »), **Google Calendar** + **CalDAV bidirectionnel** (ajout/suppression), déclencheurs d'automatisation **e-mail non lu** et **événement calendrier**, **réflexion mémoire automatique** (préférences/faits durables) + souvenirs dans le heartbeat, **budget de tokens** par exécution, **garde-fou achats** (approbation forcée), **domaines bloqués**, contenu externe balisé non fiable, **redaction des secrets dans l'audit**, permissions `agent.db` 600, **notifications PWA** 🔔, **tunnel public** (cloudflared/tailscale) pour la PWA et les webhooks Meta, outils navigateur avancés (`browser_scroll`, `browser_wait`, `browser_select`, `browser_new_tab`), **voix neuronale Piper** installable depuis l'UI (venv + voix française) utilisée par défaut, tests réels navigateur CDP et webhook local.
- **Agent 0.7.0** : streaming des réponses token par token, employés IA exécutés dans la boucle agent avec outils/approbations/audit, prise en main visible du navigateur (« Fenêtre visible »), interface mobile **PWA** servie par l'API (`/app`, installable, clé staff), connecteur **Instagram** (profil/médias/publication), **WhatsApp entrant** (webhook Meta avec vérification + signature), e-mail **OAuth2/XOAUTH2** + pièces jointes + recherche, sessions **MCP persistantes** (HTTP + processus stdio), mises à jour GitHub Releases/manifeste avec vérification SHA-256 et installation Arch via pkexec, rétention automatique de `agent.db` (90 jours par défaut), mode vocal conversationnel mains libres, CI fmt/clippy/coverage.
- **Tests automatisés** : 129 tests Rust (`cargo test --lib`) + 38 tests UI/TS (Vitest) + 9 tests E2E Playwright + smoke Tauri WebDriver (Vitest + Testing Library) + CI GitHub Actions (`.github/workflows/ci.yml`) avec clippy, rustfmt et rapports de couverture (Rust lcov + UI lcov).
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
- Agent : `bubblewrap` (sandbox shell/Python) et `python3` (connecteur e-mail) ; optionnels : `chromium` (navigateur piloté CDP), `tesseract` + `tesseract-data-fra` (OCR FR/EN), `whisper-cpp` + modèle ggml-base (transcription locale, téléchargeable depuis l’UI), `espeak-ng` (repli TTS), Piper (voix neuronale installable depuis l’UI), `cloudflared` ou `tailscale` (tunnel public / accès distant).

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
npm test                      # tests UI / i18n / parseur de lots / agent (Vitest)
npm run build && npm run test:e2e  # 9 scénarios Playwright dans Chromium (app réelle + PWA)
cd src-tauri && cargo test --lib   # tests Rust (fournisseurs, snapshot, jobs, batch, moteur, Computer Use, agent, MCP, connecteurs, documents, sandbox)
```

La CI GitHub Actions (`.github/workflows/ci.yml`) exécute le typecheck, les tests UI, le build frontend, les tests E2E Playwright et les tests Rust sur chaque push/PR. Voir `docs/E2E.md`.

## Développement et build

```bash
cd desktop
npm install
npm run tauri dev
npm run tauri build
```

Sorties :
- `desktop/src-tauri/target/release/wroom`
- `desktop/src-tauri/target/release/bundle/deb/Wroom_0.29.0_amd64.deb`
- `desktop/src-tauri/target/release/bundle/rpm/Wroom-0.29.0-1.x86_64.rpm`
- paquet Arch : `./packaging/arch/build-pkg.sh --skip-build` → `desktop/src-tauri/target/release/bundle/arch/wroom-0.29.0-1-x86_64.pkg.tar.zst`

## Structure

```
wroom/
├── agent-kit/wroom/        # skill agent (SKILL.md + références)
├── docs/COMPUTER_USE.md    # Computer Use Wayland (outils, prérequis, sécurité)
├── docs/AGENT.md           # Plateforme agent (boucle, outils, connecteurs, MCP, audit, sécurité)
├── branding/               # sources SVG/PNG des avatars Wroom & Action Azero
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
│       ├── src/agent.rs    # Boucle agent, approbations, audit, planificateur, heartbeat
│       ├── src/agent_db.rs # Stockage SQLite (sessions, runs, audit, objectifs, workflows, connecteurs…)
│       ├── src/agent_llm.rs # Chat tool-calling (Ollama + OpenAI-compatible), embeddings
│       ├── src/agent_tools.rs # Outils intégrés (fichiers, sandbox, web, navigateur, documents, mémoire…)
│       ├── src/browser.rs  # Navigateur Chromium piloté via CDP
│       ├── src/sandbox.rs  # Exécution shell/Python sandboxée (bubblewrap)
│       ├── src/documents.rs # Génération PDF/DOCX/XLSX/PPTX/HTML/MD
│       ├── src/connectors.rs # Connecteurs (e-mail, calendrier, Telegram, GitHub, Notion, RSS…)
│       ├── src/mcp_client.rs # Client MCP (HTTP JSON-RPC + stdio)
│       ├── src/voice.rs    # Voix locale (whisper.cpp, Piper neuronale, espeak-ng)
│       ├── src/tunnel.rs   # Tunnel public cloudflared / Tailscale
│       ├── src/push.rs     # Notifications Web Push PWA (VAPID + aes128gcm)
│       ├── src/net_guard.rs # Anti-SSRF, domaines bloqués, redirections sûres
│       ├── src/update.rs   # Vérification/téléchargement/installation des mises à jour
│       └── src/lib.rs      # setup Tauri, protocole wroom-media, heartbeat
├── LICENSE
└── README.md
```
