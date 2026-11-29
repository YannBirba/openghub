# Tableau de bord Open G HUB

Généré le 2026-11-29 par `scripts/board.py` — dernier commit : `599c134 release: version 0.3.3 (macOS Intel, attestations)`.

## Vue d'ensemble

**Catalogue G HUB complet : 74 %** `██████████████████████░░░░░░░░`  
268 fonctions : 119 testées, 132 partielles, 17 hors périmètre, 0 à faire.

| Priorité | Sens | Avancement | | Testées | Partielles | Hors pér. | À faire |
|---|---|---|---|---|---|---|---|
| **P0** | indispensable pour tes appareils (G502, StreamCam) et les profils | 99 % | `████████████████████` | 66 | 1 | 0 | 0 |
| **P1** | courant / utile au plus grand nombre | 74 % | `███████████████░░░░░` | 42 | 46 | 2 | 0 |
| **P2** | cloud Logitech, matériel absent ou usage de niche | 56 % | `███████████░░░░░░░░░` | 11 | 85 | 15 | 0 |

```mermaid
pie showData title Fonctions du catalogue
    "Testé" : 119
    "Partiel" : 132
    "Hors périmètre" : 17
```

```mermaid
xychart-beta
    title "Avancement par priorité (%)"
    x-axis ["P0", "P1", "P2"]
    y-axis "%" 0 --> 100
    bar [99, 74, 56]
```

## Par domaine

| Domaine | Fonctions | Avancement | |
|---|---|---|---|
| Accueil et appareils | 14 | 81 % | `████████████░░░` |
| Page appareil (structure commune) | 10 | 89 % | `█████████████░░` |
| Profils et applications | 20 | 82 % | `████████████░░░` |
| Assignations | 24 | 73 % | `███████████░░░░` |
| Macros | 18 | 91 % | `██████████████░` |
| Sensibilité (DPI), taux de rapport et réglage de surface | 17 | 76 % | `███████████░░░░` |
| LIGHTSYNC (éclairage) | 24 | 62 % | `█████████░░░░░░` |
| Mémoire intégrée (onboard) | 12 | 96 % | `██████████████░` |
| Audio (casques, haut-parleurs, écouteurs) | 13 | 50 % | `████████░░░░░░░` |
| Webcam (StreamCam) | 18 | 71 % | `███████████░░░░` |
| Micros (Blue / Yeti) | 7 | 50 % | `████████░░░░░░░` |
| Volants, pédaliers et axes HID | 7 | 50 % | `████████░░░░░░░` |
| Batterie, veille et alimentation | 8 | 56 % | `████████░░░░░░░` |
| Appairage, LIGHTSPEED et récepteurs | 9 | 62 % | `█████████░░░░░░` |
| Mises à jour logicielles et firmware (DFU) | 9 | 75 % | `███████████░░░░` |
| Scripts Lua | 5 | 90 % | `██████████████░` |
| Intégrations et applets | 7 | 62 % | `█████████░░░░░░` |
| Notifications | 9 | 72 % | `███████████░░░░` |
| Paramètres de l'application | 14 | 86 % | `█████████████░░` |
| Onboarding, visites guidées et coach marks | 7 | 75 % | `███████████░░░░` |
| Rapports de plantage et analytique | 6 | 100 % | `███████████████` |
| Liens profonds (deeplinks) | 2 | 75 % | `███████████░░░░` |
| Zone de notification (tray) et cycle de vie | 5 | 80 % | `████████████░░░` |
| Transverse : localisation, accessibilité, chaînes | 3 | 50 % | `████████░░░░░░░` |

## Plateformes (ce qui a réellement tourné)

| Élément | Windows | Linux | macOS |
|---|---|---|---|
| Compilation et tests automatiques | ✅ | ✅ Fedora 45 natif : tests OK (les 3 échecs d'environnement corrigés : locale, bus privé pour KWin) | ✅ CI GitHub macOS : tout compile, tests et clippy verts ; job macos-smoke dans une vraie session macOS : agent et icône de barre de menus, TextEdit détecté au premier plan, interface ouverte et stable, LaunchAgent chargé par launchd, paquet installé dans ~/Applications, sur Apple silicon et Intel ; CGEvent bloqué sans autorisation Accessibilité (issue #1) |
| Paquet / installation | ✅ installeur .exe, publié par la CI à chaque tag (release.yml) | ✅ installé pour l'utilisateur (~/.local, sans root), version du jour avec images ; RPM retiré pendant le développement, règle udev posée dans /etc/udev/rules.d | ✅ paquets Apple silicon et Intel publiés par la CI (v0.3.3), install-macos.sh (~/Applications/OpenGHUB), mises à jour ; attestations de provenance |
| Interface | ✅ vraie machine | ✅ vraie machine KDE Wayland : 0,45 s à froid ; le tray ramène la fenêtre ouverte (script KWin) ; GNOME non traité | ⬜ |
| Souris HID++ (G502) | ✅ vraie souris | ✅ vraie G502 (hidraw, udev) : DPI et luminosité écrits et relus, 5 profils intégrés lus, G7/G8 appuyés → DPI ± en 8 ms | ⬜ |
| Injection touches / souris | ✅ | ✅ UinputSynth sur vrai Linux (appareil créé, mouvements envoyés) ; G6/G7/G8 physiques détectés ; macro « Couteau » sur G6 jouée dans le vrai CS2 (0,1 ms) ; clavier virtuel créé d'avance (premier appui perdu corrigé), recréé si une écriture échoue | 🟡 compilée et testée sur la CI macOS (enregistreur), jamais exécutée sur un vrai Mac |
| Webcam (StreamCam) | ✅ vraie caméra | ✅ vraie caméra : 15 contrôles V4L2 lus, aperçu ouvert une fois par visite (rafale EBUSY du fondu corrigée) ; micro coupé par PipeWire expliqué dans l'UI ; couleur (graphite) lue sur la caméra, sans G HUB, vue à l'écran | ⬜ |
| Jeu au premier plan | ✅ | ✅ KDE Plasma Wayland (script KWin) : bascule vers le profil CS2 (natif) et retour vérifiés ; vu à l'écran : onglet Commandes CS2 ; en conteneur (scripts/containers/test-desktops.sh) : Sway et GNOME 51 → terminal natif, Wine et Proton reconnus (3/3 chacun) ; extension GNOME refusée par GNOME 51 corrigée ; Hyprland : IPC testé contre un faux Hyprland, le vrai ne démarre pas sans GPU Mesa (NVIDIA ici) ; X11 abandonné | ⬜ |
| Son (couper sortie / micro) | ✅ vrai micro | ✅ commande de l'agent (pactl set-source-mute toggle) : micro coupé puis rétabli | ⬜ |
| Détection des jeux | ✅ (import G HUB + scan) | ✅ au démarrage + bouton : Steam (CS2, Esports Manager 2026), Heroic et Lutris (tests) ; affiches Steam téléchargées ; commandes de jeu sans G HUB : touches enregistrées par le jeu (Source 2 vérifié sur le vrai CS2 : 25 commandes), Source et Unreal (tests), catalogue maison CS2 | ⬜ |
| Scripts Lua | ✅ | ✅ (tests) | ⬜ |

✅ vérifié · 🟡 écrit mais pas vérifié sur vrai matériel · ⬜ pas fait

## En cours

Rien en cours.

## Prochaines fonctions (ordre du catalogue)


## Partielles : ce qui reste

- `F-HOM-06` Infobulles de carte (P1) — heures restantes (aucun appareil ne les fournit encore), PowerPlay, volume, état DFU. Seuils 10/30/90 % choisis par Open G HUB (ceux de G HUB ne sont pas connus)
- `F-HOM-09` Pilote bloqué / bloqueurs (P2) — `/devices/<id>/blocker/resolve`, résolution assistée
- `F-HOM-11` Sous-appareils (P2) — forme des entrées déduite du renderer (pas de capture), vrai récepteur
- `F-HOM-12` Image d'appareil préférée (P2) — pas vu à l'écran ; seules les images G502 et StreamCam sont disponibles ici
- `F-HOM-14` Assistance appareil / redémarrage (P1) — mode Aux, récepteur à mettre à jour (aucun appareil ne les signale ici)
- `F-DEV-06` Réinitialisation d'usine (P1) — voir la preuve dans le fichier d'état
- `F-DEV-08` Notice « appareil non interactif » (P2) — condition exacte de G HUB déduite du renderer, pas observée ; pas vue à l'écran
- `F-PRO-06` Jaquettes de jeux (P2) — affiches servies par l'agent (rien sans G HUB installé), test du chargement
- `F-PRO-12` Notification d'activation de profil (P1) — la confirmation « continuer de configurer l'ancien profil » (G HUB édite un profil autre que l'actif ; l'UI d'Open G HUB édite toujours le profil actif) ; sur une page d'appareil, dialogue d'information G HUB au changement de profil par l'agent au lieu du bandeau (`switch_dialog_wanted` testé) ; « continuer sur l'ancien profil » non fait : l'UI suit le profil actif partout
- `F-PRO-14` Fonctionnalités persistantes (verrous par domaine) (P1) — verrous des affectations, de la webcam (déjà par instance), audio ; verrou des affectations (cadenas + infobulle `PERSISTENT_ASSIGNMENTS_*`) : slots `_g` / `_scroll` du profil maître déduits si la requête n'en nomme pas (`locked_assignments_follow_the_master_profile`) ; WEBCAM générique côté agent ; MICROPHONE stocké seulement
- `F-PRO-16` Script Lua lié au profil (P1) — coloration syntaxique (tree-sitter-lua non activé) ; événements des boutons non détournés (clic gauche/droit natifs) ; G_/M_ (claviers)
- `F-PRO-19` Profils de configuration par appareil (P2) — aucun appareil ici ne l'a (volants, bases)
- `F-PRO-20` Profils importés (iProfile) (P2) — voir la preuve dans le fichier d'état
- `F-PRO-21` Commandes de jeu pré-mappées (P2) — pas vu à l'écran
- `F-ASG-07` Actions audio (P1) — gain micro, sidetone, graves, aigus, surround, égaliseur, cycle des sorties/entrées (casque Logitech ou API Windows non documentée) ; Linux non testé sur une vraie machine ; cartes « Cycle de la sortie / de l'entrée audio » (`AUDIO_OUTPUT_CYCLE` / `AUDIO_INPUT_CYCLE`) : Windows `IPolicyConfig::SetDefaultEndpoint` (3 rôles), Linux `pactl` (`.monitor` ignorés) sinon `wpctl` ; tests sans toucher au son réel (cycle pur, commandes générées, agent simulé). Non essayé sur une vraie machine
- `F-ASG-08` Actions éclairage (P1) — LIGHTSYNC on/off des lampes Litra (DEVICE_ASSIGNMENT_NAME_ILLUMINATION_*, pas d'appareil)
- `F-ASG-13` États M (banques M1…Mn) (P1) — touches M1–M3 d'un clavier (HID++ 0x4100/0x4110, pas de clavier pour tester), GetMKeyState/SetMKeyState Lua reliés
- `F-ASG-16` Presets d'assignation (P1) — 14 préréglages casque (gain micro, sidetone, basses, aigus, égaliseur, surround, sortie/entrée audio) sans casque à piloter ; G_SHIFT_DEFAULT et luminosité logicielle volontairement masqués
- `F-ASG-17` Actions d'intégration (P2) — applets, éditeur `ACTION_EDITOR_OVERLAY`, plugins LPS
- `F-ASG-18` Personnalisation clavier complète (FKC) (P2) — fonction HID++ non publique
- `F-ASG-19` Mode jeu / touches désactivées (P2) — 0x4522 / 0x4523 (non publics : NOT_SUPPORTED) ; pas de vrai clavier essayé
- `F-ASG-20` Inversion Fn (P2) — un changement fait au clavier (Fn+Échap) n'est pas suivi (pas d'écouteur de notification HID++) ; pas de vrai clavier essayé
- `F-ASG-21` Touches analogiques (Rapid Trigger, point d'actuation) (P2) — 0x1B08 non public ; 0x1B0C (public) non relié
- `F-ASG-22` Interrupteurs dynamiques (P2) — aucune route d'agent ni protocole connu
- `F-ASG-23` Bunny hop (BHOP) (P2) — 0x80E0 non public
- `F-ASG-24` Couleur par catégorie de commandes (P2) — écriture dans l'effet COMMAND ; route supposée (`HYPOTHESIS`) ; pas vu à l'écran
- `F-ASG-25` Échantillonneur audio (Sampler) (P2) — menu SAMPLER, lecture des sons, micros et casques
- `F-MAC-08` Étape système (P1) — catégories souris, audio, éclairage, appareil et Open G HUB du sélecteur système de G HUB
- `F-MAC-09` Étapes action / preset / effet / échantillon (P2) — presets Blue VO!CE (pas de casque), effets G HUB importés et prefabs intégrés non joués par l'étape
- `F-MAC-12` Couleur de macro (P2) — G HUB propose un sélecteur libre (palette fixe ici) ; pas vu à l'écran
- `F-DPI-10` OSD de changement de DPI (P1) — affichage non encore observé sur une vraie session (appuyer sur DPI+), macOS ; OSD natif de l'agent : « 3200 DPI » 1,5 s au changement par bouton (pas au DPI shift maintenu), suit les réglages de notifications globaux et par appareil ; Windows fenêtre layered / topmost / click-through dessinée en GDI par le thread du tray, créée au 1er usage, minuterie seulement pendant l'affichage ; Linux notification éphémère (`transient`, `x-canonical-private-synchronous`, `replaces_id`) (osd.rs, test `dpi_buttons_show_the_osd`). Non vu à l'écran
- `F-DPI-11` Taux de rapport sans fil (P2) — liste réduite d'un récepteur limité supposée (`HYPOTHESIS`) ; en filaire le choix n'est pas appliqué ; pas vu sur un vrai appareil
- `F-DPI-12` DPI avancé (P2) — format 0x2202 tiré de Solaar (`HYPOTHESIS`), presets et 0x2202 pas vérifiés sur un vrai appareil (la G502 HERO n'a que 0x2201)
- `F-DPI-13` Angle snapping (P2) — mode logiciel (fonctions de 0x2230 inconnues : valeur seulement gardée), aucun appareil ici ne l'a (G502 : non)
- `F-DPI-14` Réglage de surface (surface tuning) (P2) — fonctions de 0x2240 non publiques ; `abort` et `GET surface` supposés (`HYPOTHESIS`)
- `F-DPI-15` Calibration du capteur (P2) — fonctions de calibration de 0x2202 non publiques, aucun protocole inventé ; verbes de `factory` / `restore` supposés (`HYPOTHESIS`)
- `F-DPI-16` Corrections de DPI (P2) — correction seulement stockée, ni mesurée (F-DPI-15) ni appliquée à l'appareil
- `F-DPI-17` Moteur hybride / mode souris (P2) — fonctions HID++ non publiques, le choix est seulement gardé par appareil, rien n'est envoyé à la souris ; `modeStatusConfig` absent de `mouse.Info` ; pas d'UI
- `F-LGT-06` Effets logiciels (P1) — forme de RIPPLE supposée (anneau depuis le centre) et rendu à 3 zones et plus (`HYPOTHESIS`) ; pas vu sur la vraie G502
- `F-LGT-08` Éditeur d'animation par images clés (P2) — stockage par zone et `zoneColor.hex` supposés (`HYPOTHESIS`) ; pas vu à l'écran
- `F-LGT-09` Screen sampler (P2) — capture DXGI jamais exécutée (seulement compilée) ; format par zone, `frequency` et bornes des régions supposés (`HYPOTHESIS`)
- `F-LGT-10` Visualiseur audio (P2) — WASAPI jamais exécuté ; mise à l'échelle non observée ; pas de mode dégradé sur souris
- `F-LGT-11` Effets avancés Starlight / Echo press (P2) — Echo press ne voit que les boutons interceptés par l'agent, pas les clics laissés à l'OS
- `F-LGT-13` Aperçu sur le canvas (P1) — le viewer montre l'effet en cours sur l'appareil, pas un effet en cours d'édition
- `F-LGT-14` Extinction après inactivité (P1) — essai sur la vraie G502 et sous Linux
- `F-LGT-15` Luminosité globale de l'appareil (P1) — luminosité globale appliquée, préréglages 75/50/25/0, UI ; luminosité générale `SET /lighting/<id>/brightness {value: 0–1}` appliquée aux couleurs envoyées (× carte de luminosité), curseur 1–100 % « Luminosité générale » dans le panneau éclairage, écrit au relâchement (test simulateur) ; G HUB n'a pas de préréglage. Non fait : `firmwareLightingSettings.brightness`, essai sur la vraie G502
- `F-LGT-16` Effets de démarrage et d'arrêt (P1) — effet de démarrage seulement stocké, rien écrit sur l'appareil (fonctions HID++ non publiques, aucune écriture NV) ; `pc_shutdown` et `shutdown` supposés (`HYPOTHESIS`, G502 répond NO_SUCH_PATH) ; pas vu à l'écran
- `F-LGT-17` Économie d'énergie / extinction des LED (P1) — l'UI ne propose pas le choix d'un effet `firmwareEffects` ; pas vu sur la vraie G502
- `F-LGT-18` Effet de batterie faible (P2) — rouge et période 2 s supposés (`HYPOTHESIS`) ; pas vu sur un vrai appareil
- `F-LGT-19` Éclairage en mémoire intégrée (P1) — CUSTOM jamais proposé dans le choix d'effet (lu sur les cartes seulement) ; pas vu sur la vraie G502
- `F-LGT-20` Contrôle par les jeux (LED SDK) (P2) — canal par lequel les jeux parlent à G HUB non identifié, aucun canal SDK servi
- `F-LGT-21` Windows Dynamic Lighting (LampArray) (P2) — WinRT jamais exécuté ; pas de suivi des changements ; l'agent écrit encore l'éclairage quand Windows a la main
- `F-LGT-22` Effets personnalisés sauvegardés (P1) — transfert vers la mémoire de l'appareil (0x8071 non public) ; les 42 prefabs G HUB (3 intégrés seulement)
- `F-LGT-23` Modèles RPM (volants) (P2) — fonctions HID++ inconnues, pas de volant
- `F-LGT-24` Lumière d'éclairage (Litra) (P2) — fonctions HID++ inconnues, pas de lampe
- `F-LGT-25` Interrupteur maître / maintien de l'éclairage (P2) — passent par HID++ 0x0008, non implémentée ; pas d'événement master switch
- `F-ONB-07` Défragmenter la mémoire (P2) — non atomique, macros non déplacées, jamais lancé sur un vrai appareil ; type `DefragmentStatus` supposé
- `F-AUD-01` Égaliseur graphique (P2) — aucun égaliseur, aucun protocole connu
- `F-AUD-02` Pro EQ / EQ paramétrique (P2) — EQ paramétrique, protocole non publié
- `F-AUD-03` EQ embarqué (Centurion) (P2) — protocole Centurion (publié par HeadsetControl pour le G PRO X 2) pas implémenté
- `F-AUD-04` Sidetone (P2) — sidetone illisible sur le casque (`HYPOTHESIS` : éteint au départ) ; pas vu sur un vrai casque ni à l'écran
- `F-AUD-05` Son surround (P2) — DTS / Dolby (pilote Logitech)
- `F-AUD-06` Mixeur / matrice de routage (P2) — mixeur
- `F-AUD-07` Volume, muet, basses (P2) — volume du casque (`/audio/<id>/volume` sert aux webcams)
- `F-AUD-08` Réduction de bruit matérielle (P2) — protocole non publié
- `F-AUD-09` Tonalités et annonces vocales (P2) — bips et langues
- `F-AUD-10` Actions tactiles (écouteurs) (P2) — actions tactiles
- `F-AUD-11` Prise casque (jack) (P2) — panneau jack
- `F-AUD-12` Acoustique (casque / enceintes) (P2) — curseurs de salle, voix, jeu
- `F-AUD-13` Presets UEQ / Pro (P2) — presets
- `F-CAM-07` Anti-scintillement et stabilisation (P1) — réapplication fiable au démarrage d'un flux, stabilisation vidéo
- `F-CAM-08` Champ de vision (P1) — jamais essayé sur une vraie caméra (la StreamCam n'a pas de FOV)
- `F-CAM-09` Micro de la webcam (P1) — mode mono / stéréo, activation du micro (`/uvc/<id>/microphone/enable`, redémarre la caméra) ; mode mono / stéréo (unité d'extension Peripheral {FFE52D21…}, sélecteur 0x0F, u16 à l'octet 2) enregistré dans la carte et réappliqué, segments à ressort ; `/uvc/<id>/microphone/enable` et `/microphone/settings` au format G HUB, activation avec confirmation du redémarrage de la caméra (sélecteur 0x10, absent sur la StreamCam). bloc audio de 18 octets relu avant écriture, seul l'octet du mode change, rien n'est écrit si la lecture échoue ; seulement sur la StreamCam (0x0893). Non fait : type de réponse de `microphone/enable` supposé ; rien essayé sur une vraie caméra pour le mode audio
- `F-CAM-10` Aperçu vidéo en direct (P1) — capture Linux non essayée (pas de caméra Linux ici)
- `F-CAM-11` Orientation (portrait) (P1) — sens de rotation de l'aperçu supposé (`HYPOTHESIS`), pas vu sur la vraie StreamCam
- `F-CAM-12` Mode diffusion / show mode (P1) — aucune détection du show mode (rapport HID de la caméra inconnu), donc pas de notification ni d'interrupteur show mode
- `F-CAM-13` Filtres vidéo (P2) — teinte / gamma / gain des filtres laissés tels quels (`HYPOTHESIS`) ; pas essayé sur la vraie StreamCam
- `F-CAM-15` Synchronisation de configuration (P2) — pas de lampe Litra prise en charge (F-LGT-24)
- `F-CAM-16` Redémarrage UVC / mise à jour webcam (P2) — voir la preuve dans le fichier d'état
- `F-CAM-18` Réglages pro (teinte, vibrance, compensation) (P2) — l'étiquette de l'UI centre encore sur 50 / 128 au lieu du défaut lu ; disposition KS de Windows tirée de librealsense (`HYPOTHESIS`) ; jamais essayé sur une vraie caméra 0x091D / 0x0944
- `F-MIC-01` Blue VO!CE (P2) — chaîne d'effets (pilote Logitech)
- `F-MIC-02` Effets (EQ, nettoyage, pitch, ambiance) (P2) — onglets d'effets
- `F-MIC-03` Directivité (polar pattern), mode (P2) — choix du diagramme polaire
- `F-MIC-04` Test micro (P2) — enregistrement et lecture
- `F-MIC-05` Gate / gain automatique (P2) — noise gate, gain automatique
- `F-MIC-06` Éclairage du micro (P2) — éclairage par état
- `F-MIC-07` Vumètres (P2) — niveaux en temps réel
- `F-WHL-01` Panneau volant (P2) — sensibilité gardée mais pas appliquée (`HYPOTHESIS`) ; amortisseur, limite de couple, filtre FFB, calibration du centre refusés (NOT_SUPPORTED, fonctions non publiques) ; G29 en mode PS (hid-lg4ff) ; jamais essayé sur un vrai volant
- `F-WHL-02` TRUEFORCE (P2) — protocole non public
- `F-WHL-03` Pédales et courbes de réponse (P2) — G HUB applique les courbes dans l'appareil (0x80A4, `HYPOTHESIS`), rien n'est transformé côté logiciel
- `F-WHL-04` Moniteur d'axes (P2) — l'entrée joystick du volant n'est pas lue, aucun événement envoyé
- `F-WHL-05` Shifter / frein à main, adaptateur racing (P2) — fonctions non publiques
- `F-WHL-06` Profils intégrés du volant (P2) — fonctions 0x8137 non publiques
- `F-WHL-07` Double embrayage (P2) — fonctions 0x8127 non publiques
- `F-BAT-01` Niveau et état de batterie (P1) — appareils derrière un récepteur LIGHTSPEED / Unifying (index HID++ 1–6), notifications de batterie de l'appareil, vérification sur une vraie souris sans fil (aucune ici)
- `F-BAT-02` Minuterie de veille (P1) — la seule fonction connue est Centurion 0x0108 AutoSleep (casques), non implémentée : un appareil qui annoncerait la capacité aurait NOT_SUPPORTED (`HYPOTHESIS`)
- `F-BAT-03` Notifications de batterie faible (P1) — batterie réelle (aucune souris sans fil ici)
- `F-BAT-04` Batteries multiples (P2) — aucun appareil à plusieurs batteries
- `F-BAT-05` PowerPlay (tapis de charge) (P2) — aucune fonction de charge
- `F-BAT-06` Mode basse consommation / plafonnement de charge (P2) — protocole Centurion non implémenté
- `F-BAT-07` Synchronisation avec l'état du PC (P2) — pas essayé sur une vraie mise en veille
- `F-PAI-01` Outil d'appairage (P1) — assistant pas encore vu à l'écran, vrai récepteur
- `F-PAI-04` Appairer / désappairer (P1) — vérification sur un vrai récepteur LIGHTSPEED / Unifying (aucun ici ; disposition du registre 0xB2 d'après Solaar et la spécification Unifying)
- `F-PAI-05` Hôtes Bluetooth / multi-hôtes (P2) — bus à l'octet 2 et `hostIndex` en base 0 supposés ; pas vu à l'écran
- `F-PAI-06` Appairage audio / Centurion (P2) — protocole Centurion
- `F-PAI-07` État de la connexion LIGHTSPEED (P2) — rien pour un vrai casque
- `F-PAI-08` Type de connexion affiché (P0) — vérification sur un vrai récepteur et une vraie souris Bluetooth (aucun ici)
- `F-UPD-04` Notes de version (P2) — pas d'écran au premier lancement (choix Open G HUB) ; champ `version` supposé (`HYPOTHESIS`) ; pas vu à l'écran
- `F-UPD-07` Réparer / réinitialiser la configuration (P2) — sans effet sur une base corrompue (restaurée au démarrage), pas lancé sur la vraie installation
- `F-UPD-08` Mode débogage (P2) — pas vu à l'écran
- `F-LUA-04` API Lua G-series (P1) — (journalisés « not supported ») : SetBacklightColor ; événements G_/M_ des claviers ; faits : `IsModifierPressed` (Windows `GetAsyncKeyState`), `IsKeyLockOn` (Windows `GetKeyState`, Linux voyants `/sys/class/leds/*::capslock`), `GetMousePosition` (Windows, 0–65535) ; sous Wayland modificateurs et position inconnus (false / 0,0, journalisé) (script_runtime.rs `state_functions`) ; `PlayMacro` / `PressMacro` / `ReleaseMacro` / `AbortMacro` : macro jouée par son nom (jeu du profil actif d'abord), lecteur propre au fil du script, nom inconnu signalé dans la console (tests/buttons.rs `script_plays_a_macro_by_name`) ; `MoveMouseTo` / `MoveMouseToVirtual` : position absolue 0–65535 (Windows `SendInput` ABSOLUTE / VIRTUALDESK ; Linux second périphérique uinput `EV_ABS` créé au premier usage ; macOS écran principal) ; `Get/Set/Increment/DecrementMouseSpeed` : vitesse du pointeur Windows (`SPI_GET/SETMOUSESPEED`, non enregistrée dans le profil utilisateur), ailleurs journalisé (tests/buttons.rs `profile_script_runs_on_button_events`). Pointeur absolu Linux pas essayé sur une vraie session ; `SetMouseDPITableIndex` / `SetMouseDPITable` : requête du fil du script vers l'agent, niveau écrit sur chaque souris (tests/buttons.rs `script_sets_the_dpi_level`)
- `F-INT-01` Liste des intégrations (P2) — pas vu à l'écran
- `F-INT-02` Applets OBS / Streamlabs (P2) — changement de scène et source audio nommée = ajouts Open G HUB (`HYPOTHESIS`) ; Streamlabs ; jamais connecté à un vrai OBS
- `F-INT-05` Applets de jeux (P2) — disposition des couleurs sur une souris supposée ; Dota 2 et Assetto Corsa ; jamais essayé avec le vrai jeu
- `F-NOT-05` Notification de progression (P1) — progression chiffrée (aucune opération ne donne d'avancement ; pas de DFU), bandeau pas encore vu à l'écran (l'archivage de démo est instantané)
- `F-NOT-06` Masquage contextuel (P1) — onboarding et visite de l'appareil (pas d'onboarding dans Open G HUB), pas de test automatique ; bandeaux cachés pendant le démarrage et l'onboarding sauf alertes (classe `danger` de G HUB) ; bandeau déjà affiché caché puis réaffiché (`banner_hidden` testé)
- `F-NOT-07` Notifications système (OS) (P1) — affichage pas encore observé sur une vraie session (DPI+ sur la G502, souris sans fil réelle)
- `F-NOT-08` Réglages des notifications (P1) — préférences par appareil (`/notifications/devices/config` en erreur), interrupteur « verrouillage » sans notification émise ; par appareil : route G HUB `/notifications/devices/config` GET/SET (`deviceNotificationSettings` : `desktopNotifications`, `audioPromptNotifications`), stockée par modèle et reprise dans `/notifications/config`, respectée par les notifications batterie et DPI ; interrupteur dans les réglages de l'appareil (tests/devices.rs `muted_device_gets_no_notification`). Non appliqués : sous-réglages EQ, surround, firmware, invites vocales
- `F-NOT-09` OSD (affichage à l'écran) (P2) — entrée / sortie audio, DFU, cycle d'EQ ; affichage pas encore vu
- `F-SET-02` Démarrage avec la session (P1) — macOS, test de l'écriture
- `F-SET-06` Support (P1) — lien vers le manuel de l'appareil ; bouton « Assistance technique » dans les réglages de l'appareil → recherche publique `support.logi.com/hc/search?query=<modèle>` (aucune URL de manuel par appareil dans les données G HUB en clair)
- `F-SET-08` À propos (P1) — liens EULA / confidentialité, test du contenu ; liens code source, licence Apache-2.0, licence Lucide (`about_links` testé)
- `F-SET-09` Mon matériel (P1) — voir la preuve dans le fichier d'état
- `F-ONG-04` Présentation d'un nouvel appareil (P2) — lien clé ↔ modèle déduit du nom des clés (`HYPOTHESIS`), seuls g604, g915, g915_tkl sont sûrs ; pas vu à l'écran
- `F-ONG-06` Coach marks (P1) — les autres bulles de G HUB (éclairage, macros, Litra…)
- `F-ONG-07` Animations de transition d'onboarding (P2) — pas vu à l'écran
- `F-DLK-02` Lien vers un appareil (P2) — pas vérifié à l'écran
- `F-TRY-01` Application de zone de notification (P1) — démarrage de session sous macOS, test
- `F-TRY-02` Menu du tray (P1) — mixage audio (casques), menu vu sur une vraie session
- `F-X-01` Chaînes servies par l'agent (P1) — chaînes servies par l'agent, paquets par appareil
- `F-X-02` Accessibilité (P1) — libellés et arbre d'accessibilité ; arbre AccessKit de GPUI : boutons icône à libellé obligatoire (nom accessible + infobulle, 22 boutons), rôles Button / RadioButton (état coché) / Slider (0–100 %), interrupteurs nommés (3 tests du nœud). Non fait : essai avec un vrai lecteur d'écran, curseurs au clavier
- `F-X-03` Échelle d'affichage (P1) — multiplicateur explicite, test du reste

## Derniers commits

- `599c134` 2026-11-29 — release: version 0.3.3 (macOS Intel, attestations)
- `f1a8ed4` 2026-11-29 — feat(macos): Mac Intel dans la CI et les releases, attestations de provenance
- `8792c81` 2026-11-29 — docs: notes de version 0.3.2 complètes
- `7e44472` 2026-11-29 — release: version 0.3.2 (paquet macOS)
- `b6d3c8d` 2026-11-29 — test(input): bloc non interruptible mesuré depuis l'appui
- `92138a0` 2026-11-29 — feat(macos): paquet Apple silicon, installation par l'utilisateur, mises à jour
- `6ff38b5` 2026-11-29 — docs: macOS exécuté sur la CI (agent, premier plan, interface)
- `51b2b04` 2026-11-29 — feat(macos): démarrage avec la session (LaunchAgent), essai de fumée sur la CI macOS
- `4a5b2d0` 2026-11-29 — docs: release v0.3.1 publiée par la CI et vue par l'agent installé
- `22c8a08` 2026-11-29 — release: version 0.3.1 (le tag v0.3.0 est verrouillé par une release immuable vide)

Détail et preuves : `docs/p0-status.md`, `docs/p1-status.md` ; catalogue : `docs/features.md`.
