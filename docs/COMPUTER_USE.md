# Computer Use (Wayland)

Computer Use permet à un agent de capturer l'écran et de piloter clavier et
souris sous **Wayland** uniquement. Désactivé par défaut dans
**Réglages → Computer Use**. Chaque action passe par l'approbation de
l'utilisateur (portée « Demander à chaque action ») ou peut être autorisée
automatiquement (portée « Toujours autoriser (Computer Use) »).

## Outils

| Outil | Hyprland / wlroots (Omarchy) | KDE Plasma (KWin) | Paramètres |
|---|---|---|---|
| `screenshot` | `grim` (PNG) | `spectacle -b -n -f -o` (PNG) | `path` optionnel |
| `cursor_move` | `wlrctl pointer move` (delta calculé via `hyprctl cursorpos`, repli `ydotool`) | `ydotool mousemove --absolute` | `x`, `y` |
| `click` | `wlrctl pointer click` | `ydotool click 0xC0/0xC1/0xC2` | `button` (`left`/`right`/`middle`) |
| `type_text` | `wtype -- <texte>` | `ydotool type -f -` (stdin) | `text` |
| `press_key` | `wtype -M/-k/-m` | `ydotool key <code>:1/:0` | `key` (`enter`, `tab`, `ctrl+l`, `ctrl+shift+t`, `f5`…) |

L'outil de capture est choisi automatiquement selon le bureau : `spectacle`
sous KDE Plasma, `grim` sinon. Sous wlroots, Wroom utilise `wtype` + `wlrctl`
et bascule sur `ydotool` si `wlrctl` n'est pas installé. `wlrctl pointer move`
étant relatif, Wroom calcule le déplacement à partir de la position courante
(`hyprctl cursorpos` sous Hyprland) pour respecter les coordonnées absolues
`x`, `y` ; si cette position n'est pas disponible, il bascule sur `ydotool`
pour ce déplacement. Sous KDE Plasma, KWin n'implémentant pas les protocoles
wlroots de `wtype`/`wlrctl`, Wroom utilise `ydotool`.

## Expositions pour les agents

### MCP (`POST /mcp`)

- `wroom_computer_status` — état de la session et des outils
- `wroom_screenshot` — `{ "path"?: "capture.png" }`
- `wroom_cursor_move` — `{ "x": 640, "y": 360 }`
- `wroom_click` — `{ "button"?: "left" | "right" | "middle" }`
- `wroom_type_text` — `{ "text": "bonjour" }`
- `wroom_press_key` — `{ "key": "ctrl+l" }`

Les alias sans préfixe (`screenshot`, `cursor_move`, `click`, `type_text`,
`press_key`) sont également acceptés.

### REST (`/v1`)

- `GET /v1/computer/status` (portée `read`)
- `POST /v1/computer/tool` (portée `staff`) — `{ "tool": "screenshot", "arguments": {} }`

Les outils Computer Use exigent une clé API de portée **staff** (`wsk_…`).
Lorsque Computer Use est désactivé, l'exécution est refusée avec un message
explicite. Depuis la 0.6.0, la modale d'approbation affiche un **aperçu de l'écran**
pour les actions clavier/souris, ramène la fenêtre au premier plan avec une
notification critique, et propose « Toujours autoriser cet outil » pour les appels
passés par l'agent. Avec la portée d'approbation « Demander à chaque action », la
requête attend la décision de l'utilisateur dans la fenêtre Wroom (fenêtre
modale d'approbation, délai maximal 120 s ; un refus ou un délai dépassé
renvoie une erreur).

## Prérequis

- Session Wayland native (`WAYLAND_DISPLAY`) ; X11/XWayland n'est pas pris en
  charge.
- **Hyprland / wlroots (Omarchy)** : `grim` (capture), `wtype` (clavier) et
  `wlrctl` (pointeur, AUR) — ou `ydotool` en repli :
  ```bash
  sudo pacman -S --needed grim wtype
  yay -S --needed wlrctl
  # Repli possible : ydotool (paquet officiel) avec ydotoold et /dev/uinput accessible
  ```
- **KDE Plasma (KWin)** : `spectacle` pour les captures et `ydotool` pour le
  clavier/pointeur :
  ```bash
  sudo pacman -S --needed spectacle ydotool
  sudo usermod -aG input "$USER"
  systemctl --user enable --now ydotool.service
  # Se déconnecter puis se reconnecter pour que le groupe input soit actif.
  ```
  Vérifier que `/dev/uinput` est accessible (`ls -l /dev/uinput` doit montrer
  le groupe `input`) et que `ydotoold` tourne
  (`systemctl --user status ydotool.service`).
- Un binaire absent, un daemon `ydotoold` arrêté, un `/dev/uinput` inaccessible
  ou une session X11 renvoie une erreur claire indiquant quoi installer ou
  vérifier, sans tenter d'exécution. L'écran Réglages › Computer Use affiche
  l'état de chaque outil et permet de tester une capture.

## Sécurité

- Désactivé par défaut ; activation explicite dans Réglages › Computer Use.
- Toutes les actions passent par l'approbation standard de Wroom (portée
  « Demander à chaque action » par défaut) ; la portée « Toujours autoriser »
  est signalée par un avertissement.
- `type_text` transmet le texte après `--` à `wtype` pour éviter toute
  interprétation d'options ; sous KDE, le texte est envoyé sur stdin de
  `ydotool`.
- Les captures sont écrites dans `~/.local/share/wroom/screenshots/` ; tout
  chemin hors de ce dossier (absolu ou avec `..`) est refusé.
- Les clés API donnant accès à Computer Use doivent avoir la portée `staff`.
- Les tests automatisés n'exécutent jamais d'action réelle : ils vérifient les
  commandes construites, les validations d'environnement et l'interface
  d'approbation.
