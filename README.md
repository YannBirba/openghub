# Open G HUB

Alternative libre et open source à Logitech G HUB, écrite en Rust, pour
**Windows** et **Linux** (macOS en cours). Elle règle les souris, claviers,
casques et webcams Logitech G sans compte, sans cloud et sans télémétrie.

> Projet indépendant, **non affilié à Logitech**. « Logitech », « G HUB »,
> « LIGHTSYNC » et « LIGHTSPEED » sont des marques de Logitech. Les images
> d'appareils, catalogues (`assets/ghub`) et textes traduits
> (`assets/locales`) viennent de G HUB et appartiennent à Logitech ; ils sont
> repris pour que l'interface reconnaisse et montre les appareils comme
> G HUB, sans qu'il soit installé.

![Accueil](docs/screenshots/home.png)

## Ce que ça fait

| | |
|---|---|
| ![Affectations](docs/screenshots/assignments.png) | ![Éclairage](docs/screenshots/lighting.png) |
| ![Sensibilité](docs/screenshots/dpi.png) | ![Jeux et applications](docs/screenshots/apps.png) |

- **Souris** : niveaux de DPI, DPI Shift, taux de rapport, boutons
  réaffectables (touches, macros, actions média, commandes de jeu), mémoire
  intégrée (profils écrits dans la souris), éclairage LIGHTSYNC.
- **Macros** : enregistrement, séquences, répétition, macros sur un appui,
  scripts Lua compatibles avec l'API G-series.
- **Profils par jeu** : les jeux Steam, Epic, GOG, Heroic et Lutris sont
  détectés ; le profil bascule tout seul quand le jeu passe au premier plan,
  y compris sous Wine / Proton.
- **Commandes de jeu** : les touches enregistrées par le jeu sont lues
  (Source 2, Source, Unreal), puis assignables à un bouton en un clic
  (« Couteau » de CS2 sur un bouton de la souris, par exemple).
- **Webcam** (StreamCam, C920…) : réglages d'image, cadrage, aperçu en direct,
  micro.
- **Zone de notification**, notifications, raccourcis `openghub://`,
  mises à jour par les releases de ce dépôt (SHA-256 vérifié).

Ce qui est couvert, fonction par fonction : [tableau de bord](docs/BOARD.md).

## Appareils

Vérifiés sur du vrai matériel : **G502 HERO** et **StreamCam**. Le protocole
HID++ 2.0 est commun aux souris et claviers Logitech G récents ; les autres
modèles fonctionnent dans la mesure où ils exposent les mêmes fonctions
(voir [docs/features.md](docs/features.md)).

| Plateforme | État |
|---|---|
| Windows 10/11 | vérifié sur une vraie machine |
| Linux (KDE Plasma, GNOME, Sway ; Wayland) | vérifié sur Fedora 45 KDE, GNOME 51 et Sway en conteneur |
| macOS | une partie du code compile ; pas encore exécuté |

## Installer

**Windows** : télécharger `OpenGHUB-setup.exe` depuis les
[releases](https://github.com/YannBirba/openghub/releases) et le lancer
(installation pour l'utilisateur, sans droits administrateur).

**Linux** : télécharger `OpenGHUB-linux-x86_64.tar.gz`, puis :

```sh
tar -xzf OpenGHUB-linux-x86_64.tar.gz
OpenGHUB-linux/install-linux.sh          # installe dans ~/.local
OpenGHUB-linux/install-linux.sh --udev   # une fois : accès aux appareils sans root
```

Détails : [Windows](docs/windows-install.md), [Linux](docs/linux-install.md).

## Compiler

```sh
cargo build --release -p ogh-agent -p ogh-ui
cargo test --workspace
```

- `ogh-agent` : service en arrière-plan (appareils HID++, webcams, profils,
  macros), API WebSocket locale compatible avec celle de G HUB.
- `ogh-ui` : interface (GPUI).
- `ogh-hid`, `ogh-input`, `ogh-model`, `ogh-store`, `ogh-protocol` : protocole
  HID++, saisie et premier plan par système, modèle de données, stockage.

Architecture : [docs/architecture.md](docs/architecture.md).

## Licence

Le code d'Open G HUB est sous licence [Apache-2.0](LICENSE). Icônes
[Lucide](https://lucide.dev/license). Les fichiers repris de G HUB
(`assets/ghub`, `assets/locales`) restent la propriété de Logitech et ne sont
pas couverts par cette licence.
