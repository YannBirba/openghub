# État des fonctions P2

Suivi des fonctions P2 de `features.md` déjà commencées ou exclues.
T = testé, P = partiel, « hors périmètre » = dépend d'un service Logitech.

| ID | Fonction | État | Preuve |
|---|---|---|---|
| F-CRA-02 | Sentry (main et renderer) | hors périmètre | service de rapports de Logitech (features.md §28) ; `crash_reporting/status` = false |
| F-CRA-03 | Rapport d'erreur manuel | hors périmètre | features.md §28 |
| F-CRA-04 | Analytique (« scarif ») | hors périmètre | features.md §28 |
| F-CRA-05 | Invite de notation | hors périmètre | features.md §28 |
| F-CRA-06 | Lien de commentaires | hors périmètre | features.md §28 |
| F-DPI-11 | Taux de rapport sans fil | P | `wirelessRate` validé contre `wireless_rates` (dpi.rs `report_rates_and_settings`). Non fait : `/wireless/<id>/report_rate`, application à l'appareil, UI, avertissement 2 kHz |
| F-DPI-13 | Angle snapping | P | interrupteur dans l'UI si l'appareil l'annonce ; octet 17 du profil intégré lu et écrit. Non fait : l'interrupteur ne part pas à l'agent, pas de route `/mouse/<id>/angle_snapping`, pas de test |
| F-HOM-05 | Carrousel horizontal (ancien) | P | carrousel avec flèches, points et focus (`views/home.rs`), disposition `carousel` persistée (F-HOM-04). Non fait : élément sélectionné non persisté, pas de test du carrousel |
| F-HOM-09 | Pilote bloqué / bloqueurs | P | fait sous F-HOM-14 : carte BLOCKED + aide, `GET /devices/<id>/blockers` ; tests `blocked_devices_are_listed_with_their_blocker`, `blocked_devices_explain_why`. Non fait : `/devices/<id>/blocker/resolve`, résolution assistée |
| F-HOM-12 | Image d'appareil préférée | P | `preferredImage` gardé par appareil (persistent_data, test `device_persistent_data_is_merged_broadcast_and_kept`), image de variante choisie par `_ext<N>`. Non fait : sélecteur de variante dans l'UI, `preferredImage` jamais lu |
| F-HOM-13 | Tuile de recommandation | hors périmètre | tuile alimentée par un service web Logitech ; le réglage `deviceRecommendation` est seulement gardé |
| F-INT-03 | Applet Discord | hors périmètre | jeton Discord via l'AWS de Logitech (features.md §28) |
| F-INT-04 | Overwolf | hors périmètre | Overwolf (features.md §28) |
| F-INT-06 | Logi Plugin Service (LPS) | hors périmètre | LPS, service Logitech (features.md §28) |
| F-ONG-03 | Opt-in e-mail | hors périmètre | rattachée au compte Logitech (features.md §28) |
| F-PRO-06 | Jaquettes de jeux | P | affiches officielles lues dans le dépôt de G HUB installé (`depot.rs`, `official_art.rs`), sinon affiche générée ; depot.rs `poster_slugs`. Non fait : affiches servies par l'agent (rien sans G HUB installé), test du chargement |
