# État des fonctions P1

Suivi des fonctions P1 de `features.md`, dans l'ordre du catalogue.
T = testé (test automatique ou vu à l'écran), P = partiel, N = non fait.

| ID | Fonction | État | Preuve |
|---|---|---|---|
| F-HOM-04 | Vue liste / vue tuiles | T | boutons grille / liste / carrousel dans l'en-tête de l'accueil et dans les paramètres ; valeurs de G HUB `grid` / `list` (+ `carousel` d'Open G HUB) persistées par l'agent (`home_layout`), relues au démarrage ; mock.rs `home_layout_values` ; liste vue en démo (entrée échelonnée, ressort au survol, clic → appareil) et persistance vue sur la vraie installation (liste conservée après relance, puis remise à `grid`) |
| F-HOM-06 | Infobulles de carte | P | connexion (« Connexion : LIGHTSPEED »), batterie en 4 niveaux G HUB (« Niveau de la batterie : Faible (18 %) »), mode mémoire intégrée (badge), profil actif (sous le nom) ; home.rs `battery_words`, `tooltip_texts` ; infobulles vues en démo (ui-shot `-Hover`). Non fait : heures restantes (aucun appareil ne les fournit encore), PowerPlay, volume, état DFU. Seuils 10/30/90 % choisis par Open G HUB (ceux de G HUB ne sont pas connus) |
