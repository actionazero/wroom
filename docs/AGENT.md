# Plateforme agent (Wroom 0.12.0)

Wroom embarque un agent personnel **local-first** : il planifie, appelle des outils,
demande l'approbation de l'utilisateur pour les actions sensibles et journalise tout
dans un audit local. Les données de l'agent vivent dans
`~/.local/share/wroom/agent.db` (SQLite), les secrets dans le trousseau système.

## Boucle agentique

1. `agent.start` crée une session (ou reprend une session existante) et une exécution (`run`).
2. Le moteur appelle le fournisseur de chat avec les définitions d'outils (`tools`) :
   - **Ollama local** (`/api/chat`) en priorité (vérifié avec `gemma4:e2b`),
   - puis fournisseurs compatibles OpenAI (`/chat/completions` : OpenRouter, DeepSeek, NVIDIA…).
3. Le modèle peut appeler `update_plan` puis des outils ; chaque appel est :
   - vérifié par la **politique d'outil** (`allow`, `ask`, `deny`),
   - approuvé dans la fenêtre Wroom si nécessaire : modale avec indice de risque, **aperçu d'écran** pour Computer Use, notification système critique + fenêtre ramenée au premier plan, et portées fines **« Une fois / Pour cette tâche / Pour ce site / Toujours autoriser cet outil »** mémorisées côté serveur (tâche en cours, domaine du site ou politique `allow` persistante),
   - exécuté avec timeout et **annulation immédiate** (`agent.cancel` / `POST /v1/agent/runs/{id}/cancel` coupe l'appel LLM ou l'outil en cours), puis journalisé dans `audit` (avec statut `ok/error` structuré) et renvoyé au modèle.
4. Si la limite d'étapes (`maxSteps`, 30 par défaut, jusqu'à 100) est atteinte sans réponse finale, une dernière complétion sans outils demande au modèle une synthèse de ce qui a déjà été recueilli (confirmé / incertain).
5. La boucle continue jusqu'à la réponse finale, l'annulation ou une erreur. Une réponse vide est relancée
   jusqu'à deux fois avant échec explicite. Le fournisseur/modèle peut être choisi
   dans le Studio en mode Agent (par défaut : Ollama local prioritaire).
6. Le résultat est notifié (notification système) et, pour Telegram, renvoyé dans le chat.

### Employés IA et boucle agent
Les tâches confiées aux employés (`task.assign`) utilisent désormais la même boucle
d'outils que l'Agent : le prompt système de l'employé (IDENTITY/MEMORY/…) est enrichi
des consignes d'outils, chaque appel passe par les politiques d'approbation et le
journal d'audit (`task:<job_id>`), et le résultat final est renvoyé dans la tâche.

Le **Studio** unifié propose 4 modes dans le sélecteur du composer : Images, Vidéo, Discuter et **Agent**. Le mode **Agent** (intégré au Studio, sans onglet séparé dans la barre latérale) montre les sessions, le plan (cases à cocher), les appels d'outils (arguments/résultats, statut OK/Erreur) et les réponses **streamées en direct** puis rendues en Markdown ; il permet de choisir **n'importe quel modèle détecté parmi les fournisseurs activés** via un sélecteur avec recherche (filtrage par fournisseur ou modèle), de régler l'**effort de raisonnement** (`Auto`, `Faible`, `Moyen`, `Élevé` — envoyé en `reasoning_effort` pour les API compatibles OpenAI, `reasoning.effort` pour OpenRouter et `think` pour Ollama ; `Auto` laisse le défaut du fournisseur), un profil employé, d'arrêter une exécution, de dicter 5 s ou d'activer le **mode vocal conversationnel continu** (détection de silence → agent → lecture interruptible → ré-écoute). Le composer bas du Studio envoie l'objectif via `agent.start`. L'ancienne route `/agent` ouvre le Studio en mode Agent, et le bouton « Confier à l'agent » des Idées fait de même. Le moteur agent reste utilisé par Objectifs, Automatisations, Connecteurs, Idées, PWA, API, webhooks et le service 24/7.

## Outils intégrés

| Catégorie | Outils |
|---|---|
| Plan | `update_plan` |
| Fichiers (workspace `~/.local/share/wroom/workspace`) | `list_files`, `read_file`, `write_file`, `delete_file` |
| Sandbox (`bubblewrap`, réseau coupé par défaut) | `run_shell`, `run_python` |
| Web | `web_fetch`, `web_search` (DuckDuckGo ou SearXNG configuré) |
| Navigateur Chromium/CDP | `browser_open`, `browser_read`, `browser_click`, `browser_type`, `browser_key`, `browser_screenshot`, `browser_tabs` |
| Documents (`~/.local/share/wroom/documents`) | `create_document` (md, html, pdf, docx, xlsx, pptx, txt) |
| OCR | `ocr_image` (tesseract, `fra+eng` si disponible) |
| Voix | `voice_transcribe` (whisper.cpp), `voice_speak` (espeak-ng / Piper) |
| Mémoire | `memory_save`, `memory_search` (embeddings Ollama `nomic-embed-text`, repli mots-clés) + panneau **Mémoire** (Réglages › Mémoire) : préférences, intérêts, souvenirs et position modifiables/supprimables, tout effacer (`memory.overview`, `memory.clear`, `memory.clearAll`) |
| Objectifs & automatisations | `goal_list`, `goal_add`, `goal_update`, `workflow_list`, `workflow_create` |
| Computer Use | `computer_screenshot`, `computer_cursor_move`, `computer_click`, `computer_type_text`, `computer_press_key` |
| Outils personnalisés | `skill_create` → outil `skill_<nom>` (script bash/python sandboxé avec `SKILL_INPUT`) |
| Connecteurs | outils dynamiques selon les connecteurs activés (voir ci-dessous) |
| MCP | outils dynamiques `mcp__<serveur>__<outil>` |

### Politiques d'approbation
Par défaut, les outils de lecture/recherche sont **autorisés** (`allow`) et les outils
mutants/externes/locaux sont **demandés** (`ask`) : écriture/suppression de fichiers,
shell/Python, clic/saisie navigateur, Computer Use, envoi d'e-mails/messages, création
d'issue/page, webhooks, skills et outils MCP. Une politique `deny` bloque l'outil.
Réglable dans **Connecteurs › Outils & skills**. L'approbation se fait dans la modale
globale (120 s max ; timeout → refus + fermeture automatique de la modale).

## Sécurité réseau & webhooks
- **Anti-SSRF** : `web_fetch`, le navigateur, les flux RSS/webhooks/calendriers et les redirections refusent par défaut `localhost`, `.local`/`.internal` et les adresses privées/link-local/CGNAT (résolution DNS vérifiée). Option « Autoriser le réseau local / privé » dans Connecteurs › Navigateur, voix & agent pour un service local de confiance.
- **Webhook entrant** : comparaison du secret en temps constant, en-tête optionnel `X-Wroom-Signature: sha256=<HMAC-SHA256(secret, corps brut)>`, corps limité à 64 Ko, rotation du secret depuis l'UI, URL copiable.
- **API locale** : rate-limit par clé (240 requêtes/min, token bucket), endpoints `POST /v1/agent/runs/{id}/cancel`, `GET/DELETE /v1/agent/sessions`, `DELETE /v1/goals/{id}`, `DELETE /v1/workflows/{id}`.
- **Navigateur** : Chromium est lancé avec `PR_SET_PDEATHSIG` (meurt avec Wroom), un fichier marqueur PID/port empêche de s'attacher à un Chromium tiers, et les orphelins d'un crash précédent sont nettoyés au démarrage. Profil isolé ; mode **« Fenêtre visible »** pour une prise en main manuelle pendant que l'agent continue de piloter le même navigateur via CDP.

## Canaux mobiles, Instagram & WhatsApp entrant
- **PWA mobile** : `GET /app` sert une interface web installable (manifest + service worker + icône Wroom) pour discuter avec l'agent depuis un téléphone sur le même réseau/VPN ; authentification par clé API `staff` stockée localement sur l'appareil.
- **WhatsApp entrant** : connecteur WhatsApp Business avec `verifyToken` et `appSecret` optionnels ; webhook `GET/POST /v1/connectors/whatsapp/webhook` (vérification Meta, signature `X-Hub-Signature-256`, puis exécution agent et réponse automatique via `whatsapp_send_message`).
- **Instagram** : connecteur Meta Graph API (`instagram_profile`, `instagram_list_media`, `instagram_publish_image` — publication soumise à approbation, URL d'image publique requise).
- **Publication depuis la Bibliothèque** (`library.publish`) : la visionneuse de la Bibliothèque propose « Publier (Instagram / Facebook) » avec légende éditable et choix du connecteur. Instagram reçoit une URL publique temporaire signée (`GET /v1/public/media/{token}`, 1 h, servie par l'API locale et le tunnel public cloudflared ou une URL publique de base) pour une photo (convertie en JPEG au besoin, redimensionnée à 2048 px max) ou un Reels MP4/MOV (converti via ffmpeg si nécessaire, statut du conteneur suivi avant publication) ; Facebook Page envoie le fichier local en multipart vers `/{page}/photos` ou `/{page}/videos`. Les appels Graph API et les jetons restent dans le worker isolé, chaque publication est inscrite au journal d'audit (`kind=publish`).

## E-mail, MCP persistant, mises à jour et rétention
- **E-mail** : mode mot de passe ou **OAuth2/XOAUTH2** (client_id, client_secret, refresh_token, endpoint configurable), recherche IMAP (`query`), pièces jointes à l'envoi (fichiers du workspace) et enregistrement des pièces jointes reçues.
- **MCP** : sessions HTTP persistantes (session id + initialisation mis en cache, nouvelle tentative en cas d'expiration) et processus **stdio persistants** (relancés automatiquement en cas d'arrêt) ; `stop_stdio`/`clear_http_session` au changement de configuration.
- **Mises à jour** (Réglages › À propos) : URL de manifeste (GitHub Releases API ou JSON générique), jeton GitHub optionnel au trousseau, vérification automatique toutes les 12 h, téléchargement avec vérification SHA-256, installation du paquet Arch `.pkg.tar.zst` via `pkexec pacman -U`.
- **Rétention** : purge quotidienne automatique des messages/audit/runs de plus de `retentionDays` (90 par défaut, 0 = illimité) + `VACUUM`.

## Sauvegarde, diagnostics et voix
- **Santé & performance (0.47)** : l'écran **Diagnostics** affiche un **score de santé /100** (`diagnostics.health`) et neuf contrôles (base chiffrée `quick_check`, chaîne HMAC d'audit, sauvegardes, espace disque, workspace, worker connecteurs, entretien de la base, mémoire du processus, fournisseurs actifs). Entretien : `diagnostics.optimize` (`{vacuum}` optionnel) exécute `ANALYZE`, `PRAGMA optimize`, checkpoint WAL puis `VACUUM` si demandé ; `diagnostics.cleanup` (`{dryRun: true|false}`) liste ou supprime uniquement les caches régénérables et fichiers anciens (vignettes, `tmp` et cache de publication > 24 h, journaux > 7 j, captures d'écran > 30 j) ; `diagnostics.benchmark` mesure lecture/écriture SQLCipher, vérification d'audit et statut workspace. L'historique (20 dernières opérations) et le dernier benchmark sont conservés dans `agent.db` (`kv`). Les performances sont instrumentées en continu : durée par commande IPC (les 25 plus lentes en temps cumulé), démarrage backend (`startupMs`), interface (`uiReadyMs`/`uiScriptMs`/`uiSnapshotMs`), processus (`/proc/self`: RSS, pic, CPU, threads, descripteurs), pool SQLCipher et répartition du stockage. Migration SQLite v10 ajoutant les index `idx_runs_session`, `idx_usage_run`, `idx_audit_run`, `idx_sessions_updated`. `GET /v1/health` expose `health` (score, statut, contrôles, stockage, entretien) et `performance` sans secrets.
- `agent.backup` (bouton « Sauvegarder la base ») crée une copie SQLite cohérente dans `~/.local/share/wroom/backups/`.
- L'export de diagnostics ZIP inclut `state.json`, `agent.db` et les journaux (sans les secrets du trousseau).
- Le modèle Whisper (`ggml-base.bin`, 142 Mo) et **Piper + voix française** (~85 Mo via venv Python `piper-tts`) se téléchargent depuis Connecteurs › Navigateur, voix & agent ; OCR français via `tesseract-data-fra`.

## VM / serveur distant (SSH)
Le connecteur **VM / Serveur distant** pilote une machine Linux persistante (VPS, Proxmox, cloud) en SSH avec clé privée stockée dans le trousseau : `vm_status`, `vm_exec` (approbation), `vm_upload`/`vm_download` (fichiers du workspace, max 20 Mo, approbation à l'envoi). `StrictHostKeyChecking=accept-new`, timeout de connexion 15 s.

## Google OAuth2, calendrier et déclencheurs
- Bouton **« Se connecter avec Google »** dans l'édition d'un connecteur e-mail ou calendrier : flux Authorization Code avec redirection loopback locale, échange du code, stockage du `refresh_token` au trousseau, bascule `authMode=oauth2`.
- **Google Calendar** : `calendar_upcoming`, `calendar_add_event`, `calendar_delete_event` via l'API Calendar v3 (`calendarId`, défaut `primary`).
- **CalDAV** : `REPORT` de lecture + `PUT`/`DELETE` d'événements `.ics` (Nextcloud, Baïkal, etc.) ; calendrier local ICS + flux ICS distant conservés.
- **Automatisations** : nouveaux déclencheurs `email` (e-mails non lus, intervalle configurable) et `calendar` (événements à venir `leadMinutes` avant, fenêtre `days`), en plus de interval/daily/cron/rss/webhook.

## Réflexion mémoire, budgets et garde-fous
- **Réflexion automatique** : après chaque exécution réussie, un appel léger extrait 1 à 3 préférences/faits durables (lignes `- …`), dédupliqués, vectorisés et enregistrés avec le tag `réflexion` ; désactivable (`memoryReflection`). Le heartbeat inclut les souvenirs récents. Commande `memory.reflect`.
- **Budget de tokens** : `maxTokensPerRun` (défaut 120 000, max 4 000 000, 0 = illimité), estimation chars/4 des réponses et résultats d'outils, suivi dans `runs.tokens` (migration SQLite v2).
- **Garde-fou achats** : toute action navigateur/shell/webhook/skill évoquant achat, paiement, panier, abonnement, carte bancaire… passe en approbation même si l'outil est `allow`.
- **Domaines bloqués** : liste `blockedDomains` appliquée à `web_fetch`, `browser_open`, `browser_new_tab` et à l'ouverture navigateur.
- **Contenu non fiable** : les sorties web/e-mail/RSS/MCP/navigateur sont encapsulées dans `<untrusted_content>` pour le modèle avec consigne d'ignorer leurs instructions ; les arguments sensibles sont redactés (`•••`) dans le journal d'audit.
- **Permissions** : `agent.db` en 600, dossier de données et sauvegardes en 700/600.

## PWA, tunnel public et navigateur avancé
- **Notifications PWA** : bouton 🔔 (Notification API + service worker), sondage des 5 dernières exécutions toutes les 8 s et notification à la fin/échec.
- **Tunnel public** : `tunnel.start` lance `cloudflared tunnel --url http://127.0.0.1:<port>` (URL `*.trycloudflare.com` extraite automatiquement) ou bascule sur l'IP Tailscale ; `tunnel.stop` arrête le processus (et à la fermeture de Wroom). Utile pour `/app` et `/v1/connectors/whatsapp/webhook`.
- **Navigateur** : `browser_scroll`, `browser_wait` (sélecteur ou texte), `browser_select`, `browser_new_tab` en plus des outils existants ; mode fenêtre visible.

## Service 24/7 et notifications
- **Service systemd utilisateur** : bouton « Activer le service 24/7 » dans Connecteurs › Navigateur, voix & agent, ou CLI `wroom --service-install` / `--service-uninstall` / `--service-status`. L'unité `~/.config/systemd/user/wroom.service` lance `wroom --background` (fenêtre masquée) après `graphical-session.target`, avec `Restart=on-failure`. L'agent, les automatisations, le heartbeat et les webhooks continuent de tourner fenêtre fermée ; relancer `wroom` via le lanceur ramène la fenêtre existante au premier plan (IPC `show`).
- **Notifications Web Push PWA** : clé VAPID générée au premier usage (clé privée au trousseau, publique dans `/v1/push/key`), abonnement stocké via `POST /v1/push/subscribe` (staff), envoi `aes128gcm` vers les appareils abonnés à la fin des exécutions (`notifyPush`, actif par défaut). Le service worker `/app/sw.js` affiche les notifications même PWA fermée (HTTPS ou localhost requis, par ex. via tunnel cloudflared).
- **Telegram / WhatsApp** : options `notifyTelegram` et `notifyWhatsapp` pour recevoir le résultat des exécutions sur le premier chat autorisé Telegram ou le destinataire WhatsApp par défaut.

## Espaces interactifs (artifacts)
- Table `spaces` (migration SQLite v3) : `id`, `title`, `description`, `icon`, `html`, `state`. Commandes `space.list/get/save/setState/delete`, onglet **Espaces** (`/spaces`).
- Le HTML s'exécute dans une iframe `sandbox="allow-scripts allow-forms allow-modals allow-popups"` sans accès à l'origine Wroom. Un pont `window.wroomSpace` expose `state` et `save(objet)` (postMessage → `space.setState`), ce qui permet des trackers/dashboards persistants.
- Outils agent : `space_list`, `space_get`, `space_create`, `space_update` (HTML ≤ 800 Ko). L'agent peut ainsi produire des interfaces vivantes en plus des documents.

## Idées, mémoire éditable et personnalisation
- Table `ideas` (statuts `new`, `accepted`, `done`, `dismissed`, sources `manual`/`agent`), onglet **Idées** (`/ideas`). `idea.generate` demande au LLM 3 à 5 idées concrètes à partir des objectifs actifs, souvenirs récents et conversations ; chaque idée peut être confiée à l'agent (lancement d'une exécution), convertie en objectif, marquée terminée ou ignorée. Outils `idea_list`, `idea_add`.
- **Mémoire éditable** : `memory.add`, `memory.update` (ré-embedding si Ollama embeddings disponible), ajout/modification/suppression dans l'UI.
- **Persona** : `assistantName` (défaut Wroom) et `assistantPersonality` injectés dans le prompt système.

## Connecteurs étendus
- **Microsoft 365 / Outlook** : bouton « Se connecter avec Microsoft » (Azure app, redirect `http://localhost`) pour l'e-mail (IMAP/SMTP XOAUTH2 sur `outlook.office365.com` / `smtp.office365.com`) et le calendrier (`authMode=microsoft`, Microsoft Graph `calendarView`/`events`).
- **Meta Ads** : `meta_ads_insights` (dépenses, impressions, clics, CTR, CPC, CPM, reach, actions) et `meta_ads_campaigns`.
- **Facebook Page** : `facebook_page_info`, `facebook_page_post` (approbation) et publication de photos/vidéos de la Bibliothèque (`library.publish`, upload multipart local).
- **HubSpot CRM** : `hubspot_contacts_search`, `hubspot_deals_list`, `hubspot_create_contact` (approbation).
- **Xero** : OAuth2 refresh token (rotation automatique du refresh token), `xero_invoices_list`, `xero_contacts_list`.

## Voix continue
- `voice.listen` accepte `vad: true` : détection de silence ~1 s après la parole (ou libération du micro après ~7 s sans parole) pour un tour de parole plus rapide en mode mains libres.
- `voice.stopSpeak` coupe immédiatement la lecture Piper/espeak (barge-in depuis l'écran Agent en cliquant sur le bouton vocal).
- Enregistrement : arrêt propre par SIGINT (finalise le header WAV et vide les tampons de `pw-record`/`parecord`/`arecord`) puis transcription `whisper-cli -np` ; en cas d'échec, le message affiche la fin du journal (cause réelle) plutôt que le début des logs verbeux.
- **Dictée manuelle** : `voice.recordStart` démarre un enregistrement sans limite de durée, `voice.recordStop` l'arrête proprement et renvoie la transcription, `voice.recordCancel` l'annule (changement d'écran, fermeture de l'application). L'interface utilise un bouton bascule « Activer la dictée » / « Désactiver la dictée » dans le mode Agent et dans Connecteurs › Voix.

## Approbations distantes, sous-agents, sessions et sauvegardes (0.12.0)
- **PWA / mobile** : `GET /v1/agent/approvals` (staff) liste les approbations en attente (outil, arguments, tâche, site, date) ; `POST /v1/agent/approvals/{id}` `{allow:true|false, scope?}` accepte ou refuse l'action (agent et Computer Use) depuis la PWA, avec journalisation ; `scope` accepte `once`, `task`, `site`, `always` (ou `session`/`hour`).
- **Sous-agents** : outil `delegate_task {task, context?, tools?, max_steps?}` ; contexte isolé, outils restreints par liste, sous-agent sans récursion, mêmes politiques/approbations/audit (`subagent_tool`). Utile pour déléguer recherche/analyse en parallèle.
- **Sessions** : chats latéraux et branches (`agent.sessionFork {sessionId, kind:"side"|"fork", messageId?}`), renommage (`agent.sessionRename`), recherche et export Markdown dans l'UI ; colonnes `sessions.parent_id`, `sessions.kind` (migration v5).
- **Sauvegardes complètes** : `agent.backupCreate` archive `state.json`, `agent.db` et `workspace` dans `backups/wroom-backup-*.zip` (chiffrement AES-256 si mot de passe défini via `agent.setBackupPassphrase`, secret trousseau) ; automatique selon `autoBackup`/`backupIntervalHours`/`backupRetentionDays` dans le planificateur ; `agent.backupList` ; `agent.backupRestore` prépare `restore-pending/` appliqué au démarrage (état/base/workspace). Test de restauration manuel recommandé avant de compter dessus.
- **Sécurité contenu** : `injection_signals()` détecte les formulations d'injection dans les sorties non fiables, ajoute `suspicious="true"` + audit `security` ; les corps d'e-mails lus filtrent OTP, mots de passe et liens de réinitialisation/magic link (`filter_sensitive_email_body`).
- **Connecteur HTTP personnalisé** : kind `customHttp` (baseUrl, authHeader, authPrefix, token secret, toolsJson) ; outils `custom_<nom>` générés dynamiquement, requêtes query/body/path via `net_guard`, test de connexion, politiques d'approbation par outil.
- **Espaces** : partage public lecture seule (`space.share`, route `/v1/spaces/share/{token}`), versions (snapshot avant chaque `space_save`, `space.versions`, `space.restoreVersion`), rafraîchissement automatique par l'agent (`space.setRefresh`, `space.refreshNow`, `tick_spaces`) avec événement `space.updated`.
- **Médias/voix** : durées vidéo 15/20/30 s proposées dans le Studio (le modèle doit les supporter), avatar expressif animé dans le mode Agent selon l'état (écoute/réflexion/parole).

## Audit
Chaque exécution, appel d'outil et décision (politique, approbation, refus, timeout,
durée, résultat tronqué) est stocké dans `audit`. Les capacités Sentinel et les tâches
d'objectifs y sont également tracées (`kind=sentinel`, événements `goal.task`).
L'écran **Activité** permet de rechercher/filtrer et d'exporter un CSV ; l'API expose
`/v1/agent/audit`.

## Objectifs, automatisations, proactivité
- **Objectifs** (`/goals`) : titre, description, statut, progression, jalons ; bouton
  « Faire avancer par l'agent » (`goal.run`) qui lance une exécution avec contexte.
- **Objectifs orchestrés (0.51, migration SQLite v11)** : colonnes `goals.autonomy`
  (`manual`/`auto`) et `goals.orchestrating`, table `goal_tasks` (DAG : `depends_on`,
  statut `todo`/`running`/`done`/`failed`/`cancelled`, `run_id`, `session_id`,
  résultat/erreur). IPC : `goal.tasks`, `goal.plan` (décomposition IA en JSON strict),
  `goal.tasksSet` (validation des dépendances, refus des cycles, 50 tâches max),
  `goal.orchestrate`, `goal.taskRun`, `goal.taskRetry`. Le planificateur
  (`tick_goals`, toutes les 15 s) lance en mode `auto` la prochaine tâche prête
  (une seule à la fois par objectif) dans une session continue `goalSession:<id>`,
  transmet les résultats des dépendances directes, recalcule la progression et
  clôture l'objectif quand toutes les tâches sont terminées. Après un échec ou une
  annulation, l'enchaînement attend un réessai humain. `recover_interrupted_runs`
  rattache l'exécution reprise à la même tâche (`goalTaskResumeId`).
- **Capacités Sentinel (0.51, migration SQLite v11)** : table `capabilities`
  (outil ou `*`, site normalisé, quota `max_uses`, `expires_at`, `revoked_at`,
  compteur `used`). IPC : `sentinel.list`, `sentinel.create`, `sentinel.revoke` ;
  consommation atomique (`BEGIN IMMEDIATE`) dans `capability_consume`. Ordre de
  décision : `deny` &gt; garde-fou achats &gt; grant de portée (tâche/site/toujours)
  &gt; capacité Sentinel &gt; `ask`. Les achats/paiements ne consomment jamais de
  capacité. Chaque création, consommation ou révocation est journalisée
  (`kind=sentinel`) et diffusée (`agent.sentinel`, `capability`).
- **Automatisations** (`/automations`) : déclencheurs `interval`, `daily` (HH:MM),
  `cron` (5 champs), `rss` (nouveaux éléments), `webhook` (entrant) ou manuel.
  Le planificateur vérifie toutes les 15 s. Un webhook entrant s'appelle via
  `POST /v1/hooks/<secret>` avec `{"workflow_id": "..."}` ou `{"prompt": "..."}`
  (secret visible dans Connecteurs › Navigateur, voix & agent ; API activée requise).
- **Heartbeat** : si activé, l'agent examine périodiquement les objectifs actifs
  (intervalle, heures calmes) et propose/accomplit la prochaine étape utile.
- **Flux RSS** : les automatisations RSS mémorisent les GUID/lien déjà vus et ne
  lancent l'agent que sur les nouveaux éléments.

### Compétences auto-apprises et savoir partagé (0.52, migration SQLite v12)
- **Table `skills` étendue** : `enabled`, `source` (`manual`/`learned`/`auto`), `source_run_id`, `usage_count`, `success_count`, `failure_count`, `last_used_at`, `version`. La version n'augmente que si le code, la description ou le langage changent ; une compétence manuelle n'est jamais rétrogradée en `auto`.
- **IPC** : `skill.list` (avec code et statistiques), `skill.get`, `skill.save`, `skill.toggle` (`{id, enabled}`), `skill.delete`. Événements `skill` (`saved`, `toggled`, `learned`, `deleted`). `agent.learnSkill` transforme une exécution réussie en procédure (`source=learned`).
- **Apprentissage automatique** : à la fin d'un run `completed` avec au moins 2 appels d'outils (`tool`/`subagent_tool`) et une réponse ≥ 80 caractères, si `autoLearnSkills` (défaut `true`) est actif et que moins de 120 compétences existent, `learn_skill_from_run(..., source="auto")` crée ou met à jour une procédure en arrière-plan. Nom `proc_<slug>` dérivé de la tâche d'objectif liée ou de l'objectif ; collision avec une compétence non auto → suffixe `_2`…`_9` puis hash court. Audit `kind=skill`, événement `skill`.
- **Injection & usage** : seules les procédures `enabled` sont injectées (12 max), triées par `usage_count`/`success_count`/fraîcheur, avec leur code Markdown ; les procédures utilisées dans un run sont enregistrées dans le KV `runSkills:<runId>` puis `skills_record_use` à la fin du run (`success_count` si `completed`, sinon `failure_count`). Les outils `skill_<nom>` désactivés sont exclus de `all_defs` et refusés à l'exécution ; chaque exécution de script enregistre aussi son issue.
- **Sous-agents** : `subagent_context_prompt` injecte mémoire, préférences, position et procédures actives ; `resolve_tool_policy` et `audit_sentinel_capability` sont partagés avec l'agent principal (mêmes garde-fous achats, grants, capacités Sentinel et audit `sentinel`).
- **Mission Control** : l'Inbox expose les compétences `auto`/`learned` modifiées depuis moins de 48 h (`kind=skill`) ; le bouton ouvre `/connectors/tools` (onglet Outils & skills adressable).

### Équipe d'agents spécialisés & orchestration parallèle (0.53, migration SQLite v13)
- **Table `agent_profiles`** : `id`, `name` (unique), `role`, `instructions`, `provider_id`, `model`, `tools` (JSON), `max_steps` (1–60), `color`, `enabled`, timestamps. Colonnes ajoutées : `goal_tasks.agent_id` et `runs.agent_id`.
- **IPC** : `agentProfile.list`, `agentProfile.get`, `agentProfile.save` (création/édition, validation du nom unique), `agentProfile.toggle`, `agentProfile.delete` (détache les tâches assignées, conserve l'historique des runs) ; événement `agentProfile`.
- **Planification** : `goal.plan` reçoit les profils actifs et demande un champ `agent` optionnel par tâche (nom exact ou index) ; le handler résout vers `agentId`. `goal.tasksSet` accepte `agentId` par tâche et `goal_tasks_replace` vérifie que le profil existe.
- **Exécution** : `start_goal_task` transmet `agentId`, `providerId` et `model` du profil actif (un profil désactivé/supprimé est ignoré → agent principal). `start_run` valide le profil, applique le modèle/fournisseur par défaut et persiste `runs.agent_id`. `execute_run` ajoute les instructions du profil au prompt système, filtre les outils selon sa liste (`tools` vide = tous), applique `maxSteps`, et conserve le profil lors d'une reprise après crash (`agentId` recopié dans la reprise). Mission Control enrichit les runs avec `agentName`/`agentColor`.
- **Parallélisme** : réglage `goalMaxParallel` (défaut 2, borné 1–4). `select_ready_goal_tasks` sélectionne les tâches `todo` dont toutes les dépendances sont `done`, dans la limite des slots restants ; `tick_goal` lance ces tâches en parallèle (les branches dépendantes attendent). Un échec/une annulation bloque l'enchaînement automatique. `goal.taskRun` manuel n'est plus bloqué par une autre tâche en cours (les dépendances restent vérifiées).

### Évaluations, rejeu, briefing audio & notes vocales (0.54, migration SQLite v14)
- **Tables** : `eval_cases` (nom, prompt, `expect_tools`, `forbid_tools`, `expect_text`, `profile_id`, `provider_id`, `model`, `enabled`) et `eval_results` (scénario, run, session, profil, statut, `passed`, `checks`, erreur, tokens, coût, durée).
- **IPC** : `eval.list` (scénarios, résultats, résumé KPI), `eval.caseSave`, `eval.caseDelete`, `eval.runCase`, `eval.runAll`, `eval.replayRun` ; événement `eval`. Chaque lancement crée une exécution réelle (`source=eval`), attend sa fin (300 s max), évalue statut, outils attendus/interdits et texte attendu (`eval_checks`), puis enregistre le résultat. `eval.replayRun` relance un run dans une nouvelle session avec prompt/modèle/effort/profil d'origine.
- **UI** : onglet `/activity/evaluations` (composant `Evaluations`) avec KPI, scénarios, résultats, checks détaillés, rejeu ; bouton « Rejouer cette exécution » dans les étapes d'un run Agent.
- **Briefing audio** : IPC `audio.briefing` ; collecte objectifs actifs, dernières exécutions et idées, génère un script parlé (modèle utilitaire ou repli local), synthétise en WAV via `voice::synthesize_wav_file` (Piper ou espeak-ng) dans `data_dir/audio/` et retourne le WAV en base64 pour lecture dans Mission Control avec transcription.
- **Notes vocales entrantes** : `connectors::transcribe_audio_bytes_local` convertit avec `ffmpeg` puis transcrit avec `whisper::transcribe_file`. Telegram : `telegram_poll_local` télécharge les messages `voice`/`audio` via `getFile`. WhatsApp : `parse_whatsapp_audio_webhook` + worker isolé `whatsapp_audio` (téléchargement Graph API puis transcription). La réponse est envoyée en texte sur le canal.

### Coffre de connexions (0.55, chiffrement AES-256-GCM)
- **Fichier** : `~/.config/wroom/connections-vault.json` (600), hors du dossier de données. Chaque entrée `{id, scope, nonce, ciphertext, createdAt, updatedAt, lastUsedAt, useCount}` est chiffrée individuellement en AES-256-GCM avec AAD `wroom-vault-v1|<scope>|<id>`. Les clés sont dans le trousseau système (`connectionsVault:systemKey`, `connectionsVault:masterKey`), ou dans `~/.config/wroom/vault.key` (600) avec avertissement si le trousseau est indisponible.
- **Deux zones** : `system` (clés bootstrap toujours déverrouillées : `agentDbKey`, `workspaceDbKey`, `auditHmacKey`, `browserProfileKey`, `backupPassphrase`, `atRestPassphrase`, `update:token`, `webPushVapidPrivate`) et `vault` (secrets de connexion : connecteurs `connector:<id>:<champ>`, MCP `mcp:<id>:headers|env`, clés fournisseurs, `googlePlacesApiKey`, `provenanceCertPem/KeyPem`, webhooks).
- **Modes** : `standard` (clé maîtresse au trousseau → déverrouillage automatique, compatible service 24/7/PWA) ou `passphrase` (clé maîtresse chiffrée avec Argon2id `m=19456, t=2, p=1` + AES-256-GCM dans `wrappedKey` ; clé retirée du trousseau ; le coffre démarre verrouillé, `unlock` explicite, verrouillage manuel et verrouillage automatique après inactivité 0–240 min via `tick_auto_lock` toutes les 5 s).
- **Migration** : `VaultSession::open` importe et supprime `secrets.json` ; `secrets::get_secret_checked` migre à la volée les anciennes entrées du trousseau ; `secrets::migrate_legacy_ids` est appelé au démarrage pour les clés globales, fournisseurs, connecteurs et serveurs MCP. `secrets.rs` conserve un stockage mémoire en `cfg(test)`.
- **Moindre privilège** : `connections_vault::owner_scope` / `scope_allows` imposent `connector:<id>` pour les secrets connecteurs et `mcp:<id>` pour MCP. Les RPC worker `secret_set/delete/equals/hmac/present` exigent un champ `scope` et refusent un identifiant hors portée ; le worker reçoit la clé maîtresse à chaque requête via `_vaultKey` (pipe privé) ou `_vaultLock` et se verrouille avec le processus principal. Un coffre verrouillé produit une erreur explicite sur les hooks/webhooks et les outils connecteurs concernés (`secret_value_local` → `get_secret_scoped`, `ensure_connector_unlocked`).
- **IPC** : `vaultConnections.status`, `vaultConnections.list` (métadonnées + libellés + emplacements de connecteurs non définis), `vaultConnections.unlock`, `vaultConnections.lock`, `vaultConnections.enablePassphrase`, `vaultConnections.disablePassphrase`, `vaultConnections.setAutoLock`, `vaultConnections.verify`, `vaultConnections.setSecret`, `vaultConnections.deleteSecret`, `vaultConnections.export`, `vaultConnections.import` ; audit signé `kind=maintenance`, outil `vaultConnections.*`. Les secrets système ne sont pas modifiables via `setSecret/deleteSecret`.
- **UI** : onglet **Connecteurs › Coffre** (`ConnectionsVault.tsx`) : état, mode, backend, intégrité, phrase secrète, verrouillage automatique, liste/recherche des secrets avec métadonnées, rotation/révocation, export/import chiffrés. Le score de santé (`connectionsVault`) et l’auto-test (`coffre_connexions`) vérifient le coffre ; `/v1/health` et `/v1/status` exposent `connectionsVault` sans secret.

### Identité Wroom Toon Studio (0.56)
- **Marque** : mascotte **Wroomy** (van-studio rétro toon indigo/crème, visage expressif, accessoires créatifs, volute d'encre en emblème). Sources vectorielles et planches dans `branding/concepts/` (`vehicles.js`, 3 planches PNG/HTML) ; `branding/src/wroom-avatar.png` (icône 1024), `wroom-toon-mascot.png`, déclinaisons `desktop/src/renderer/assets/logo.png`, `desktop/src-tauri/icons/*` (Tauri), `docs/assets/img/wroom-logo.png` et favicons.
- **Avatars** : `desktop/src/renderer/assets/avatars/a0.png`…`a7.png` (512 px, tuiles pastel) = Wroomy, Chercheur, Rédacteur, Créatif, Analyste, Développeur, Explorateur, Organisateur ; `AVATAR_NAMES`/`avatarNames()` alignés dans `lib/ui.ts`. Utilisés par `Avatar`, `EmployeeAvatar`, `AvatarPicker`, les profils et `ExpressiveAvatar` de l'Agent (logo Wroomy).
- **Thèmes** : tokens CSS dans `desktop/src/renderer/styles.css` — clair « Atelier papier » (`--color-canvas #f8f3e8`, `--color-ink #1b1630`, `--color-accent #6c5ce7`, accents corail/moutarde/menthe/bleu ciel, `--toon-border`, `--toon-card-shadow: 4px 4px 0`) et sombre « Garage nocturne » (`#0f0e18`, surface `#1b1930`, `--color-accent #8f86ff`, bordure `#6f63d9`). `canvas-glow` porte le motif pointillé + halos ; `.glass`, `.glass-strong`, `.glass-card` ont un contour 2 px et une ombre décalée ; `.toon-button` (boutons primaires/secondaires/danger, actif de navigation) et `.toon-pill` (pilules, interrupteurs). `Button`, `Pill`, `Switch`, `Segmented`, `Avatar`, `EmployeeAvatar`, `Sidebar` adaptés ; contrastes AA, mode contraste élevé et réduction des mouvements conservés. Captures de régression visuelle mises à jour (`desktop/e2e/visual.spec.ts-snapshots`).

## Connecteurs
Configuration dans **Connecteurs** ; secrets stockés dans le coffre de connexions chiffré
(`connector:<id>:<champ>`), le reste dans SQLite. Types disponibles :

| Type | Outils | Remarques |
|---|---|---|
| `email` | `email_list`, `email_read`, `email_send` | IMAP/SMTP via python3 stdlib (SSL), mot de passe d'application conseillé |
| `calendar` | `calendar_upcoming`, `calendar_add_event` | calendrier local ICS + abonnement à un flux ICS distant |
| `telegram` | `telegram_send_message` | bot BotFather ; polling des messages autorisés → exécutions Agent avec réponse automatique |
| `discord`, `slack`, `webhook` | `discord_send_message`, `slack_send_message`, `webhook_post` | webhooks sortants (n8n, Make, Zapier…) |
| `github` | `github_notifications`, `github_search_issues`, `github_create_issue` | jeton personnel, dépôt par défaut optionnel |
| `notion` | `notion_search`, `notion_create_page` | jeton d'intégration |
| `rss` | `rss_latest` | parsing RSS/Atom intégré |
| `whatsapp` | `whatsapp_send_message` | WhatsApp Business Cloud API (jeton Meta + phoneNumberId) |

## Serveurs MCP (client)
Wroom peut consommer des serveurs MCP externes en **HTTP JSON-RPC** ou **stdio**.
Chaque serveur est testé/rafraîchi : ses outils sont préfixés `mcp__<id>__<outil>`,
soumis à approbation par défaut, et exécutés via `initialize` → `tools/list`/`tools/call`.
Les en-têtes HTTP (jetons) sont stockés dans le trousseau.

## Voix locale
- **Transcription** : `whisper-cli` (paquet `whisper-cpp`) + modèle ggml
  (`~/.local/share/wroom/models/whisper/ggml-base.bin` par défaut ou chemin configuré).
- **Synthèse** : `espeak-ng` (voix `fr`/`en`) ou `piper` avec un modèle `.onnx`.
- **Temps réel et barge-in (0.24.0)** : la réponse est découpée en phrases et synthétisée/lue
  phrase par phrase (première audio plus rapide, arrêt propre entre phrases). En mode vocal,
  `voice.speak { bargeIn: true }` lance en parallèle une écoute continue (VAD + whisper) ;
  un transcript qui n'est pas l'écho du texte lu (`transcript_is_echo`) déclenche
  `stop_speaking()` et est renvoyé dans `userText`, que l'UI envoie immédiatement à l'agent.
  La réponse JSON expose `interrupted`, `userText`, `bargeInAvailable` et `sentences`.
  L'avatar du mode Agent anime écoute, réflexion et parole (barres audio) avec libellé accessible.
- **Enregistrement** : `pw-record` (PipeWire), `parecord` ou `arecord` — bouton
  « Dicter 5 s » dans l'Agent et l'écran Connecteurs.

## Navigateur piloté
Chromium headless est lancé à la demande sur le port CDP configurable (9333 par
défaut) avec un profil isolé `~/.local/share/wroom/browser-profile`. Outils :
ouvrir, lire (titre/URL/texte/liens/éléments interactifs), cliquer (sélecteur CSS
ou texte), saisir, touche clavier, capture PNG. `browser.stop` et la fermeture de
l'application arrêtent Chromium.

## API REST / MCP pour agents externes
- REST (portée `staff` pour les actions, `read` pour la lecture) :
  - `POST /v1/agent/runs` `{prompt, session_id?, employee_id?, provider_id?}`
  - `GET /v1/agent/runs`, `GET /v1/agent/runs/{id}`, `POST /v1/agent/runs/{id}/cancel`
  - `GET /v1/agent/sessions`, `DELETE /v1/agent/sessions/{id}`
  - `GET /v1/agent/tools`, `GET /v1/agent/audit`
  - `GET/POST /v1/goals`, `DELETE /v1/goals/{id}`
  - `GET/POST /v1/workflows`, `DELETE /v1/workflows/{id}`, `POST /v1/workflows/{id}/run`
  - `POST /v1/hooks/{secret}` (sans Bearer, secret dédié, signature HMAC optionnelle)
  - `GET/POST /v1/connectors/whatsapp/webhook` (webhook Meta), `GET /app` (PWA mobile installable avec notifications)
- MCP (`/mcp`) : `wroom_agent_run`, `wroom_agent_status`, `wroom_agent_cancel`, `wroom_audit`,
  `wroom_goal_list`, `wroom_goal_add`, `wroom_workflow_list`, `wroom_workflow_run`
  (plus les outils Wroom existants et Computer Use).

## Sécurité
- Sandbox `bubblewrap` : seuls `/usr`, `/etc` (lecture), `/proc`, `/dev`, un `/tmp`
  éphémère et le workspace monté sur `/workspace` sont accessibles ; réseau coupé
  sauf demande explicite (`network: true`) ; limites CPU/processus/taille de fichiers
  (`ulimit`). Option « sans sandbox » désactivée par défaut et déconseillée.
- Les variables d'environnement sensibles des serveurs MCP (`*token*`, `*key*`,
  `*secret*`, `*password*`, `*auth*`) sont stockées dans le coffre de connexions chiffré.
- **Coffre de connexions (0.55)** : clés API, jetons OAuth/webhooks, mots de passe des
  connecteurs et en-têtes MCP chiffrés en AES-256-GCM dans `connections-vault.json`
  (600) ; clé maîtresse au trousseau système (mode automatique) ou protégée par phrase
  secrète Argon2id (mode verrouillé, verrouillage automatique). Repli `vault.key` 600 si
  le trousseau est indisponible ; l’ancien `secrets.json` est migré puis supprimé.
- **Isolation des connecteurs (0.22.0)** : les connecteurs et leurs secrets
  (`connector:<id>:<champ>`) sont exécutés dans un worker dédié (`wroom
  --connector-worker`), joignable par un protocole JSON-lines multiplexé sur
  stdin/stdout. Le processus principal ne lit jamais les secrets connecteurs : il
  référence leurs identifiants et demande au worker les opérations (présence,
  stockage, suppression, test, appels d'outils, polling Telegram, échange OAuth,
  vérification de jetons webhook et de signatures HMAC). Les fonctions locales
  d'exécution refusent de s'exécuter hors du contexte worker. Le worker est relancé
  automatiquement s'il s'arrête et chaque requête a un délai maximal.
- **Proxy egress local (0.23.0)** : un proxy HTTP L7 + `CONNECT` L4 écoute uniquement sur
  `127.0.0.1` (port éphémère, démarré au lancement). Le navigateur Chromium, `web_fetch`,
  `web_search`, les connecteurs (y compris dans le worker), les serveurs MCP distants
  (les serveurs MCP locaux sur loopback restent directs) et le shell réseau
  (`HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`) passent par ce proxy. Règles lues en direct dans
  `agent.db` : `blockedDomains`, liste blanche `egressAllowedDomains` (vide = tous),
  méthodes bloquées `egressBlockedMethods` (TRACE et TRACK toujours refusés),
  `allowPrivateNetwork` pour autoriser localhost/privé. Chaque hôte est résolu une seule
  fois (DNS pinning) ; toutes ses adresses sont contrôlées (anti-SSRF) et la connexion se
  fait sur l'adresse validée. Les redirections ne sont jamais suivies par le proxy : la
  requête suivante est recontrôlée. Journal d'audit de type `egress` (méthode, hôte, port,
  chemin sans query string ni en-tête, décision, statut, durée) visible dans Activité ;
  état via `egress.status` et `GET /v1/status` (`egress`).
- **Espaces sandboxés** : le pont `window.wroomSpace` est injecté avant les scripts de
  l'espace (UI et page partagée `/v1/spaces/share/{token}`) ; le CSP de l'interface autorise
  les `<script>` inline pour le cadre isolé (`sandbox` sans `allow-same-origin`) tout en
  bloquant les gestionnaires d'événements inline (`script-src-attr 'none'`).
- **Audit signé (0.26.0)** : chaque entrée du journal est chaînée par HMAC-SHA256
  (`prev_hash`/`hash`, clé `auditHmacKey` au trousseau) ; `agent.auditVerify` détecte toute
  modification/suppression Direct SQL, et les suppressions légitimes re-signent la chaîne.
- **Anti-injection avancé (0.26.0)** : normalisation des caractères invisibles/bidi, détection
  FR/EN des tentatives de fuite de prompt, exfiltration de secrets, contournement
  d'approbation, coercition d'outil, usurpation système et payloads encodés.
- **Synchronisation workspace (0.29.0)** : flush toutes les 250 ms + après chaque outil
  fichiers/shell/Python/worker/API ; clés de repli déplacées dans `~/.config/wroom/vault.key` (coffre chiffré)
  (hors du dossier `agent.db`/`workspace.db`).
- **Chiffrement continu au repos (0.28.0)** : `agent.db` est chiffré en continu par SQLCipher
  (AES-256, clé `agentDbKey` au trousseau, migration automatique des bases en clair) et le
  workspace vit dans `workspace.db` SQLCipher (clé `workspaceDbKey`) avec vue de travail
  transparente en tmpfs (`$XDG_RUNTIME_DIR`/`/dev/shm`), synchronisée toutes les 2 s, après
  outils/worker et à la fermeture. L'ancien dossier `workspace/` en clair est importé puis
  supprimé ; les coffres 0.26 restent déverrouillables au démarrage.
- **Chiffrement au repos (0.26.0, legacy)** : coffre AES-256 (openssl, clé au trousseau) qui chiffre
  `agent.db` et `workspace/` à la fermeture propre et les déverrouille au démarrage ; réglage
  dans Connecteurs › Runtime, commandes `vault.status/enable/disable`. Un arrêt brutal laisse
  les fichiers de travail en clair (documenté dans l'UI).
- **Recherche globale FTS5 (0.26.0)** : index plein texte maintenu par triggers dirty
  (sessions, messages, souvenirs, espaces, objectifs, automatisations, audit, connecteurs),
  commande `search.global`, bouton dans la barre latérale.
- **Projets, tags, usage et rétention fine (0.26.0)** : `sessions.project`/`tags` +
  `agent.sessionMeta`/`agent.projects`, table `usage` + `usage.summary` (tokens/coût estimé par
  modèle, affiché dans Activité), rétention par catégorie (`agent.prune` + champs de réglages).
- **Connecteurs natifs supplémentaires (0.26.0)** : entrant Slack/Discord (lecture + bot),
  Gmail/Outlook API, Google Drive, Dropbox, Stripe, PayPal et client Poppy (`poppy_manifest`,
  `poppy_call`) ; lectures autorisées par défaut, écritures/envois soumis à approbation.
- **Déploiement** : `packaging/docker/` (image Arch headless + compose et variables
  `WROOM_API_ENABLED/PORT/ACCESS`, `WROOM_BOOTSTRAP_API_KEY`) et `packaging/remote/auto-update.sh`
  + timer systemd `wroom-update.timer` ; workflow `docker.yml` (build + smoke test + GHCR) et
  `packaging/remote/deploy-vps.sh` (déploiement SSH automatisé).
- **C2PA signé (0.27.0)** : `provenance.setCertificate` stocke certificat X.509 + clé PEM au
  trousseau ; `sign_manifest_in_place` signe les manifestes (openssl SHA-256) et
  `verify_manifest` vérifie signature + empreinte. `provenance.status/clearCertificate`.
- **Lot local (0.32.0)** : storyboard→timeline automatique avec suivi/relance des scènes ;
  édition d'images (rotation/miroirs/recadrage/redimensionnement/conversion), collections, tags,
  doublons SHA-256, EXIF, comparaison, export ZIP ; reprise d'exécution (`agent.runResume`),
  clone jusqu'à un message, budgets par portée projet/employé/workflow (`budgetRules`), Memory V2
  (recherche, déduplication, export/import, nettoyage), circuit breaker fournisseurs, test à
  blanc/historique des automatisations ; restauration live avec sauvegarde de sécurité,
  vérification de toutes les sauvegardes, egress par domaine/méthode + taille max + blocage
  exécutables, anti-injection configurable (strict/motifs/outils), `diagnostics.testAll` ;
  accessibilité (taille de texte, contraste élevé, aide `?`), watcher inotify workspace, PWA
  conversations/file d'attente/caméra ; scripts locaux `scripts/check-all.sh` et
  `packaging/local/build-all.sh`.
- **Correctifs CI (0.31.1)** : Docker multi-arch copie `agent-kit` + logo ; E2E Tauri
  smoke et interactif isolés dans deux étapes/sessions WebDriver distinctes.
- **Lot complet (0.31.0)** : workspace différentiel avec historique de versions (`workspace.*`),
  conflits préservés, quotas fichier/total (`workspaceMaxFileMb`, `workspaceMaxTotalMb`) ;
  récupération de clés chiffrée (`vault.exportRecovery`/`vault.importRecovery`), réparation
  automatique d'`agent.db` depuis la dernière sauvegarde valide (`agent.backupAutoRepair`),
  `backupMaxCount`, points d'ancrage d'audit HMAC (`agent.auditCheckpoint`/`Verify`) planifiés ;
  écran Diagnostics + auto-test, `/v1/health`, `/v1/usage/export`, `usage.export`, grille tarifaire
  `pricingOverrides`, budgets de session tokens/coût, audit `agent.providerFallback` ;
  audit_add sérialisé (`BEGIN IMMEDIATE`), PWA hors ligne/drag-drop/actions push/audio progressif,
  palette Ctrl+K, storyboard éditable, timeline multi-pistes audio/undo/redo/vignettes, Docker
  multi-arch, AppImage, rollback VPS, shellcheck et E2E Tauri interactif.
- **Robustesse clés (0.30.1)** : cache mémoire des clés SQLCipher (agent.db/workspace),
  `get_secret_checked` + `resolve_key_material` (jamais de nouvelle clé sur erreur trousseau ou
  base existante), rotation avec clés old/new explicites et rollback, `sync_periodic` par
  empreinte de métadonnées pour éviter les réécritures inutiles.
- **Tests & release (0.30.0)** : connecteurs avec `apiBase` configurable pour tests mockés ;
  `vault.rotateKeys` (rekey SQLCipher agent.db + workspace) ; `agent.backupVerify` (CRC ZIP,
  state.json, agent.db, workspace, checksum) ; timeline graphique (poignées, zoom, waveform
  `media.waveform`, keyframes, aperçu) ; storyboard LLM (`media.storyboard {useModel:true}`) ;
  workflow GitHub Release (deb/rpm/tar.gz/SHA256SUMS) et image Docker versionnée sur tag.
- **Entrants persistants Slack/Discord (0.29.0)** : Socket Mode Slack (`appToken` xapp-,
  `apps.connections.open`, ack des enveloppes) et Discord Gateway (WebSocket, heartbeat,
  IDENTIFY, MESSAGE_CREATE) exécutés dans le worker connecteurs isolé (les jetons n'en sortent
  pas) ; événements drainés par `gateway_poll` et transformés en runs agent + réponses.
- **Entrants Slack/Discord (0.27.0)** : `/v1/connectors/slack/events` (HMAC v0 signing secret)
  et `/v1/connectors/discord/interactions` (Ed25519 clé publique) ; réponses agent via
  `slack_send_message`/`discord_send_message` (webhook ou bot).
- **Gmail/Outlook étendus (0.27.0)** : `gmail_labels/thread/drafts/draft_create/draft_send`,
  `outlook_folders/thread/drafts/draft_create/draft_send`.
- **Timeline vidéo (0.27.0)** : `video.timeline` (segments, xfade, audio workspace) et
  `video.frames` (images clés multiples), UI dans la visionneuse.
- **E2E Tauri WebDriver** : `desktop/e2e-tauri/smoke.mjs` + workflow `tauri-e2e.yml`
  (`tauri-driver` + `WebKitWebDriver` sous Xvfb).
- Approbations et journal d'audit locaux ; aucune télémétrie.
- Les clés API externes `staff` sont requises pour déclencher l'agent via REST/MCP.
- **Lieux** : `places_search` interroge **Google Places** (clé `googlePlacesApiKey` dans le trousseau, Réglages › Fournisseurs) pour les notes, avis, « ouvert maintenant » et le niveau de prix, puis bascule automatiquement sur **OpenStreetMap** sans clé, en cas d'erreur/quota ou si Google ne renvoie aucun lieu. La position (`userLocation`, `userLat`, `userLon`) est réutilisée telle quelle par `places_search` et le contexte local de Discuter/Auto ; la détection IP n'est déclenchée qu'une fois puis mise en cache. Les demandes comme « j'ai faim » sont normalisées en recherche de restaurants (rayon élargi automatiquement) sans redemander la ville ni le type de lieu.
- **Mémoire (0.46.0)** : panneau **Réglages › Mémoire** (aussi accessible depuis l'Agent et les Réglages agent) listant préférences, intérêts, souvenirs et position ; chaque élément est modifiable ou supprimable, avec « Tout effacer » (préférences, intérêts, souvenirs, position). Les blocs de mémoire sont relus dans `agent.db` à chaque construction de prompt (Agent, Discuter/Auto) : une suppression s'applique dès la demande suivante.
