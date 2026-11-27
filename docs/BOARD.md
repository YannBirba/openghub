# Tableau de bord Open G HUB

Généré le 2026-11-27 par `scripts/board.py` — dernier commit : `ef74e4e docs(F-DPI-13): statut`.

## Vue d'ensemble

**Catalogue G HUB complet : 50 %** `███████████████░░░░░░░░░░░░░░░`  
268 fonctions : 102 testées, 51 partielles, 12 hors périmètre, 103 à faire.

| Priorité | Sens | Avancement | | Testées | Partielles | Hors pér. | À faire |
|---|---|---|---|---|---|---|---|
| **P0** | indispensable pour tes appareils (G502, StreamCam) et les profils | 99 % | `████████████████████` | 65 | 2 | 0 | 0 |
| **P1** | courant / utile au plus grand nombre | 66 % | `█████████████░░░░░░░` | 37 | 43 | 2 | 8 |
| **P2** | cloud Logitech, matériel absent ou usage de niche | 3 % | `█░░░░░░░░░░░░░░░░░░░` | 0 | 6 | 10 | 95 |

```mermaid
pie showData title Fonctions du catalogue
    "Testé" : 102
    "Partiel" : 51
    "Hors périmètre" : 12
    "À faire" : 103
```

```mermaid
xychart-beta
    title "Avancement par priorité (%)"
    x-axis ["P0", "P1", "P2"]
    y-axis "%" 0 --> 100
    bar [99, 66, 3]
```

## Par domaine

| Domaine | Fonctions | Avancement | |
|---|---|---|---|
| Accueil et appareils | 14 | 73 % | `███████████░░░░` |
| Page appareil (structure commune) | 10 | 83 % | `████████████░░░` |
| Profils et applications | 20 | 65 % | `██████████░░░░░` |
| Assignations | 24 | 54 % | `████████░░░░░░░` |
| Macros | 18 | 85 % | `█████████████░░` |
| Sensibilité (DPI), taux de rapport et réglage de surface | 17 | 62 % | `█████████░░░░░░` |
| LIGHTSYNC (éclairage) | 24 | 33 % | `█████░░░░░░░░░░` |
| Mémoire intégrée (onboard) | 12 | 79 % | `████████████░░░` |
| Audio (casques, haut-parleurs, écouteurs) | 13 | 0 % | `░░░░░░░░░░░░░░░` |
| Webcam (StreamCam) | 18 | 47 % | `███████░░░░░░░░` |
| Micros (Blue / Yeti) | 7 | 0 % | `░░░░░░░░░░░░░░░` |
| Volants, pédaliers et axes HID | 7 | 0 % | `░░░░░░░░░░░░░░░` |
| Batterie, veille et alimentation | 8 | 12 % | `██░░░░░░░░░░░░░` |
| Appairage, LIGHTSPEED et récepteurs | 9 | 39 % | `██████░░░░░░░░░` |
| Mises à jour logicielles et firmware (DFU) | 9 | 0 % | `░░░░░░░░░░░░░░░` |
| Scripts Lua | 5 | 70 % | `██████████░░░░░` |
| Intégrations et applets | 7 | 0 % | `░░░░░░░░░░░░░░░` |
| Notifications | 9 | 67 % | `██████████░░░░░` |
| Paramètres de l'application | 14 | 79 % | `████████████░░░` |
| Onboarding, visites guidées et coach marks | 7 | 42 % | `██████░░░░░░░░░` |
| Rapports de plantage et analytique | 6 | 50 % | `████████░░░░░░░` |
| Liens profonds (deeplinks) | 2 | 25 % | `████░░░░░░░░░░░` |
| Zone de notification (tray) et cycle de vie | 5 | 70 % | `██████████░░░░░` |
| Transverse : localisation, accessibilité, chaînes | 3 | 50 % | `████████░░░░░░░` |

## Plateformes (ce qui a réellement tourné)

| Élément | Windows | Linux | macOS |
|---|---|---|---|
| Compilation et tests automatiques | ✅ | ✅ | ⬜ jamais compilé |
| Paquet / installation | ✅ installeur .exe + zip | ✅ RPM + tar.gz (glibc 2.28+) | ⬜ |
| Interface | ✅ vraie machine | ✅ WSLg | ⬜ |
| Souris HID++ (G502) | ✅ vraie souris | 🟡 code prêt, jamais sur vrai Linux | ⬜ |
| Injection touches / souris | ✅ | 🟡 uinput, jamais sur vrai Linux | 🟡 écrite, jamais compilée |
| Webcam (StreamCam) | ✅ vraie caméra | 🟡 V4L2, jamais sur vraie caméra | ⬜ |
| Jeu au premier plan | ✅ | 🟡 KDE, GNOME (extension), Sway/i3, Hyprland, X11 — non vérifié sur vraie machine | ⬜ |
| Son (couper sortie / micro) | ✅ vrai micro | 🟡 pactl/wpctl, jamais lancé | ⬜ |
| Scripts Lua | ✅ | ✅ (tests) | ⬜ |

✅ vérifié · 🟡 écrit mais pas vérifié sur vrai matériel · ⬜ pas fait

## En cours

| ID | Fonction | Qui | Où en est |
|---|---|---|---|
| F-LGT-17 | Extinction des LED configurable par appareil (`/lighting/<id>/power_saving`) | sous-agent (branche wt/lgt17-power) | développement |
| F-LGT-12 | Synchro LIGHTSYNC écrite par l'UI + luminosité globale (F-LGT-15) | sous-agent (wt/lgt12-sync) | développement |
| F-PRO-14 | Verrous persistants : affectations, webcam | sous-agent (wt/pro14-locks) | développement |
| F-CRA-07 | Rotation du journal 10 Mo, fermer/quitter (F-TRY-03), lien vers l'instance unique (F-DLK-03) | sous-agent (wt/cra-try-dlk) | développement |
| F-X-02 | Accessibilité : libellés des boutons icône | sous-agent (wt/x02-a11y) | développement |
| F-NOT-06 | Bandeaux masqués pendant l'onboarding + confirmation de changement de profil (F-PRO-12) | sous-agent (wt/not06-pro12) | développement |
| F-ASG-07 | Cycle de la sortie / entrée audio (Windows, Linux) | sous-agent (wt/asg07-audio) | développement |

## Prochaines fonctions (ordre du catalogue)

- [ ] `F-LGT-06` Effets logiciels (P1)
- [ ] `F-LGT-16` Effets de démarrage et d'arrêt (P1)
- [ ] `F-LGT-22` Effets personnalisés sauvegardés (P1)
- [ ] `F-ONB-11` Effet trop volumineux (P1)
- [ ] `F-CAM-08` Champ de vision (P1)
- [ ] `F-CAM-11` Orientation (portrait) (P1)
- [ ] `F-CAM-12` Mode diffusion / show mode (P1)
- [ ] `F-BAT-02` Minuterie de veille (P1)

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
- `F-MAC-08` Étape système (P1) — catégories souris, audio, éclairage, appareil et Open G HUB du sélecteur système de G HUB
- `F-DPI-10` OSD de changement de DPI (P1) — affichage non encore observé sur une vraie session (appuyer sur DPI+), macOS
- `F-DPI-11` Taux de rapport sans fil (P2) — `/wireless/<id>/report_rate`, application à l'appareil, UI, avertissement 2 kHz
- `F-DPI-13` Angle snapping (P2) — mode logiciel (fonctions de 0x2230 inconnues : valeur seulement gardée), aucun appareil ici ne l'a (G502 : non)
- `F-LGT-12` Synchronisation LIGHTSYNC (P1) — l'interrupteur de l'UI reste local (n'écrit pas de carte de synchro), pas de test UI
- `F-LGT-13` Aperçu sur le canvas (P1) — `/lighting/viewer/state` (erreur), décomposition, test
- `F-LGT-14` Extinction après inactivité (P1) — essai sur la vraie G502 et sous Linux
- `F-LGT-15` Luminosité globale de l'appareil (P1) — luminosité globale appliquée, préréglages 75/50/25/0, UI
- `F-LGT-17` Économie d'énergie / extinction des LED (P1) — luminosité réduite à l'inactivité, `firmwareEffects`, essai sur la vraie G502
- `F-LGT-19` Éclairage en mémoire intégrée (P1) — test de l'éclairage relu, réglage de fréquence 50–100 %
- `F-ONB-12` État de sauvegarde (P0) — voir la preuve dans le fichier d'état
- `F-CAM-07` Anti-scintillement et stabilisation (P1) — réapplication fiable au démarrage d'un flux, stabilisation vidéo
- `F-CAM-09` Micro de la webcam (P1) — mode mono / stéréo, activation du micro (`/uvc/<id>/microphone/enable`, redémarre la caméra)
- `F-CAM-10` Aperçu vidéo en direct (P1) — capture Linux non essayée (pas de caméra Linux ici)
- `F-BAT-01` Niveau et état de batterie (P1) — appareils derrière un récepteur LIGHTSPEED / Unifying (index HID++ 1–6), notifications de batterie de l'appareil, vérification sur une vraie souris sans fil (aucune ici)
- `F-BAT-03` Notifications de batterie faible (P1) — batterie réelle (aucune souris sans fil ici)
- `F-PAI-01` Outil d'appairage (P1) — assistant pas encore vu à l'écran, vrai récepteur
- `F-PAI-04` Appairer / désappairer (P1) — vérification sur un vrai récepteur LIGHTSPEED / Unifying (aucun ici ; disposition du registre 0xB2 d'après Solaar et la spécification Unifying)
- `F-PAI-08` Type de connexion affiché (P0) — vérification sur un vrai récepteur et une vraie souris Bluetooth (aucun ici)
- `F-LUA-04` API Lua G-series (P1) — (journalisés « not supported ») : SetBacklightColor ; événements G_/M_ des claviers ; faits : `IsModifierPressed` (Windows `GetAsyncKeyState`), `IsKeyLockOn` (Windows `GetKeyState`, Linux voyants `/sys/class/leds/*::capslock`), `GetMousePosition` (Windows, 0–65535) ; sous Wayland modificateurs et position inconnus (false / 0,0, journalisé) (script_runtime.rs `state_functions`) ; `PlayMacro` / `PressMacro` / `ReleaseMacro` / `AbortMacro` : macro jouée par son nom (jeu du profil actif d'abord), lecteur propre au fil du script, nom inconnu signalé dans la console (tests/buttons.rs `script_plays_a_macro_by_name`) ; `MoveMouseTo` / `MoveMouseToVirtual` : position absolue 0–65535 (Windows `SendInput` ABSOLUTE / VIRTUALDESK ; Linux second périphérique uinput `EV_ABS` créé au premier usage ; macOS écran principal) ; `Get/Set/Increment/DecrementMouseSpeed` : vitesse du pointeur Windows (`SPI_GET/SETMOUSESPEED`, non enregistrée dans le profil utilisateur), ailleurs journalisé (tests/buttons.rs `profile_script_runs_on_button_events`). Pointeur absolu Linux pas essayé sur une vraie session ; `SetMouseDPITableIndex` / `SetMouseDPITable` : requête du fil du script vers l'agent, niveau écrit sur chaque souris (tests/buttons.rs `script_sets_the_dpi_level`)
- `F-NOT-05` Notification de progression (P1) — progression chiffrée (aucune opération ne donne d'avancement ; pas de DFU), bandeau pas encore vu à l'écran (l'archivage de démo est instantané)
- `F-NOT-06` Masquage contextuel (P1) — onboarding et visite de l'appareil (pas d'onboarding dans Open G HUB), pas de test automatique
- `F-NOT-07` Notifications système (OS) (P1) — affichage pas encore observé sur une vraie session (DPI+ sur la G502, souris sans fil réelle)
- `F-NOT-08` Réglages des notifications (P1) — préférences par appareil (`/notifications/devices/config` en erreur), interrupteur « verrouillage » sans notification émise ; par appareil : route G HUB `/notifications/devices/config` GET/SET (`deviceNotificationSettings` : `desktopNotifications`, `audioPromptNotifications`), stockée par modèle et reprise dans `/notifications/config`, respectée par les notifications batterie et DPI ; interrupteur dans les réglages de l'appareil (tests/devices.rs `muted_device_gets_no_notification`). Non appliqués : sous-réglages EQ, surround, firmware, invites vocales
- `F-SET-02` Démarrage avec la session (P1) — macOS, test de l'écriture
- `F-SET-06` Support (P1) — lien vers le manuel de l'appareil ; bouton « Assistance technique » dans les réglages de l'appareil → recherche publique `support.logi.com/hc/search?query=<modèle>` (aucune URL de manuel par appareil dans les données G HUB en clair)
- `F-SET-08` À propos (P1) — liens EULA / confidentialité, test du contenu ; liens code source, licence Apache-2.0, licence Lucide (`about_links` testé)
- `F-SET-09` Mon matériel (P1) — voir la preuve dans le fichier d'état
- `F-ONG-06` Coach marks (P1) — les autres bulles de G HUB (éclairage, macros, Litra…)
- `F-CRA-07` Journal du renderer (P1) — vraie rotation à 10 Mo, test de la limite
- `F-DLK-03` Instance unique (P1) — transmission d'un lien (pas de schéma de liens, F-DLK-01/02 en P2)
- `F-TRY-01` Application de zone de notification (P1) — démarrage de session sous macOS, test
- `F-TRY-02` Menu du tray (P1) — mixage audio (casques), menu vu sur une vraie session
- `F-TRY-03` Fermer ou quitter (P1) — test côté UI
- `F-X-01` Chaînes servies par l'agent (P1) — chaînes servies par l'agent, paquets par appareil
- `F-X-02` Accessibilité (P1) — libellés et arbre d'accessibilité
- `F-X-03` Échelle d'affichage (P1) — multiplicateur explicite, test du reste

## Derniers commits

- `ef74e4e` 2026-11-27 — docs(F-DPI-13): statut
- `2f14ffa` 2026-11-27 — Merge branch 'wt/dpi13-angle'
- `9d2cec2` 2026-11-27 — feat(F-DPI-13): angle snapping — route /mouse/<id>/angle_snapping (mouse.AngleSnapping {value}, GET/SET, gardé
- `6eae9a9` 2026-11-27 — docs: F-LUA-03 coloration, tâches en cours
- `7ea5147` 2026-11-27 — Merge branch 'wt/lua03-syntax'
- `96aaecd` 2026-11-27 — docs: statuts F-ONG-02, F-LGT-17, F-LUA-04, F-SET-06/08/09
- `8e6c201` 2026-11-27 — feat(F-LUA-03): coloration syntaxique Lua de l'éditeur de scripts (lexer maison branché via InputHighlighter d
- `b4d4889` 2026-11-27 — Merge branch 'wt/set-misc'
- `8a39c97` 2026-11-27 — feat(F-LUA-04): SetMouseDPITable, SetMouseDPITableIndex (requêtes du script vers l'agent) ; test du lecteur de
- `0f04802` 2026-11-27 — feat(F-SET-06,F-SET-08,F-SET-09): lien d'assistance de l'appareil (recherche support.logi.com par nom de modèl

Détail et preuves : `docs/p0-status.md`, `docs/p1-status.md` ; catalogue : `docs/features.md`.
