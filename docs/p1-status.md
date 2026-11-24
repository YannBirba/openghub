# État des fonctions P1

Suivi des fonctions P1 de `features.md`, dans l'ordre du catalogue.
T = testé (test automatique ou vu à l'écran), P = partiel, N = non fait.

| ID | Fonction | État | Preuve |
|---|---|---|---|
| F-HOM-04 | Vue liste / vue tuiles | T | boutons grille / liste / carrousel dans l'en-tête de l'accueil et dans les paramètres ; valeurs de G HUB `grid` / `list` (+ `carousel` d'Open G HUB) persistées par l'agent (`home_layout`), relues au démarrage ; mock.rs `home_layout_values` ; liste vue en démo (entrée échelonnée, ressort au survol, clic → appareil) et persistance vue sur la vraie installation (liste conservée après relance, puis remise à `grid`) |
| F-HOM-06 | Infobulles de carte | P | connexion (« Connexion : LIGHTSPEED »), batterie en 4 niveaux G HUB (« Niveau de la batterie : Faible (18 %) »), mode mémoire intégrée (badge), profil actif (sous le nom) ; home.rs `battery_words`, `tooltip_texts` ; infobulles vues en démo (ui-shot `-Hover`). Non fait : heures restantes (aucun appareil ne les fournit encore), PowerPlay, volume, état DFU. Seuils 10/30/90 % choisis par Open G HUB (ceux de G HUB ne sont pas connus) |
| F-HOM-07 | Renommer un appareil | T | `SET /devices/<id>/given_name {value}` (forme du renderer G HUB), `GET` → `{value, maxLength}` ; nom gardé par signature d'appareil (réglage `ogh/given_names`), rien n'est écrit dans l'appareil ; `/devices/list` renvoie `givenName` ; tests/devices.rs `devices_can_be_renamed` (espaces retirés, longueur max 32, nom vide = nom du modèle, appareil inconnu) ; crayon au survol + champ en place vus en démo (« G502 HERO x » après Entrée). Longueur max fixe (32) : G HUB la demande à l'appareil |
| F-HOM-10 | Appareils connus | T | agent : liste tenue sous la forme de G HUB (modèle avec extension `streamcam_ext1`, numéro de série HID++ en décimal de l'identifiant hexadécimal : `10000001` → `268435457`), doublons des anciennes versions fusionnés (types.rs `known_devices_use_ghub_ids`) ; vu sur la vraie installation : 4 entrées → les 2 de G HUB ; UI : carte « Appareils déjà vus » de Mon équipement (nom, date de première détection, « Connecté »), agent_sync.rs `known_entries` |
