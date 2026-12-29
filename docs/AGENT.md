# Plateforme agent (Wroom 0.5.0)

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
   - approuvé dans la fenêtre Wroom si nécessaire (portée « demander »),
   - exécuté avec timeout, puis journalisé dans `audit` et renvoyé au modèle.
4. La boucle continue jusqu'à la réponse finale, l'annulation, le nombre maximal
   d'étapes (`maxSteps`, 12 par défaut) ou une erreur. Une réponse vide est relancée
   jusqu'à deux fois avant échec explicite.
5. Le résultat est notifié (notification système) et, pour Telegram, renvoyé dans le chat.

L'écran **Agent** montre les sessions, le plan (cases à cocher), les appels d'outils
(arguments/résultats) et permet d'arrêter une exécution ou de dicter 5 s.

## Outils intégrés

| Catégorie | Outils |
|---|---|
| Plan | `update_plan` |
| Fichiers (workspace `~/.local/share/wroom/workspace`) | `list_files`, `read_file`, `write_file`, `delete_file` |
| Sandbox (`bubblewrap`, réseau coupé par défaut) | `run_shell`, `run_python` |
| Web | `web_fetch`, `web_search` (DuckDuckGo ou SearXNG configuré) |
| Navigateur Chromium/CDP | `browser_open`, `browser_read`, `browser_click`, `browser_type`, `browser_key`, `browser_screenshot` |
| Documents (`~/.local/share/wroom/documents`) | `create_document` (md, html, pdf, docx, xlsx, pptx, txt) |
| OCR | `ocr_image` (tesseract) |
| Voix | `voice_transcribe` (whisper.cpp), `voice_speak` (espeak-ng / Piper) |
| Mémoire | `memory_save`, `memory_search` (embeddings Ollama, repli mots-clés) |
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

## Audit
Chaque exécution, appel d'outil et décision (politique, approbation, refus, timeout,
durée, résultat tronqué) est stocké dans `audit`. L'écran **Activité** permet de
rechercher/filtrer et d'exporter un CSV ; l'API expose `/v1/agent/audit`.

## Objectifs, automatisations, proactivité
- **Objectifs** (`/goals`) : titre, description, statut, progression, jalons ; bouton
  « Faire avancer par l'agent » (`goal.run`) qui lance une exécution avec contexte.
- **Automatisations** (`/automations`) : déclencheurs `interval`, `daily` (HH:MM),
  `cron` (5 champs), `rss` (nouveaux éléments), `webhook` (entrant) ou manuel.
  Le planificateur vérifie toutes les 15 s. Un webhook entrant s'appelle via
  `POST /v1/hooks/<secret>` avec `{"workflow_id": "..."}` ou `{"prompt": "..."}`
  (secret visible dans Connecteurs › Navigateur, voix & agent ; API activée requise).
- **Heartbeat** : si activé, l'agent examine périodiquement les objectifs actifs
  (intervalle, heures calmes) et propose/accomplit la prochaine étape utile.
- **Flux RSS** : les automatisations RSS mémorisent les GUID/lien déjà vus et ne
  lancent l'agent que sur les nouveaux éléments.

## Connecteurs
Configuration dans **Connecteurs** ; secrets stockés dans le trousseau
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
  - `GET /v1/agent/runs`, `GET /v1/agent/runs/{id}`
  - `GET /v1/agent/tools`, `GET /v1/agent/audit`
  - `GET/POST /v1/goals`, `GET/POST /v1/workflows`, `POST /v1/workflows/{id}/run`
  - `POST /v1/hooks/{secret}` (sans Bearer, secret dédié)
- MCP (`/mcp`) : `wroom_agent_run`, `wroom_agent_status`, `wroom_audit`,
  `wroom_goal_list`, `wroom_goal_add`, `wroom_workflow_list`, `wroom_workflow_run`
  (plus les outils Wroom existants et Computer Use).

## Sécurité
- Sandbox `bubblewrap` : seuls `/usr`, `/etc` (lecture), `/proc`, `/dev`, un `/tmp`
  éphémère et le workspace monté sur `/workspace` sont accessibles ; réseau coupé
  sauf demande explicite (`network: true`). Option « sans sandbox » désactivée par
  défaut et déconseillée.
- Clés API, jetons OAuth/webhooks, mots de passe des connecteurs et en-têtes MCP dans
  le trousseau système (repli `secrets.json` 600).
- Approbations et journal d'audit locaux ; aucune télémétrie.
- Les clés API externes `staff` sont requises pour déclencher l'agent via REST/MCP.
