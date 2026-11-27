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
| F-DPI-13 | Angle snapping | P | route G HUB `/mouse/<id>/angle_snapping` (`SET {value}` puis `GET` ; refus `NOT_SUPPORTED` sans la capacité, annoncée si la fonction HID++ 0x2230 existe), valeur gardée par appareil ; mode intégré : octet 17 du profil actif lu / écrit / relu, et écrit à l'enregistrement d'un profil en mémoire ; interrupteur de l'UI relié (tests agent sur simulateur : GET / SET + persistance, mode intégré, refus sans capacité ; test UI). Non fait : mode logiciel (fonctions de 0x2230 inconnues : valeur seulement gardée), aucun appareil ici ne l'a (G502 : non) |
| F-HOM-05 | Carrousel horizontal (ancien) | T | appareil sélectionné gardé dans la configuration (`carouselItemSelected_home`) et restauré au démarrage, indexé sur les cartes affichées (sous-appareils masqués) ; défilement, position et mise en avant testés (home.rs) |
| F-HOM-09 | Pilote bloqué / bloqueurs | P | fait sous F-HOM-14 : carte BLOCKED + aide, `GET /devices/<id>/blockers` ; tests `blocked_devices_are_listed_with_their_blocker`, `blocked_devices_explain_why`. Non fait : `/devices/<id>/blocker/resolve`, résolution assistée |
| F-HOM-12 | Image d'appareil préférée | P | sélecteur de vignettes à ressort dans les réglages de l'appareil (variantes `splash.colorSelection` ou ressources `device_image*`), choix écrit comme G HUB dans `SET /devices/<id>/persistent_data {preferredImage:{imageKey, thumbKey}}` et relu ; accueil et page appareil suivent le choix ; vignettes décodées seulement sélecteur ouvert (tests UI). Non fait : pas vu à l'écran ; seules les images G502 et StreamCam sont disponibles ici |
| F-HOM-13 | Tuile de recommandation | hors périmètre | tuile alimentée par un service web Logitech ; le réglage `deviceRecommendation` est seulement gardé |
| F-INT-03 | Applet Discord | hors périmètre | jeton Discord via l'AWS de Logitech (features.md §28) |
| F-INT-04 | Overwolf | hors périmètre | Overwolf (features.md §28) |
| F-INT-06 | Logi Plugin Service (LPS) | hors périmètre | LPS, service Logitech (features.md §28) |
| F-ONG-03 | Opt-in e-mail | hors périmètre | rattachée au compte Logitech (features.md §28) |
| F-PRO-06 | Jaquettes de jeux | P | affiches officielles lues dans le dépôt de G HUB installé (`depot.rs`, `official_art.rs`), sinon affiche générée ; depot.rs `poster_slugs`. Non fait : affiches servies par l'agent (rien sans G HUB installé), test du chargement |
| F-NOT-09 | OSD (affichage à l'écran) | P | OSD natif de l'agent pour le DPI (changement par bouton) et la batterie faible / critique (voir F-DPI-10) ; Windows GDI layered, Linux notification éphémère, macOS rien. Non fait : entrée / sortie audio, DFU, cycle d'EQ ; affichage pas encore vu |
| F-PRO-17 | Glisser un profil | T | comme G HUB (`duplicateProfile`) : glisser un profil sur une application l'y copie (`SET /profile` sans id, `activeForApplication: false`) ; glisser-déposer GPUI avec cible à ressort et notification (UI `drag_tests` : 3 tests ; agent `profiles` : 5 tests) |
| F-PRO-19 | Profils de configuration par appareil | P | routes `/configuration_profile/<id>/{info,active_profile,profile_names}` au format G HUB (`{activeProfile, hasSwControl, maxNameLength, profiles, profilesCount}`, `{value}`, `{profiles:[{index,name}]}`) ; `NO_SUCH_PATH` sans la capacité, comme G HUB sur souris et clavier (3 tests). Non fait : aucun appareil ici ne l'a (volants, bases) |
| F-DEV-08 | Notice « appareil non interactif » | P | ouvrir un appareil sans panneau (récepteur seul, appareil inconnu) affiche la notice G HUB au lieu d'une page vide, case « ne plus afficher » gardée dans `nonInteractivePrompted` (test UI). Non fait : condition exacte de G HUB déduite du renderer, pas observée ; pas vue à l'écran |
| F-HOM-11 | Sous-appareils | P | `/devices/subdevices/list` → `subdevicesInfo {id, type, parentId}` pour un récepteur et ses appareils (tests/devices.rs `receiver_lists_its_subdevices`, `SimReceiver`) ; comme G HUB, les sous-appareils ne sont pas montrés à part sur l'accueil. Non fait : forme des entrées déduite du renderer (pas de capture), vrai récepteur |
| F-SET-05 | Revoir le tutoriel | T | « Regarder de nouveau le didacticiel » remet les coach marks et relance l'onboarding (test UI) |
| F-ONG-07 | Animations de transition d'onboarding | P | titre puis texte qui apparaissent décalés (ressort, `Presence`), coupés si les animations sont désactivées. Non fait : pas vu à l'écran |
| F-UPD-07 | Réparer / réinitialiser la configuration | P | `GET /updates/repair_configuration` : vérifie la base d'Open G HUB (`integrity_check`), purge les affectations orphelines, recrée les profils manquants ; `SET /updates/reset` : copie datée de la base puis valeurs par défaut ; carte « Réparation » dans Réglages avec confirmation ; jamais la base de G HUB (4 tests unitaires + 3 d'intégration). Non fait : sans effet sur une base corrompue (restaurée au démarrage), pas lancé sur la vraie installation |
| F-UPD-08 | Mode débogage | P | Maj+clic sur la version (À propos) ouvre un bloc de diagnostic : version, chemins de la base et des journaux, niveau de journal, appareils, mémoire de l'UI (`GET /agent/diagnostics`), sans canal ni jeton cloud (4 tests UI). Non fait : pas vu à l'écran |
| F-MAC-12 | Couleur de macro | P | `macro.color {hex}` comme G HUB (absent sans couleur, rétrocompatible) ; 8 pastilles + « aucune » dans l'éditeur, pastille dans la liste des macros (tests modèle et UI). Non fait : G HUB propose un sélecteur libre (palette fixe ici) ; pas vu à l'écran |
| F-ASG-24 | Couleur par catégorie de commandes | P | couleurs `[{tag, hex}]` lues dans `metadata.commandMetadata.categoryColors` de l'effet COMMAND, sinon `application.categoryColors` ; commandes groupées par catégorie, couleurs modifiables, `SET /application/category_color` persistée (test agent). Non fait : écriture dans l'effet COMMAND ; route supposée (`HYPOTHESIS`) ; pas vu à l'écran |
