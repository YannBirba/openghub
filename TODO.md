# TODO — Open G HUB

Légende : ☐ à faire · ◐ en cours · ☑ terminé (testé) · ⚠ bloqué / incertain

## Phase 1 — Investigation & documentation
- ☑ Analyse REA de l'asar (main, preload, renderer) et de l'agent natif (imports, strings)
- ☑ Capture live lecture seule de l'API agent (67 chemins)
- ☑ docs/data-model.md, docs/architecture.md, docs/api-reference.md, docs/evidence/main-process.md
- ☑ Analyse UI (écrans, routes, tokens visuels) → docs/ui-components.md, docs/user-flows.md (16 parcours)
- ☑ docs/features.md (283 fonctionnalités : 69 P0 / 92 P1 / 122 P2), docs/investigation.md
- ☑ Textes : tables de chaînes importées (20 langues, assets/locales)

## Phase 2 — Socle
- ☑ Workspace Cargo (7 crates)
- ☑ ogh-protocol : enveloppe, verbes, codes résultat, routeur de chemins templatés
- ☑ ogh-model : types serde (forme JSON G HUB, aller-retour exact), règles métier (DPI, report rate, résolution de profil, G-Shift/M-state, persistants) — 35 tests
- ☑ ogh-store : SQLite + import/export settings.db (vérifié sur le vrai fichier : export identique) — 7 tests
- ☑ ogh-hid : transport HID++ (hidraw Linux / hidapi Windows), features 0x0000/0001/0003/0005/1B04/2201/8060/8070/8100, G502 simulé — 47 tests
- ☑ ogh-hid : validé en lecture sur la vraie G502 (features, DPI, report rate, effet courant #2D7D99 = API G HUB, 5 profils onboard + macros décodés) ; simulateur aligné ; backends Linux/Windows/macOS — 53 tests
- ☐ ogh-hid : écritures validées sur matériel (DPI, report rate, LED, profils) — à faire avec accord
- ☐ ogh-hid : 0x1300 LedSwControl (LED d'indicateur DPI)
- ☑ ogh-ui : shell GPUI + gpui-kit (accueil carrousel/grille, page appareil + rail d'outils, panneaux DPI/éclairage/assignations/mémoire/caméra, réglages, toasts 5 s, i18n FR/EN), animations spring — données de démo
- ☑ ogh-ui phase 2 : Jeux & applications (virtualisé), éditeur de macros, onglets éclairage + palettes, assignations glisser-déposer/G-Shift/M-state, polices Inter/JetBrains Mono, clavier/focus, bandeau agent déconnecté — 22 tests
- ☑ ogh-ui ↔ ogh-agent : connexion (agent existant 9110 / lancement détaché / in-process), lecture + écritures profils, applications, assignations, DPI, éclairage
- ☑ ogh-ui : envoi des macros à l'agent (MACRO_PLAYBACK via SET /card puis /assignment, test bout en bout)
- ◐ ogh-ui : mémoire intégrée branchée sur l'agent (mode, slot actif, sauvegarde d'un profil logiciel dans un slot : DPI, taux, boutons ; noms de slots et occupation restent à faire)
- ☐ ogh-ui : aperçu éclairage en direct et panneau caméra sur données réelles
- ◐ Conformance G HUB : 418 cas enregistrés, score 26 % → corrections en cours dans ogh-agent
- ☑ ogh-agent : 26 chemins API G HUB, abonnements, moteur de profils (verrou > manuel > premier plan > Bureau), hotplug événementiel, WebSocket 9110 — repos : 6,6 Mo RSS, 0 % CPU, 0,03 réveil/s, binaire 4,8 Mo
- ☑ ogh-agent : boutons physiques → assignations/macros (0x8110 MouseButtonSpy, simulateur), icône de zone de notification (Windows/Linux SNI/macOS) — repos 8,6 Mo, 0 % CPU
- ☑ Test matériel n°1 (sans clic) : détournement G6–G11 identique à G HUB, écriture DPI relue, profil appliqué, G HUB restauré — docs/evidence/g502-write-test-1.md
- ☐ Test matériel n°2 (avec l'utilisateur) : ordre des boutons, macros, DPI Shift, G-Shift, tray, arrêt propre
- ☐ Premier lancement : import automatique du settings.db de G HUB s'il existe
- ☐ Taille binaire Linux avec tray 8,8 Mo > 8 Mo (zbus) — à réduire
- ☑ ogh-input : MacroPlayer (simple/répétition/bascule), SendInput / uinput / CGEvent, premier plan événementiel (WinEventHook / X11 / NSWorkspace)

## Linux — premier test sur vraie machine (2026-11-28, Fedora 45 KDE Wayland, voir docs/linux-install.md)
- ☑ udev (hidraw + uinput), G502 lue, StreamCam lue (V4L2), premier plan KWin, tray SNI, démarrage UI 0,45 s
- ☑ Tray → fenêtre déjà ouverte ramenée devant sous KDE : `tray::focus_window` Linux trouve les `ogh-ui` vivants (/proc) et lance un script KWin ponctuel qui les active (kwin::raise), sans seconde instance. Vérifié : clic SNI → KWin active ogh-ui, pas de « started ». Reste : GNOME et autres (ProvideXdgActivationToken + XDG_ACTIVATION_TOKEN relayé par le socket d'instance unique)
- ◐ Démarrages lents (2 sur 11 dans le log) : 8,7 s (6,9 s avant « platform created ») et 10,3 s (8,5 s entre polices prêtes et « window created », donc création de la fenêtre et du GPU). Pas reproduit au repos (6 relances immédiates : 0,5 à 1,1 s). Le premier coïncide avec une compilation complète (3 409 fichiers de build écrits dans les 4 min, aucun en période témoin). Le second n'a pas de cause établie, peut-être le GPU occupé (CS2 lancé vers ce moment). Entre ces deux logs, main.rs ne fait que `open_window` : le temps est pris par la création de la fenêtre et de son rendu dans gpui (Vulkan)
- ☑ Zombies ogh-ui : un thread de l'agent attend l'UI lancée par le tray (0 zombie après ouverture puis fermeture)
- ☑ Descripteurs GPU hérités par l'agent lancé par l'UI : close_range(3, …) dans le fils avant exec (agent_link::spawn_agent), et l'UI attend l'agent qu'elle lance. Vérifié : aucun fd dri/udmabuf/memfd dans l'agent, qui survit à la fermeture de l'UI
- ☑ uinput : UinputSynth de l'app crée son appareil et envoie des événements (mouvement nul)
- ☑ Écritures DPI et luminosité sur la vraie G502 (relues, restaurées)
- ☑ Nom org.openghub.Focus et script KWin : toutes les 5 s, l'agent reprend le nom s'il l'a perdu et recharge le script si KWin ne l'a plus. Vérifié : script déchargé à la main, rechargé en moins de 5 s. La reprise du nom n'est pas provoquée en vrai, car le nom n'autorise pas le remplacement. La cause vue ici, les tests kwin sur le vrai bus, est corrigée aussi
- ☑ Sauvegarde settings.db.bak au premier démarrage : faite avec `VACUUM INTO` au lieu d'un checkpoint WAL suivi d'une copie du fichier. Le checkpoint échouait après quick_check suivi du passage en WAL sur une base neuve, reproduit dans le test a_new_database_is_backed_up_at_first_open
- ☑ Aperçu webcam : la page sortante recréait l'aperçu à chaque image du fondu (rafale EBUSY, requêtes d'orientation empilées). Il ne démarre plus que pour la page affichée. Vérifié par des liens openghub:// (caméra, accueil, caméra, souris) : 2 démarrages pour 2 visites
- ☑ Instance unique : l'accusé « k » n'est envoyé qu'après remise du réveil à la fenêtre. Une UI en fermeture n'accuse plus, et le nouveau lancement ouvre sa propre fenêtre (test a_closing_first_instance_lets_the_new_launch_open)
- ☑ Tests dépendants de l'environnement corrigés : configuration_round_trip compare avec la langue du système, kwin::tests sur un bus privé (6/6 et 40/40 sous Plasma en fr-FR)
- ☑ Boutons physiques G7/G8 (appui réel) : DPI_DOWN/DPI_UP traités en ≈ 8 ms, DPI changé sur la souris, notification OSD affichée
- ◐ Jeux sous Linux : ☑ recherche automatique 3 s après le démarrage de l'agent (comme G HUB ; vu : found=2 en 0 ms), en plus du bouton « Scanner maintenant ». Reste : Steam, ☑ Heroic (Epic et GOG, natif et Flatpak) et ☑ Lutris (pga.db en lecture seule, ses jeux Steam laissés au scan Steam), testés sur des fichiers d'exemple ; aucun des deux n'a de jeu sur cette machine, pas de catalogue G HUB, donc noms et identifiants G HUB absents. ☑ « Scanner maintenant » cliqué dans l'UI : Counter-Strike 2 et Esports Manager 2026 ajoutés à la vraie config, avec leur dossier Steam
- ◐ macOS : depuis le dépôt public, la CI GitHub macOS compile tout le workspace (agent, HID++, interface) et passe tests et clippy (2026-11-29). Elle a révélé une course dans les scripts Lua, corrigée. Le job `macos-smoke` lance l'app dans une vraie session macOS : agent, icône de barre de menus, premier plan (TextEdit détecté), interface ouverte. Démarrage avec la session : LaunchAgent. Paquets Apple silicon et Intel publiés depuis v0.3.3, avec attestations de provenance. Restent CGEvent (autorisation Accessibilité), une vraie souris, l'aperçu webcam, la signature et notarisation Apple (issue #1). Avant : le code sans C (ogh-model, ogh-protocol, ogh-input avec son tray, donc l'injection CGEvent, le premier plan et l'icône de barre de menus) passe `cargo check` et clippy `-D warnings` pour arm64 et x86_64 depuis Linux (`scripts/check-macos.sh`, 2026-11-29). ogh-hid, ogh-agent et ogh-ui demandent le SDK d'Apple (hidapi : IOKit ; gpui : shaders Metal), donc un Mac.
  - ☐ La CI GitHub a un runner macOS, mais aucune exécution ne part : facturation refusée sur le dépôt privé. Rendre le dépôt public la débloque gratuitement.
- ☑ Mises à jour de l'app (F-UPD-01/02/09) : releases GitHub du projet, SHA-256 vérifié, installation et relance automatiques, essai réel de bout en bout sous Linux. `scripts/release.sh` publie.
  - ☑ Dépôt public ; releases publiées par la CI sur tag (`scripts/release.sh X.Y.Z`), page de téléchargement https://yannbirba.github.io/openghub/. Première release : v0.3.1 (la v0.3.0, publiée vide, est verrouillée par l'option de releases immuables).
- ☑ Visites guidées (F-ONG-05) : interrupteurs analogiques et personnalisation complète du clavier, depuis Réglages › Général ; visite des interrupteurs analogiques vue à l'écran.
- ☑ Touches CS2 relues : l'agent prenait parfois un emplacement de touches vide de CS2 (`slot1` à `slot3`, même date que `slot0`) et retombait sur le catalogue.
- ☑ État de sauvegarde de la mémoire intégrée (F-ONB-12) sur la vraie G502 : écriture réelle par l'agent en 3,0 s, indicateur affiché pendant toute la requête ; secteurs sauvegardés puis restaurés à l'identique (`cargo run -p ogh-hid --example onboard_backup`).
- ☑ Autres bureaux en conteneur (`scripts/containers/test-desktops.sh`) : Sway et GNOME 51 OK (natif, Wine, Proton). Corrigés : extension GNOME refusée par GNOME 51, chemin Wine sur C:.
  - ☐ Hyprland : scénario prêt (`test-desktops.sh hyprland`), mais Hyprland ne démarre pas ici. Il exige un GPU avec GBM, et la machine a une NVIDIA à pilote propriétaire. Le protocole IPC est testé contre un faux Hyprland (`wm_ipc::tests::hyprland_active_window`). X11 : abandonné (décision du 2026-11-28).
  - ☑ Couleur de la StreamCam détectée sans G HUB : l'agent lit le modèle étendu dans l'unité d'extension Logitech Device Information (sélecteur 11 ; 1 = graphite sur la vraie caméra, la valeur que G HUB avait enregistrée). La blanche n'a pas été lue (`HYPOTHESIS` : 0). Le sélecteur d'image permet toujours de corriger. Image graphite vue à l'écran ; message du micro sous l'aperçu vu à l'écran.
- ☑ Macro sur un vrai appui : « Couteau » sur G6 joué dans CS2. Appuis perdus au premier usage corrigés (clavier virtuel créé d'avance, attente de 300 ms, touche tenue notée avant l'appui, périphérique recréé si l'écriture échoue).
  - ☑ Touches 1 à 4 bloquées dans CS2 : plus revues depuis les correctifs du clavier virtuel (retour de l'utilisateur, 2026-11-28).
- ☑ Commandes de jeu sans G HUB (F-PRO-21). L'agent lit les touches que le jeu a enregistrées (`game_binds.rs`) : Source 2 (`userdata/<id>/<appid>/{local,remote}/cfg/*user_keys*.vcfg`), Source (`<mod>/cfg/config.cfg`) et Unreal (`Saved/Config/Windows*/Input.ini`, préfixe Proton). Le catalogue maison `crates/ogh-agent/data/game_commands.json`, écrit à la main et embarqué, nomme les commandes (« Couteau ») et donne les touches par défaut quand le jeu n'a rien enregistré. Vérifié sur le vrai CS2 : 25 commandes avec les touches du joueur ; onglet Commandes du profil CS2 vu à l'écran.
  - ☐ Unity et les autres moteurs (touches dans le registre ou en binaire) : seulement par le catalogue, qui ne connaît que CS2.
  - ☐ Sous Windows, Unreal : `%LOCALAPPDATA%` n'est pas relié au jeu (seul le préfixe Proton l'est).
- ☑ Images embarquées (⚠ fichiers Logitech, paquet pour usage perso) : RPM (/usr/share/open-g-hub/assets/ghub) et archive. Installé pour l'utilisateur (~/.local/lib/open-g-hub, sans root) : l'UI trouve les images (log `image depots`). Affiches : CS2 vient du dépôt G HUB, Esports Manager 2026 est téléchargé depuis Steam dans ~/.cache/OpenGHUB/posters. Le cache des affiches est maintenant indexé par URL, donc une affiche donnée par un scan est chargée sans relancer l'UI. Reste à le voir à l'écran
- ☑ Bascule de profil par jeu (CS2 natif) : CS2 au premier plan → profil CS2 (en 0 ms dans le log), retour au profil bureau en quittant le jeu (sur ghostty et plasmashell), réglage des boutons détournés appliqué à chaque bascule (3 et 4 en plus dans CS2). G6 appuyé dans le jeu : détecté (75 µs), sans assignation dans ce profil
- ◐ Jeux Proton/Wine : foreground::linux_executable traduit le programme Windows de la ligne de commande (Z:\ = racine Linux, autres lecteurs via le préfixe, sinon STEAM_COMPAT_INSTALL_PATH) quand l'exécutable est wine*-preloader. Utilisé par KWin, X11 et i3/Sway. Test unitaire OK ; reste à vérifier avec un vrai jeu Proton
- ◐ Micro de la StreamCam introuvable (`/audio/<cam>/volume` → NO_SUCH_PATH) : la carte son StreamCam est sur le profil « off » dans PipeWire (config du système). L'agent le détecte (carte présente sans source) et l'écrit dans son log. pactl/wpctl ont un délai max de 2 s, au lieu des 4,1 s vus. ☑ L'UI Linux affiche à la place du curseur de gain : « Le système ne propose pas de micro pour cette caméra : vérifiez que son profil audio n'est pas sur Désactivé… ». Pas vu à l'écran
- ☑ scripts/linux-check.py : vérification relançable (udev, processus, zombies, fd hérités, noms D-Bus, fichiers, agent, journaux ; --write pour DPI et scan)
- ☐ À tester (appui physique ou capture d'écran nécessaires) : images à l'écran, macro jouée sur appui (aucune macro assignée au profil actif), G9–G11, effets d'éclairage, tray → menu profils

## Phase 3 — Fonctionnalités (une par une, testées)
- ◐ Accueil : liste/carrousel des appareils (UI faite, branchement agent à faire)
- ◐ Profils & applications : création, copie avec assignations, renommage, suppression (tests profiles.rs, api.rs) ; bascule auto au premier plan (api.rs profile_switch_applies_dpi_to_device) ; profil persistant à vérifier
- ☐ Assignations (slot → card) : touches, souris, média, macros, système
- ◐ Sensibilité DPI : niveaux triés (F-DPI-01, test dpi_features), limite 5 niveaux, défaut/actif, DPI shift tenu, plage lue sur l'appareil (F-DPI-05) ; taux de rapport (F-DPI-06, test dpi_features) et persistance par profil (F-DPI-07, test dpi_features) couverts
- ◐ LIGHTSYNC : effets firmware OFF/FIXED/CYCLE/BREATHING et paramètres relus sur le simulateur ; carte de sync du profil (F-LGT-12, P1) remplace les effets firmware ; palettes en lecture seule et custom persistée (F-LGT-05) ; plage de période 1000–20000 ms et indicateur de sync UI à faire
- ◐ Mémoire intégrée (onboard profiles) : mode, slot actif et sauvegarde d'un profil dans un slot (F-ONB-03, test sur G502 simulée)
- ☑ Éditeur de macros : envoi à l'agent et lecture des séquences vérifiés par test
- ☐ Réglages application
- ☐ Webcam (StreamCam) — UVC (F-CAM-*) : pas de contrôle UVC côté agent ; à concevoir avec le matériel
- ☐ Scripts Lua (API G-series)
- ☑ F-ONB-09 : bandeau sur les panneaux DPI et LIGHTSYNC en mode intégré (test device.rs)
- ◐ F-NOT-01 : durée de glissement 350 ms et vie de 5 s testées (theme.rs) ; F-SET-11 : tailles de fenêtre testées (theme.rs) ; F-ONG-01 : état du splash testé (app.rs), rendu non vu ; F-HOM-08 : prédicat de recherche testé (validate.rs), champ de recherche UI à brancher ; F-NOT-02 : Entrée valide ou refuse selon le danger, Échap refuse (test confirm_tests) ; F-HOM-08 : champ de recherche branché dans le menu profil (rendu non vu) ; F-ASG-02 : cible du dépôt testée sur M2+G-Shift (mock.rs drop_on_a_button_writes_only_the_current_layer) ; le geste de glisser lui-même n'est pas testé
- ☑ Diagnostic Windows : le build debug cross-compilé ne peut pas tourner ailleurs (shaders GPUI chargés depuis le chemin de compilation) ; build release natif requis (scripts/build-windows.ps1) ; journal %LOCALAPPDATA%\OpenGHUB\ogh-ui.log
- ☑ Installation Windows : scripts/package-windows.sh (zip, debug refusé sauf FORCE_DEBUG=1), scripts/build-windows.ps1 (release natif), scripts/install-windows.ps1 ; voir docs/windows-install.md. Build debug Windows vérifié depuis WSL ; release croisée bloquée par fxc.exe ; installeur PowerShell non exécuté (pas de PowerShell ici)
- ☑ F-ASG-05 (clic souris) et F-ASG-06 (touche média) : tests actions.rs
- ☑ F-TRY-04 : relance de l'agent seulement après 60 s d'absence (tests connection.rs, agent_link.rs) ; backoff 1-2-4-8-16 s déjà testé
- ☑ F-PAI-08 (USB seulement, test devices.rs ; LIGHTSPEED/Bluetooth/Unifying non couverts) ; F-MAC-14 couvert par api.rs (suppression d'une card retire ses assignations)
- ☑ F-MAC-13 : validation côté agent (GET /macros/validate, appui sans relâchement et relâchement sans appui, par voie ; tests macro_validate.rs). Souris : pas de paire à vérifier dans une card (clic unique)
