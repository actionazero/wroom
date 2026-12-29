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
- Les secrets restent dans le trousseau du serveur (ou `secrets.json` 600 en repli).
