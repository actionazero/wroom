# Déploiement Wroom sur un VPS (runtime permanent)

Ce kit permet d'héberger Wroom sur un serveur Linux (VPS/VM) accessible à distance via la PWA et l'API, sans dépendre du cloud Meta.

## Prérequis
- Arch Linux ou dérivé (ou convertir le paquet `.deb` fourni pour Debian/Ubuntu).
- Un accès SSH root/sudo au serveur.
- Optionnel : `cloudflared` ou `tailscale` pour l'accès public sécurisé.

## Installation
1. Copier le paquet Arch `wroom-<version>-1-x86_64.pkg.tar.zst` sur le serveur.
2. Exécuter `sudo ./setup-vps.sh /chemin/vers/wroom-<version>-1-x86_64.pkg.tar.zst`.
3. Le script installe Wroom, Chromium, Xvfb, bubblewrap, active le service systemd `wroom-vps.service` (lance Wroom en mode `--background` dans Xvfb) et affiche les commandes utiles.
4. Se connecter d'abord en local via un tunnel SSH (`ssh -L 47821:127.0.0.1:47821 user@vps`) pour ouvrir l'interface Wroom, activer l'API dans Réglages › API & agent, créer une clé staff et configurer les fournisseurs/connecteurs.
5. Pour l'accès mobile distant : lancer `cloudflared tunnel --url http://127.0.0.1:47821` sur le VPS ou activer Tailscale, puis ouvrir `https://<tunnel>/app` avec la clé staff.

## Sécurité
- Ne jamais exposer le port 47821 en clair sur Internet sans tunnel TLS.
- L'API utilise des clés `wsk_…` hachées SHA-256 et un rate-limit ; révoquez toute clé inutilisée.
- Les secrets restent dans le coffre de connexions chiffré du serveur (clé au trousseau, ou `vault.key` 600 en repli).


## Docker (image headless)
```bash
docker compose -f packaging/docker/docker-compose.yml up -d --build
```
Le conteneur lance Wroom `--background` sous Xvfb, expose l'API/PWA sur `127.0.0.1:47821`
(volume `wroom-data` monté sur `/data`). Variables prises en charge au démarrage :
`WROOM_API_ENABLED=1`, `WROOM_API_PORT`, `WROOM_API_ACCESS=lan`, et
`WROOM_BOOTSTRAP_API_KEY=wsk_…` pour créer une clé staff initiale (hachée SHA-256 dans l'état).

## Mises à jour automatiques
```bash
sudo install -m755 packaging/remote/auto-update.sh /usr/local/bin/wroom-auto-update.sh
sudo cp packaging/remote/systemd/wroom-update.service /etc/systemd/system/
sudo cp packaging/remote/systemd/wroom-update.timer /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now wroom-update.timer
```
Le script interroge le manifeste (GitHub Releases ou `WROOM_UPDATE_MANIFEST_URL`), télécharge le
paquet `.pkg.tar.zst`, vérifie son SHA-256, l'installe et redémarre le service. `--check-only`
permet un test sans installation.


## Déploiement automatisé depuis le poste de développement
```bash
VPS_HOST=mon-vps.example VPS_USER=root VPS_SSH_KEY=~/.ssh/id_ed25519 \
  ./packaging/remote/deploy-vps.sh
```
Le script copie le dernier paquet Arch + `setup-vps.sh` + `auto-update.sh` + unités systemd,
installe le paquet, active `wroom-vps.service` et le timer `wroom-update.timer` à distance.

## Rollback
Avant chaque mise à jour (déploiement ou `auto-update.sh`), le paquet précédemment installé est
conservé dans `/var/lib/wroom/previous.pkg.tar.zst`. Pour revenir à cette version :
```bash
sudo /usr/local/bin/wroom-rollback.sh
# ou avec un paquet explicite :
sudo /usr/local/bin/wroom-rollback.sh --package /chemin/wroom-0.30.1-1-x86_64.pkg.tar.zst
```
`rollback-vps.sh` vérifie le SHA-256 s'il existe un fichier `.sha256`, réinstalle le paquet,
redémarre `wroom-vps.service` (ou `wroom.service`) et conserve la version remplacée comme nouveau
point de retour. Les scripts `packaging/remote/*.sh` sont validés par `shellcheck` en CI.

## Flatpak
Un manifest Flatpak est fourni dans `packaging/flatpak/app.wroom.Wroom.yml` (runtime GNOME 48,
extensions Rust et Node 22). Construction locale :
```bash
flatpak-builder --force-clean --install-deps-from=flathub build-dir packaging/flatpak/app.wroom.Wroom.yml
```
