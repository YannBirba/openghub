# Open G HUB

Logiciel libre de configuration pour les périphériques Logitech G, écrit en
Rust. Il fonctionne sous Windows et Linux, sans compte, sans connexion à un
service en ligne et sans télémétrie.

**[Télécharger](https://yannbirba.github.io/openghub/)** · [Versions](https://github.com/YannBirba/openghub/releases) · [Problèmes connus](https://github.com/YannBirba/openghub/issues)

![Accueil](docs/screenshots/home.png)

| | |
|---|---|
| ![Affectations](docs/screenshots/assignments.png) | ![Éclairage](docs/screenshots/lighting.png) |
| ![Sensibilité](docs/screenshots/dpi.png) | ![Jeux et applications](docs/screenshots/apps.png) |

## Fonctionnalités

- **Souris** : niveaux de DPI et DPI Shift, taux de rapport, affectation des
  boutons, profils en mémoire intégrée, éclairage LIGHTSYNC.
- **Macros** : enregistrement, séquences, répétition, scripts Lua compatibles
  avec l'API G-series.
- **Profils par application** : détection des jeux Steam, Epic, GOG, Heroic et
  Lutris, et changement de profil automatique lorsque le jeu passe au premier
  plan, y compris sous Wine et Proton.
- **Commandes de jeu** : les raccourcis configurés dans le jeu sont importés et
  s'affectent à un bouton en un clic.
- **Webcams** : réglages de l'image, cadrage, aperçu en direct, micro.
- **Mises à jour** : vérification et installation depuis les releases du
  projet, avec contrôle d'intégrité SHA-256.

Le détail de la couverture fonctionnelle est suivi dans le
[tableau de bord](docs/BOARD.md).

## Compatibilité

| Plateforme | État |
|---|---|
| Windows 10 et 11 | Pris en charge |
| Linux (Wayland : KDE Plasma, GNOME, Sway) | Pris en charge |
| macOS (Apple silicon et Intel) | Préversion : interface, profils par application, démarrage avec la session |

Matériel validé : G502 HERO, StreamCam. Les autres périphériques utilisant le
protocole HID++ 2.0 sont pris en charge selon les fonctions qu'ils exposent.

## Installation

Les paquets sont publiés sur la page
[Releases](https://github.com/YannBirba/openghub/releases).

**Windows** : exécuter `OpenGHUB-setup.exe`. L'installation se fait pour
l'utilisateur courant et ne demande pas de droits administrateur.

**Linux** :

```sh
tar -xzf OpenGHUB-linux-x86_64.tar.gz
OpenGHUB-linux/install-linux.sh          # installation dans ~/.local
OpenGHUB-linux/install-linux.sh --udev   # accès aux périphériques sans root (une fois)
```

**macOS** (préversion) :

```sh
tar -xzf OpenGHUB-macos-arm64.tar.gz       # Intel : OpenGHUB-macos-x86_64.tar.gz
OpenGHUB-macos/install-macos.sh          # installation dans ~/Applications/OpenGHUB
```

Guides détaillés : [Windows](docs/windows-install.md) · [Linux](docs/linux-install.md).

## Compilation

Prérequis : une chaîne Rust stable.

```sh
cargo build --release -p ogh-agent -p ogh-ui
cargo test --workspace
```

| Crate | Rôle |
|---|---|
| `ogh-agent` | Service en arrière-plan : périphériques, profils, macros, API WebSocket locale |
| `ogh-ui` | Interface graphique (GPUI) |
| `ogh-hid` | Protocole HID++ |
| `ogh-input` | Saisie synthétique et détection de l'application au premier plan |
| `ogh-model`, `ogh-store`, `ogh-protocol` | Modèle de données, stockage, protocole de l'API |

L'architecture est décrite dans [docs/architecture.md](docs/architecture.md).

## Licence

Distribué sous licence [Apache-2.0](LICENSE).

Projet indépendant, non affilié à Logitech. Logitech, Logitech G, LIGHTSYNC et
LIGHTSPEED sont des marques de Logitech.
