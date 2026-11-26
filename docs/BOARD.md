# Tableau de bord Open G HUB

Généré le 2026-11-26 par `scripts/board.py` — dernier commit : `32be412 feat(F-ASG-16): les 60 préréglages d'assignation de G HUB vérifiés par plateforme `.

## Vue d'ensemble

**Catalogue G HUB complet : 32 %** `██████████░░░░░░░░░░░░░░░░░░░░`  
268 fonctions : 77 testées, 16 partielles, 1 hors périmètre, 174 à faire.

| Priorité | Sens | Avancement | | Testées | Partielles | Hors pér. | À faire |
|---|---|---|---|---|---|---|---|
| **P0** | indispensable pour tes appareils (G502, StreamCam) et les profils | 99 % | `████████████████████` | 65 | 2 | 0 | 0 |
| **P1** | courant / utile au plus grand nombre | 21 % | `████░░░░░░░░░░░░░░░░` | 12 | 14 | 1 | 63 |
| **P2** | cloud Logitech, matériel absent ou usage de niche | 0 % | `░░░░░░░░░░░░░░░░░░░░` | 0 | 0 | 0 | 111 |

```mermaid
pie showData title Fonctions du catalogue
    "Testé" : 77
    "Partiel" : 16
    "Hors périmètre" : 1
    "À faire" : 174
```

```mermaid
xychart-beta
    title "Avancement par priorité (%)"
    x-axis ["P0", "P1", "P2"]
    y-axis "%" 0 --> 100
    bar [99, 21, 0]
```

## Par domaine

| Domaine | Fonctions | Avancement | |
|---|---|---|---|
| Accueil et appareils | 14 | 57 % | `█████████░░░░░░` |
| Page appareil (structure commune) | 10 | 83 % | `████████████░░░` |
| Profils et applications | 20 | 62 % | `█████████░░░░░░` |
| Assignations | 24 | 54 % | `████████░░░░░░░` |
| Macros | 18 | 50 % | `████████░░░░░░░` |
| Sensibilité (DPI), taux de rapport et réglage de surface | 17 | 41 % | `██████░░░░░░░░░` |
| LIGHTSYNC (éclairage) | 24 | 17 % | `███░░░░░░░░░░░░` |
| Mémoire intégrée (onboard) | 12 | 46 % | `███████░░░░░░░░` |
| Audio (casques, haut-parleurs, écouteurs) | 13 | 0 % | `░░░░░░░░░░░░░░░` |
| Webcam (StreamCam) | 18 | 39 % | `██████░░░░░░░░░` |
| Micros (Blue / Yeti) | 7 | 0 % | `░░░░░░░░░░░░░░░` |
| Volants, pédaliers et axes HID | 7 | 0 % | `░░░░░░░░░░░░░░░` |
| Batterie, veille et alimentation | 8 | 0 % | `░░░░░░░░░░░░░░░` |
| Appairage, LIGHTSPEED et récepteurs | 9 | 6 % | `█░░░░░░░░░░░░░░` |
| Mises à jour logicielles et firmware (DFU) | 9 | 0 % | `░░░░░░░░░░░░░░░` |
| Scripts Lua | 5 | 40 % | `██████░░░░░░░░░` |
| Intégrations et applets | 7 | 0 % | `░░░░░░░░░░░░░░░` |
| Notifications | 9 | 33 % | `█████░░░░░░░░░░` |
| Paramètres de l'application | 14 | 29 % | `████░░░░░░░░░░░` |
| Onboarding, visites guidées et coach marks | 7 | 14 % | `██░░░░░░░░░░░░░` |
| Rapports de plantage et analytique | 6 | 0 % | `░░░░░░░░░░░░░░░` |
| Liens profonds (deeplinks) | 2 | 0 % | `░░░░░░░░░░░░░░░` |
| Zone de notification (tray) et cycle de vie | 5 | 20 % | `███░░░░░░░░░░░░` |
| Transverse : localisation, accessibilité, chaînes | 3 | 0 % | `░░░░░░░░░░░░░░░` |

## Plateformes (ce qui a réellement tourné)

| Élément | Windows | Linux | macOS |
|---|---|---|---|
| Compilation et tests automatiques | ✅ | ✅ | ⬜ jamais compilé |
| Paquet / installation | ✅ | ✅ (WSL) | ⬜ |
| Interface | ✅ vraie machine | ✅ WSLg | ⬜ |
| Souris HID++ (G502) | ✅ vraie souris | 🟡 code prêt, jamais sur vrai Linux | ⬜ |
| Injection touches / souris | ✅ | 🟡 uinput, jamais sur vrai Linux | 🟡 écrite, jamais compilée |
| Webcam (StreamCam) | ✅ vraie caméra | 🟡 V4L2, jamais sur vraie caméra | ⬜ |
| Jeu au premier plan | ✅ | 🟡 X11 seulement | ⬜ |
| Son (couper sortie / micro) | ✅ vrai micro | 🟡 pactl/wpctl, jamais lancé | ⬜ |
| Scripts Lua | ✅ | ✅ (tests) | ⬜ |

✅ vérifié · 🟡 écrit mais pas vérifié sur vrai matériel · ⬜ pas fait

## Prochaines fonctions (ordre du catalogue)

- [ ] `F-MAC-06` Étape texte et emojis (P1)
- [ ] `F-MAC-07` Étape lancer une application (P1)
- [ ] `F-MAC-08` Étape système (P1)
- [ ] `F-MAC-10` Affichage appui / relâchement (P1)
- [ ] `F-MAC-11` Mode avancé / simple (P1)
- [ ] `F-MAC-17` Macro embarquable (P1)
- [ ] `F-MAC-18` Saisie numérique bornée (P1)
- [ ] `F-DPI-08` Indicateur DPI lumineux (P1)
- [ ] `F-DPI-09` DPI toujours allumé (P1)
- [ ] `F-DPI-10` OSD de changement de DPI (P1)

## Partielles : ce qui reste

- `F-HOM-06` Infobulles de carte (P1) — heures restantes (aucun appareil ne les fournit encore), PowerPlay, volume, état DFU. Seuils 10/30/90 % choisis par Open G HUB (ceux de G HUB ne sont pas connus)
- `F-HOM-14` Assistance appareil / redémarrage (P1) — mode Aux, récepteur à mettre à jour (aucun appareil ne les signale ici)
- `F-DEV-06` Réinitialisation d'usine (P1) — voir la preuve dans le fichier d'état
- `F-PRO-12` Notification d'activation de profil (P1) — la confirmation « continuer de configurer l'ancien profil » (G HUB édite un profil autre que l'actif ; l'UI d'Open G HUB édite toujours le profil actif)
- `F-PRO-14` Fonctionnalités persistantes (verrous par domaine) (P1) — verrous des affectations, de la webcam (déjà par instance), audio
- `F-PRO-16` Script Lua lié au profil (P1) — coloration syntaxique (tree-sitter-lua non activé) ; événements des boutons non détournés (clic gauche/droit natifs) ; G_/M_ (claviers)
- `F-ASG-07` Actions audio (P1) — gain micro, sidetone, graves, aigus, surround, égaliseur, cycle des sorties/entrées (casque Logitech ou API Windows non documentée) ; Linux non testé sur une vraie machine
- `F-ASG-08` Actions éclairage (P1) — LIGHTSYNC on/off des lampes Litra (DEVICE_ASSIGNMENT_NAME_ILLUMINATION_*, pas d'appareil)
- `F-ASG-13` États M (banques M1…Mn) (P1) — touches M1–M3 d'un clavier (HID++ 0x4100/0x4110, pas de clavier pour tester), GetMKeyState/SetMKeyState Lua reliés
- `F-ASG-16` Presets d'assignation (P1) — 14 préréglages casque (gain micro, sidetone, basses, aigus, égaliseur, surround, sortie/entrée audio) sans casque à piloter ; G_SHIFT_DEFAULT et luminosité logicielle volontairement masqués
- `F-ONB-12` État de sauvegarde (P0) — voir la preuve dans le fichier d'état
- `F-PAI-08` Type de connexion affiché (P0) — voir la preuve dans le fichier d'état
- `F-LUA-01` Gestionnaire de scripts (P1) — champ description dans l'UI, limite du nom à 100 caractères (l'agent coupe à 64), limite de 1000 pour la description
- `F-LUA-02` CRUD des scripts (P1) — renommer, décrire et dupliquer depuis l'UI
- `F-LUA-03` Éditeur de code (P1) — import et export de fichier .lua, liens de documentation, coloration syntaxique
- `F-LUA-04` API Lua G-series (P1) — (journalisés « not supported ») : IsModifierPressed, IsKeyLockOn, MoveMouseTo(Virtual), GetMousePosition, Play/Press/Release/AbortMacro, SetBacklightColor, SetMouseDPITable(Index), Get/Set/Increment/DecrementMouseSpeed ; événements G_/M_ des claviers

## Derniers commits

- `32be412` 2026-11-26 — feat(F-ASG-16): les 60 préréglages d'assignation de G HUB vérifiés par plateforme (boutons 4/5 nommés comme G 
- `6730649` 2026-11-26 — feat(F-ASG-15): emplacements molette limités aux touches, touches multimédia et actions souris non PPP (règle 
- `641b5b9` 2026-11-26 — docs: tableau de bord visuel docs/board.html (anneaux, barres par priorité et domaine, plateformes, prochaines
- `aa5ac44` 2026-11-26 — feat(F-ASG-13): banque M par appareil et route /input/<id>/mstate (NO_SUCH_PATH pour une seule banque, comme G
- `61dc4dd` 2026-11-26 — docs: tableau de bord de l'avancement (docs/BOARD.md généré par scripts/board.py : % par priorité et par domai
- `f15f4aa` 2026-11-26 — feat(F-ASG-11): cartes « lancer l'application » (forme G HUB macro.app, lancement multiplateforme, création de
- `6a204c2` 2026-11-25 — feat(F-ASG-10): raccourcis d'édition et verrouillage selon la plateforme (Ctrl sous Windows/Linux, ⌘ sous macO
- `f43d61a` 2026-11-25 — feat(F-ASG-08): carte « cycle de luminosité » (100/66/33/0 % de l'éclairage de l'appareil, par appareil pour l
- `35dfaa9` 2026-11-25 — feat(F-ASG-07): cartes « couper la sortie / l'entrée audio » (Windows IAudioEndpointVolume, Linux pactl/wpctl)
- `370fe9e` 2026-11-25 — feat(F-PRO-16): éditeur de scripts Lua (liste, création, éditeur de code, enregistrer et exécuter, lien au pro

Détail et preuves : `docs/p0-status.md`, `docs/p1-status.md` ; catalogue : `docs/features.md`.
