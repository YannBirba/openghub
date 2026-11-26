# Tableau de bord Open G HUB

Généré le 2026-11-26 par `scripts/board.py` — dernier commit : `35096d9 docs: état réel des scripts Lua (F-LUA-01 à 04 partiels, faits sous F-PRO-16)`.

## Vue d'ensemble

**Catalogue G HUB complet : 40 %** `████████████░░░░░░░░░░░░░░░░░░`  
268 fonctions : 79 testées, 49 partielles, 11 hors périmètre, 129 à faire.

| Priorité | Sens | Avancement | | Testées | Partielles | Hors pér. | À faire |
|---|---|---|---|---|---|---|---|
| **P0** | indispensable pour tes appareils (G502, StreamCam) et les profils | 99 % | `████████████████████` | 65 | 2 | 0 | 0 |
| **P1** | courant / utile au plus grand nombre | 39 % | `████████░░░░░░░░░░░░` | 14 | 41 | 1 | 34 |
| **P2** | cloud Logitech, matériel absent ou usage de niche | 3 % | `█░░░░░░░░░░░░░░░░░░░` | 0 | 6 | 10 | 95 |

```mermaid
pie showData title Fonctions du catalogue
    "Testé" : 79
    "Partiel" : 49
    "Hors périmètre" : 11
    "À faire" : 129
```

```mermaid
xychart-beta
    title "Avancement par priorité (%)"
    x-axis ["P0", "P1", "P2"]
    y-axis "%" 0 --> 100
    bar [99, 39, 3]
```

## Par domaine

| Domaine | Fonctions | Avancement | |
|---|---|---|---|
| Accueil et appareils | 14 | 73 % | `███████████░░░░` |
| Page appareil (structure commune) | 10 | 83 % | `████████████░░░` |
| Profils et applications | 20 | 65 % | `██████████░░░░░` |
| Assignations | 24 | 54 % | `████████░░░░░░░` |
| Macros | 18 | 67 % | `██████████░░░░░` |
| Sensibilité (DPI), taux de rapport et réglage de surface | 17 | 50 % | `████████░░░░░░░` |
| LIGHTSYNC (éclairage) | 24 | 29 % | `████░░░░░░░░░░░` |
| Mémoire intégrée (onboard) | 12 | 50 % | `████████░░░░░░░` |
| Audio (casques, haut-parleurs, écouteurs) | 13 | 0 % | `░░░░░░░░░░░░░░░` |
| Webcam (StreamCam) | 18 | 39 % | `██████░░░░░░░░░` |
| Micros (Blue / Yeti) | 7 | 0 % | `░░░░░░░░░░░░░░░` |
| Volants, pédaliers et axes HID | 7 | 0 % | `░░░░░░░░░░░░░░░` |
| Batterie, veille et alimentation | 8 | 12 % | `██░░░░░░░░░░░░░` |
| Appairage, LIGHTSPEED et récepteurs | 9 | 6 % | `█░░░░░░░░░░░░░░` |
| Mises à jour logicielles et firmware (DFU) | 9 | 0 % | `░░░░░░░░░░░░░░░` |
| Scripts Lua | 5 | 40 % | `██████░░░░░░░░░` |
| Intégrations et applets | 7 | 0 % | `░░░░░░░░░░░░░░░` |
| Notifications | 9 | 39 % | `██████░░░░░░░░░` |
| Paramètres de l'application | 14 | 50 % | `████████░░░░░░░` |
| Onboarding, visites guidées et coach marks | 7 | 17 % | `███░░░░░░░░░░░░` |
| Rapports de plantage et analytique | 6 | 50 % | `████████░░░░░░░` |
| Liens profonds (deeplinks) | 2 | 25 % | `████░░░░░░░░░░░` |
| Zone de notification (tray) et cycle de vie | 5 | 50 % | `████████░░░░░░░` |
| Transverse : localisation, accessibilité, chaînes | 3 | 50 % | `████████░░░░░░░` |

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

- [ ] `F-MAC-11` Mode avancé / simple (P1)
- [ ] `F-MAC-17` Macro embarquable (P1)
- [ ] `F-DPI-08` Indicateur DPI lumineux (P1)
- [ ] `F-DPI-10` OSD de changement de DPI (P1)
- [ ] `F-LGT-06` Effets logiciels (P1)
- [ ] `F-LGT-16` Effets de démarrage et d'arrêt (P1)
- [ ] `F-LGT-17` Économie d'énergie / extinction des LED (P1)
- [ ] `F-LGT-22` Effets personnalisés sauvegardés (P1)
- [ ] `F-ONB-05` Activer / désactiver un slot (P1)
- [ ] `F-ONB-08` Renommer un profil intégré (P1)

## Partielles : ce qui reste

- `F-HOM-05` Carrousel horizontal (ancien) (P2) — élément sélectionné non persisté, pas de test du carrousel
- `F-HOM-06` Infobulles de carte (P1) — heures restantes (aucun appareil ne les fournit encore), PowerPlay, volume, état DFU. Seuils 10/30/90 % choisis par Open G HUB (ceux de G HUB ne sont pas connus)
- `F-HOM-09` Pilote bloqué / bloqueurs (P2) — `/devices/<id>/blocker/resolve`, résolution assistée
- `F-HOM-12` Image d'appareil préférée (P2) — sélecteur de variante dans l'UI, `preferredImage` jamais lu
- `F-HOM-14` Assistance appareil / redémarrage (P1) — mode Aux, récepteur à mettre à jour (aucun appareil ne les signale ici)
- `F-DEV-06` Réinitialisation d'usine (P1) — voir la preuve dans le fichier d'état
- `F-PRO-06` Jaquettes de jeux (P2) — affiches servies par l'agent (rien sans G HUB installé), test du chargement
- `F-PRO-12` Notification d'activation de profil (P1) — la confirmation « continuer de configurer l'ancien profil » (G HUB édite un profil autre que l'actif ; l'UI d'Open G HUB édite toujours le profil actif)
- `F-PRO-14` Fonctionnalités persistantes (verrous par domaine) (P1) — verrous des affectations, de la webcam (déjà par instance), audio
- `F-PRO-16` Script Lua lié au profil (P1) — coloration syntaxique (tree-sitter-lua non activé) ; événements des boutons non détournés (clic gauche/droit natifs) ; G_/M_ (claviers)
- `F-ASG-07` Actions audio (P1) — gain micro, sidetone, graves, aigus, surround, égaliseur, cycle des sorties/entrées (casque Logitech ou API Windows non documentée) ; Linux non testé sur une vraie machine
- `F-ASG-08` Actions éclairage (P1) — LIGHTSYNC on/off des lampes Litra (DEVICE_ASSIGNMENT_NAME_ILLUMINATION_*, pas d'appareil)
- `F-ASG-13` États M (banques M1…Mn) (P1) — touches M1–M3 d'un clavier (HID++ 0x4100/0x4110, pas de clavier pour tester), GetMKeyState/SetMKeyState Lua reliés
- `F-ASG-16` Presets d'assignation (P1) — 14 préréglages casque (gain micro, sidetone, basses, aigus, égaliseur, surround, sortie/entrée audio) sans casque à piloter ; G_SHIFT_DEFAULT et luminosité logicielle volontairement masqués
- `F-MAC-06` Étape texte et emojis (P1) — sélecteur d'emojis ; l'étape est refusée à l'enregistrement (`macro_card.rs`), donc jamais exécutée
- `F-MAC-07` Étape lancer une application (P1) — l'étape est refusée à l'enregistrement (`macro_card.rs`) ; la carte d'assignation existe (F-ASG-11), pas l'étape de macro
- `F-MAC-08` Étape système (P1) — refusée à l'enregistrement (`macro_card.rs`), pas d'étapes édition / OS
- `F-MAC-18` Saisie numérique bornée (P1) — saisie numérique, limite à 3 chiffres, bornes `numberEntry`, test
- `F-DPI-09` DPI toujours allumé (P1) — effet sur l'appareil, UI
- `F-DPI-11` Taux de rapport sans fil (P2) — `/wireless/<id>/report_rate`, application à l'appareil, UI, avertissement 2 kHz
- `F-DPI-13` Angle snapping (P2) — l'interrupteur ne part pas à l'agent, pas de route `/mouse/<id>/angle_snapping`, pas de test
- `F-LGT-05` Palettes (P1) — la palette perso de l'UI n'est ni lue ni écrite sur `/lighting/palette/custom` (perdue à la relance)
- `F-LGT-12` Synchronisation LIGHTSYNC (P1) — l'interrupteur de l'UI reste local (n'écrit pas de carte de synchro), pas de test UI
- `F-LGT-13` Aperçu sur le canvas (P1) — `/lighting/viewer/state` (erreur), décomposition, test
- `F-LGT-14` Extinction après inactivité (P1) — détection d'inactivité, extinction, interrupteur UI
- `F-LGT-15` Luminosité globale de l'appareil (P1) — luminosité globale appliquée, préréglages 75/50/25/0, UI
- `F-LGT-19` Éclairage en mémoire intégrée (P1) — test de l'éclairage relu, réglage de fréquence 50–100 %
- `F-ONB-06` Restaurer les valeurs par défaut (P1) — restauration d'un seul slot (`/restore_default_profile`)
- `F-ONB-12` État de sauvegarde (P0) — voir la preuve dans le fichier d'état
- `F-BAT-01` Niveau et état de batterie (P1) — lecture réelle de la batterie (HID++ 0x1000/0x1004), `/battery/<id>/state` ; seulement en démo
- `F-BAT-03` Notifications de batterie faible (P1) — le bandeau ignore l'interrupteur, pas de notification système, pas de batterie réelle
- `F-PAI-08` Type de connexion affiché (P0) — voir la preuve dans le fichier d'état
- `F-LUA-01` Gestionnaire de scripts (P1) — champ description dans l'UI, limite du nom à 100 caractères (l'agent coupe à 64), limite de 1000 pour la description
- `F-LUA-02` CRUD des scripts (P1) — renommer, décrire et dupliquer depuis l'UI
- `F-LUA-03` Éditeur de code (P1) — import et export de fichier .lua, liens de documentation, coloration syntaxique
- `F-LUA-04` API Lua G-series (P1) — (journalisés « not supported ») : IsModifierPressed, IsKeyLockOn, MoveMouseTo(Virtual), GetMousePosition, Play/Press/Release/AbortMacro, SetBacklightColor, SetMouseDPITable(Index), Get/Set/Increment/DecrementMouseSpeed ; événements G_/M_ des claviers
- `F-NOT-08` Réglages des notifications (P1) — notifications système réelles, préférences par appareil (`/notifications/devices/config` en erreur), test
- `F-SET-02` Démarrage avec la session (P1) — macOS, test de l'écriture
- `F-SET-04` Langue (P1) — 13 langues proposées sur 20 fichiers, paquets de langue servis par l'agent
- `F-SET-08` À propos (P1) — liens EULA / confidentialité, test du contenu
- `F-SET-09` Mon matériel (P1) — test du clic
- `F-CRA-07` Journal du renderer (P1) — vraie rotation à 10 Mo, test de la limite
- `F-DLK-03` Instance unique (P1) — verrou d'instance unique dans l'UI, transmission de lien, test
- `F-TRY-01` Application de zone de notification (P1) — démarrage de session sous macOS, test
- `F-TRY-02` Menu du tray (P1) — connexions, audio, batterie, « plus »
- `F-TRY-03` Fermer ou quitter (P1) — test côté UI
- `F-X-01` Chaînes servies par l'agent (P1) — chaînes servies par l'agent, paquets par appareil
- `F-X-02` Accessibilité (P1) — libellés et arbre d'accessibilité
- `F-X-03` Échelle d'affichage (P1) — multiplicateur explicite, test du reste

## Derniers commits

- `35096d9` 2026-11-26 — docs: état réel des scripts Lua (F-LUA-01 à 04 partiels, faits sous F-PRO-16)
- `32be412` 2026-11-26 — feat(F-ASG-16): les 60 préréglages d'assignation de G HUB vérifiés par plateforme (boutons 4/5 nommés comme G 
- `6730649` 2026-11-26 — feat(F-ASG-15): emplacements molette limités aux touches, touches multimédia et actions souris non PPP (règle 
- `641b5b9` 2026-11-26 — docs: tableau de bord visuel docs/board.html (anneaux, barres par priorité et domaine, plateformes, prochaines
- `aa5ac44` 2026-11-26 — feat(F-ASG-13): banque M par appareil et route /input/<id>/mstate (NO_SUCH_PATH pour une seule banque, comme G
- `61dc4dd` 2026-11-26 — docs: tableau de bord de l'avancement (docs/BOARD.md généré par scripts/board.py : % par priorité et par domai
- `f15f4aa` 2026-11-26 — feat(F-ASG-11): cartes « lancer l'application » (forme G HUB macro.app, lancement multiplateforme, création de
- `6a204c2` 2026-11-25 — feat(F-ASG-10): raccourcis d'édition et verrouillage selon la plateforme (Ctrl sous Windows/Linux, ⌘ sous macO
- `f43d61a` 2026-11-25 — feat(F-ASG-08): carte « cycle de luminosité » (100/66/33/0 % de l'éclairage de l'appareil, par appareil pour l
- `35dfaa9` 2026-11-25 — feat(F-ASG-07): cartes « couper la sortie / l'entrée audio » (Windows IAudioEndpointVolume, Linux pactl/wpctl)

Détail et preuves : `docs/p0-status.md`, `docs/p1-status.md` ; catalogue : `docs/features.md`.
