# Statut des lignes P0 (docs/features.md)

Légende : **T** testé (agent ou logique UI, sur la G502 simulée quand il y a un appareil) ·
**P** partiel (une partie est testée, le reste non) · **N** non testé.

« Rendu » signifie que l'élément visuel n'a jamais été vu à l'écran : seule sa logique est testée.

| ID | Fonction | Statut | Test ou raison |
|---|---|---|---|
| F-HOM-01 | Liste des appareils | T | api.rs (`devices/list`) |
| F-HOM-02 | États d'appareil | P | ABSENT/ACTIVE (api.rs, reattach) ; autres états non testés |
| F-HOM-03 | État vide | P | agent vide testé ; écran vide non rendu |
| F-HOM-08 | Sélecteur de profil | P | prédicat de recherche (validate.rs) ; champ dans le menu, rendu non vu |
| F-DEV-01 | Canvas de l'appareil | P | repères et zones depuis les données officielles ; rendu non vu |
| F-DEV-02 | Menu d'outils | T | app.rs `tools_tests` |
| F-DEV-05 | Réglages globaux | N | aucun test |
| F-DEV-10 | Mode individualité | N | aucun test (fonctionnalité non implémentée) |
| F-PRO-01 | Gestionnaire des jeux | P | agent (applications_crud) ; overlay non rendu |
| F-PRO-02 | Bureau par défaut | T | api.rs (profil Bureau) |
| F-PRO-03 | Ajout d'une application | T | api.rs `create_game` |
| F-PRO-07 | Modifier / supprimer / désactiver | P | suppression testée ; désactivation non testée |
| F-PRO-09 | Profils multiples | T | profiles.rs, api.rs `profiles_crud` |
| F-PRO-10 | Profil actif manuel | T | api.rs (`profile/active`) |
| F-PRO-11 | Bascule automatique | T | api.rs `profile_switch_applies_dpi_to_device` |
| F-PRO-13 | Profil persistant | T | api.rs ; profiles.rs `persistent_profile_disables_automatic_switching` |
| F-ASG-01 | Panneau d'assignations | P | rendu non vu ; onglets non testés |
| F-ASG-02 | Glisser-déposer | P | cible testée (mock.rs `drop_on_a_button…`) ; geste non testé |
| F-ASG-03 | Écriture de l'assignation | T | api.rs, buttons.rs |
| F-ASG-04 | Touches clavier | T | buttons.rs `keystroke_assignment_is_typed` |
| F-ASG-05 | Boutons et actions souris | P | clic (actions.rs), molette inclinée (buttons.rs), DPI (buttons.rs) ; double-clic non testé |
| F-ASG-06 | Touches média | T | actions.rs `a_media_card_presses…` |
| F-ASG-12 | Couche G-Shift | T | buttons.rs `g_shift_layer_and_wheel_tilt` |
| F-ASG-14 | Désassigner / défaut | T | buttons.rs ; mock.rs `layers_and_restore_default` |
| F-MAC-01 | Éditeur de macros | P | logique (macros.rs) ; rendu non vu |
| F-MAC-02 | Types de macro | P | conversion des 4 modes (macro_card.rs) ; interprétation réelle non confirmée |
| F-MAC-03 | Enregistrement de frappes | N | simulé en UI, aucun test |
| F-MAC-04 | Étape délai | P | format_delay (macros.rs) ; rendu non vu |
| F-MAC-05 | Délai standard 50 ms | P | constante et `use_default_delay` testés côté carte |
| F-MAC-13 | Validation côté agent | T | macro_validate.rs |
| F-MAC-14 | Liste et suppression | P | suppression de card (api.rs) ; liste UI non testée |
| F-MAC-15 | Annuler l'édition | N | logique `macro_dirty` non testée |
| F-MAC-16 | Exécution des macros | T | macro_card_plays…, actions.rs |
| F-DPI-01 | Niveaux triés | T | dpi_features.rs |
| F-DPI-02 | Ajouter / supprimer | P | refus au-delà de 5 (api.rs) ; ajout/suppression UI non testés |
| F-DPI-03 | Défaut et actif | T | api.rs profile switch |
| F-DPI-04 | DPI Shift | T | buttons.rs `dpi_buttons_drive_the_sensor` |
| F-DPI-05 | Plage et pas | T | api.rs (`mouse/info`) |
| F-DPI-06 | Taux de rapport | T | dpi_features.rs |
| F-DPI-07 | Persistance DPI | T | dpi_features.rs |
| F-LGT-01 | Panneau par zone | P | aperçu testé (lighting preview), sélection de zone non testée |
| F-LGT-02 | Effets firmware | T | lighting.rs |
| F-LGT-03 | Paramètres d'effet | P | couleur, période, intensité testées ; plage 1000–20000 ms non vérifiée |
| F-LGT-04 | Sélecteur de couleur | N | UI non testée |
| F-ONB-01 | Mode mémoire intégrée | T | api.rs, agent_link.rs |
| F-ONB-02 | Gestionnaire des slots | T | onboard_save.rs, agent_link.rs, UI logique |
| F-ONB-03 | Sauvegarde dans un slot | T | onboard_save.rs |
| F-ONB-04 | Slot actif | T | agent_link.rs `onboard_mode_and_active…` |
| F-ONB-09 | Fonctions indisponibles | P | quels panneaux (device.rs) ; bandeau non rendu |
| F-ONB-12 | État de sauvegarde | N | non implémenté |
| F-CAM-01 | Panneau webcam | N | non implémenté (décision en attente) |
| F-CAM-02 | Presets caméra | N | non implémenté (décision en attente) |
| F-CAM-03 | Recadrage | N | non implémenté (décision en attente) |
| F-CAM-04 | Exposition | N | non implémenté (décision en attente) |
| F-CAM-05 | Image | N | non implémenté (décision en attente) |
| F-CAM-06 | Mise au point | N | non implémenté (décision en attente) |
| F-CAM-14 | Paramètres caméra (card) | N | non implémenté (décision en attente) |
| F-PAI-08 | Type de connexion | P | USB testé (devices.rs) ; LIGHTSPEED/Bluetooth/Unifying non testés |
| F-NOT-01 | Bandeau 0,35 s, 5 s | P | durées testées (theme.rs) ; rendu non vu |
| F-NOT-02 | Confirmations | P | Entrée/Échap (app.rs `confirm_tests`) ; rendu non vu |
| F-NOT-03 | Pile de toasts | P | pile existante ; rendu non vu |
| F-SET-01 | Page Paramètres | N | onglets non testés |
| F-SET-03 | Profil persistant dans les réglages | P | agent (F-PRO-13) ; réglage UI non testé |
| F-SET-11 | Fenêtre sans cadre | P | tailles testées (theme.rs) ; rendu non vu |
| F-SET-13 | Configuration globale | T | api.rs `configuration_round_trip` |
| F-ONG-01 | Splash | P | état testé (app.rs `startup_tests`) ; rendu non vu |
| F-TRY-04 | Relance de l'agent | P | backoff (connection.rs) et seuil de 60 s testés ; relance réelle non testée |

**Bilan** : ce tableau compte 74 lignes. Les lignes T restent les seules vérifiées de bout en bout ; les lignes P ont une partie de leur logique testée ; les lignes N n'ont aucun test.
