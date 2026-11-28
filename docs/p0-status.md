# Statut des lignes P0 (docs/features.md)

Légende : **T** testé (agent ou logique UI, sur la G502 simulée quand il y a un appareil) ·
**P** partiel (une partie est testée, le reste non) · **N** non testé.

« Rendu » signifie que l'élément visuel n'a jamais été vu à l'écran : seule sa logique est testée.

| ID | Fonction | Statut | Test ou raison |
|---|---|---|---|
| F-HOM-01 | Liste des appareils | T | api.rs (`devices/list`) |
| F-HOM-02 | États d'appareil | T | agent : INITIALIZING puis ACTIVE au branchement, ABSENT au retrait (api.rs `device_state_broadcasts_on_detach_and_attach`) ; UI : libellé G HUB par état, seul ACTIVE s'ouvre (mock.rs `device_states_have_labels_and_only_active_opens`) |
| F-HOM-03 | État vide | T | agent vide testé ; écran « Connect Your Gear » vu à l'écran (UI Linux sans appareil, 2026-11-22) |
| F-HOM-08 | Sélecteur de profil | T | prédicat de recherche (validate.rs) ; menu vu à l'écran, ouverture animée (rafale de captures) |
| F-DEV-01 | Canvas de l'appareil | T | repères et zones depuis les données officielles ; rendu vu (vues Dessus/Côté, Windows et Linux) |
| F-DEV-02 | Menu d'outils | T | app.rs `tools_tests` |
| F-DEV-05 | Réglages globaux | T | panneau selon les capacités : micrologiciel, mode mémoire intégrée (même action que le panneau mémoire, vu en démo), angle snapping et veille si l'appareil les a, restauration ; DPI toujours allumé : F-DPI-09 (P1, effet matériel non identifié) |
| F-DEV-10 | Mode individualité | T | webcam `individualMode` ; réglages dans les slots `<signature>:<ATTRIBUTE>` (api.rs `webcam_changes_are_kept_in_per_instance_cards`) ; cartes G HUB de la StreamCam réappliquées au branchement (9/9, valeurs vues dans le panneau) |
| F-PRO-01 | Gestionnaire des jeux | T | agent (applications_crud) ; page vue à l'écran, sortie animée vers l'accueil |
| F-PRO-02 | Bureau par défaut | T | api.rs (profil Bureau) |
| F-PRO-03 | Ajout d'une application | T | api.rs `create_game` |
| F-PRO-07 | Modifier / supprimer / désactiver | T | suppression testée ; `SET /application/disable {applicationId, isDisabled}` (forme lue dans le renderer G HUB) : plus de bascule automatique, Bureau refusé (api.rs `disabled_application_does_not_switch_profiles`) ; bouton et état « Désactivée » vus sur CS2 puis réactivé ; Bureau reconnu par son nom (plus de boutons Oublier/Désactiver dessus) |
| F-PRO-09 | Profils multiples | T | profiles.rs, api.rs `profiles_crud` |
| F-PRO-10 | Profil actif manuel | T | api.rs (`profile/active`) |
| F-PRO-11 | Bascule automatique | T | api.rs `profile_switch_applies_dpi_to_device` |
| F-PRO-13 | Profil persistant | T | api.rs ; profiles.rs `persistent_profile_disables_automatic_switching` |
| F-ASG-01 | Panneau d'assignations | T | rendu vu ; onglets avec soulignement à ressort vus en rafale |
| F-ASG-02 | Glisser-déposer | T | cible testée (mock.rs `drop_on_a_button…`) ; geste réel vu à l'écran (« Double clic » glissé sur G9, mode démo, ui-shot -Drag) |
| F-ASG-03 | Écriture de l'assignation | T | api.rs, buttons.rs |
| F-ASG-04 | Touches clavier | T | buttons.rs `keystroke_assignment_is_typed` |
| F-ASG-05 | Boutons et actions souris | T | clic (actions.rs), molette inclinée (buttons.rs), DPI (buttons.rs), double-clic (actions.rs `the_double_click_card_clicks_twice`) |
| F-ASG-06 | Touches média | T | actions.rs `a_media_card_presses…` |
| F-ASG-12 | Couche G-Shift | T | buttons.rs `g_shift_layer_and_wheel_tilt` |
| F-ASG-14 | Désassigner / défaut | T | buttons.rs ; mock.rs `layers_and_restore_default` |
| F-MAC-01 | Éditeur de macros | T | logique (macros.rs) ; rendu vu, types et étapes animés (rafales) |
| F-MAC-02 | Types de macro | T | conversion des 4 modes (macro_card.rs) ; exécution sur la souris simulée : simple (`macro_card_plays_its_sequence_on_press`), répéter tant que maintenu (`repeat_macro_loops_while_held`), basculer (`toggle_macro_starts_and_stops_on_presses`) |
| F-MAC-03 | Enregistrement de frappes | T | `Recorder` (macro_editor.rs `recorder_tests`) : délais réels ou standard, auto-répétition ignorée, touches tenues relâchées à l'arrêt ; vu à l'écran (A puis B tapés au clavier, mode démo) |
| F-MAC-04 | Étape délai | T | format_delay (macros.rs) ; étape « RETARD · 50 ms » vue à l'écran, ajout animé (rafale) |
| F-MAC-05 | Délai standard 50 ms | T | constante et `use_default_delay` testés côté carte ; option et valeur 50 ms vues, appliquées à l'enregistrement (A, B séparés par 50 ms) |
| F-MAC-13 | Validation côté agent | T | macro_validate.rs |
| F-MAC-14 | Liste et suppression | T | suppression de card + affectations (api.rs) ; les macros séquence de l'agent (importées de G HUB) deviennent éditables (macro_card.rs `cards_come_back_as_editable_macros`, aller-retour des 4 modes) ; liste, éditeur et suppression confirmée vus à l'écran ; l'UI envoie désormais REMOVE /card (avant : suppression locale seulement, la macro revenait) |
| F-MAC-15 | Annuler l'édition | T | `draft_dirty` testé ; confirmation Annuler / Abandonner / Enregistrer vue à l'écran après ajout d'une étape |
| F-MAC-16 | Exécution des macros | T | macro_card_plays…, actions.rs |
| F-DPI-01 | Niveaux triés | T | dpi_features.rs |
| F-DPI-02 | Ajouter / supprimer | T | refus au-delà de 5 (api.rs) ; ajout/suppression UI vus en rafale (mode démo) |
| F-DPI-03 | Défaut et actif | T | api.rs profile switch |
| F-DPI-04 | DPI Shift | T | buttons.rs `dpi_buttons_drive_the_sensor` |
| F-DPI-05 | Plage et pas | T | api.rs (`mouse/info`) |
| F-DPI-06 | Taux de rapport | T | dpi_features.rs |
| F-DPI-07 | Persistance DPI | T | dpi_features.rs |
| F-LGT-01 | Panneau par zone | T | aperçu testé (lighting preview) ; sélection de zone vue (Freestyle → Logo : contour sur le logo, effet propre à la zone) |
| F-LGT-02 | Effets firmware | T | lighting.rs |
| F-LGT-03 | Paramètres d'effet | T | couleur, période, intensité testées ; plage 1000–20000 ms par pas de 100, inversée, luminosité 1–100 % (lighting.rs `effect_ranges`), mêmes fonctions à l'affichage et au glissement |
| F-LGT-04 | Sélecteur de couleur | T | aller-retour hex ↔ TSL exact (agent_sync.rs `picked_colours_round_trip_to_the_device`) ; clic sur une couleur de palette vu à l'écran (hex, teinte, aperçu de la souris) |
| F-ONB-01 | Mode mémoire intégrée | T | api.rs, agent_link.rs |
| F-ONB-02 | Gestionnaire des slots | T | onboard_save.rs, agent_link.rs, UI logique |
| F-ONB-03 | Sauvegarde dans un slot | T | onboard_save.rs |
| F-ONB-04 | Slot actif | T | agent_link.rs `onboard_mode_and_active…` |
| F-ONB-09 | Fonctions indisponibles | T | quels panneaux (device.rs) ; bandeau vu à l'écran (PPP en mode mémoire intégrée, réglages grisés) ; texte qui passe à la ligne (corrigé) |
| F-ONB-12 | État de sauvegarde | T | bouton « Écriture dans la mémoire du dispositif… » (sablier animé, pas de 2e écriture) tant que la requête dure, puis message G HUB « … enregistré comme Profil intégré » (vu en démo). Vraie G502 HERO (Linux, 2026-11-28) : `SET /onboard_profiles/<id>/profile` sur l'emplacement 5 réussit en 3,0 s (écriture du secteur 285 ms, le reste est la relecture de contrôle), donc l'indicateur reste 3 s. Secteurs sauvegardés avant et restaurés à l'identique après (`ogh-hid` example `onboard_backup`) |
| F-CAM-01 | Panneau webcam | T | contrôles UVC lus sur la caméra (DirectShow), écriture testée sur la StreamCam (luminosité) |
| F-CAM-02 | Presets caméra | T | choix par groupe ; dupliquer (« NOUVEAU MODE VIDÉO/CAMÉRA n », nouvel UUID), renommer (Entrée garde, perte de focus annule), supprimer avec confirmation (retour au premier préréglage intégré ; l'agent libère l'emplacement persistant : api.rs `webcam_changes_are_kept_in_per_instance_cards`) ; parcours complet vu sur la vraie StreamCam puis réglage « Manuel 2 » remis (même carte d0659e35) |
| F-CAM-03 | Recadrage | T | zoom, panoramique et inclinaison UVC (DirectShow ids 0/1/3, V4L2 `*_ABSOLUTE`) lus et réglés, vus sur la vraie StreamCam ; préréglages de recadrage (Par défaut, Zoom 1,5x/2x, perso) par F-CAM-02 ; carte ↔ UVC testée (camera_settings.rs) |
| F-CAM-04 | Exposition | T | tables de G HUB (dépôt d'appareils, `valueMap`) : exposition 1/2000…1/17 s ↔ UVC 100 µs ↔ log2 Windows, gain ISO 100–1600 ↔ brut (ISO/100−1)×16, `hdr` ↔ compensation du contre-jour, `priority` ↔ CT_AE_PRIORITY (IKsControl sous Windows, V4L2 `exposure_auto_priority`) ; camera_settings.rs `ghub_value_maps`, `cards_become_uvc_writes` ; vu sur la vraie StreamCam (1/30 s, ISO 100, priorité basculée puis remise) |
| F-CAM-05 | Image | T | luminosité, contraste, saturation, netteté, balance des blancs UVC ; cartes appliquées et presets (Noir et blanc) vérifiés sur la StreamCam |
| F-CAM-06 | Mise au point | T | mise au point et mode auto UVC ; carte par défaut (auto) appliquée au branchement, presets Par défaut / Manuel |
| F-CAM-14 | Paramètres caméra (card) | T | chaque réglage est enregistré dans la carte du slot (carte « manual adjustment » créée à partir d'une carte en lecture seule, comme G HUB) et réappliqué au branchement (camera_settings.rs, api.rs) |
| F-PAI-08 | Type de connexion | P | USB testé (devices.rs) ; appareils derrière un récepteur LIGHTSPEED / Unifying / Bolt (PID C52B…C54D) : chaque index 1–6 qui répond est ouvert sur sa propre poignée du récepteur (réponses triées par index), avec son PID sans fil (entrée firmware active), affiché « LIGHTSPEED » (HYPOTHÈSE pour Unifying / Bolt), et enregistré sous `<chemin du récepteur>#<index>`, détaché avec le récepteur ; DPI, boutons et batterie passent par lui (tests/sim.rs `devices_behind_a_receiver`, tests/devices.rs `devices_behind_a_receiver_are_listed`, devices `paired_paths`). Souris allumées ou réveillées plus tard : l'agent active les notifications sans fil du récepteur (registre HID++ 1.0 0x00, écriture dans le récepteur seulement) et écoute les notifications de connexion 0x41 sur une poignée à part : connexion → ouverture et attache (4 essais, le temps que la souris réponde), déconnexion → détache (receiver.rs `connection_notifications`, tests/devices.rs `receiver_connections_attach_and_detach`). Bluetooth : collection HID++ BLE (page 0xFF43, usage 0x0202, rapports longs seuls) reconnue à l'énumération (hidraw et hidapi), bus Bluetooth relevé (uevent 0x0005, `BusType::Bluetooth`), affiché « BLUETOOTH » avec son PID Bluetooth, batterie lue (hidraw.rs `bluetooth_hidpp_collection`, tests/devices.rs `bluetooth_devices_are_listed`). Reste : vérification sur un vrai récepteur et une vraie souris Bluetooth (aucun ici) |
| F-NOT-01 | Bandeau 0,35 s, 5 s | T | durées testées (theme.rs) ; messages vus à l'écran (« Agent reconnecté », « … enregistré comme Profil intégré ») |
| F-NOT-02 | Confirmations | T | Entrée/Échap (app.rs `confirm_tests`) ; dialogue Annuler / Abandonner / Enregistrer vu (annulation de macro) |
| F-NOT-03 | Pile de toasts | T | pile existante ; « Agent reconnecté » vu à l'écran |
| F-SET-01 | Page Paramètres | T | onglets Général, Mon équipement, À propos (settings.rs `settings_tabs_and_labels`) ; vus à l'écran ; Mon équipement ouvre l'appareil sur ses réglages ; pas d'onglets Mises à jour ni Analytique (docs/differences.md) |
| F-SET-03 | Profil persistant dans les réglages | T | agent (F-PRO-13) ; section « Profil permanent » des paramètres : Aucun + chaque profil « Application · Profil », choix vu à l'écran (même chemin `set_persistent` que l'interrupteur de la page Applications) |
| F-SET-11 | Fenêtre sans cadre | T | tailles testées (theme.rs) ; barre de titre personnalisée (réduire, agrandir, fermer) sur toutes les captures, Windows et Linux ; fermeture par la croix sans erreur (20 cycles) |
| F-SET-13 | Configuration globale | T | api.rs `configuration_round_trip` |
| F-ONG-01 | Splash | T | état testé (app.rs `startup_tests`) ; reste affiché jusqu'à la liste complète des appareils (/agent/status) |
| F-TRY-04 | Relance de l'agent | T | backoff et seuil de 60 s testés ; reconnexion réelle vue (agent tué puis relancé) ; l'agent se relance seul après une panique (vérifié avec une vraie panique) |

**Bilan** : ce tableau compte 74 lignes. Les lignes T restent les seules vérifiées de bout en bout ; les lignes P ont une partie de leur logique testée ; les lignes N n'ont aucun test.
| F-ASG-09 | Actions appareil | P | cartes G-Shift, « Niveau de batterie » et « Cycle du profil enregistré » dans l'onglet Système, montrées selon l'appareil comme dans G HUB : batterie seulement si l'appareil a un niveau de batterie, cycle seulement s'il a une mémoire intégrée, G-Shift caché si `excludeGShift` (cards.rs `device_cards_follow_the_device`) ; G-Shift maintenu = couche `_shifted` (tests/buttons.rs `g_shift_layer_and_wheel_tilt`) ; cycle des profils (F-PRO-15) ; en mode hôte, « Niveau de batterie » affiche le niveau en notification et en OSD (HYPOTHÈSE : non observé dans G HUB), rien sans batterie (tests/buttons.rs `battery_level_card_announces_the_level`) ; en mémoire intégrée, fonctions spéciales du firmware (onboard_save.rs). Non fait : vrai appareil sans fil (simulateur seulement), pas vu à l'écran |
| F-X-04 | Navigation latérale globale | P | bouton hamburger (`HOME_ARIA_NAVIGATION`) dans la barre de titre, caché quand Jeux et applications est ouvert, comme G HUB ; tiroir à ressort avec Accueil, Jeux et applications et Paramètres (clés G HUB), entrée en cours mise en avant ; Échap, clic à côté, choix d'une entrée ou changement de page le ferment (views/nav.rs `entries_follow_g_hub`, `current_entry`). Sans Communauté ni Ressources Logitech. Non fait : pas vu à l'écran ; focus clavier sur la première entrée |
