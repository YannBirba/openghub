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
