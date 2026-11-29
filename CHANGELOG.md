# Notes de version d'Open G HUB

## 0.3.3

- macOS Intel, en préversion : paquet d'installation dans ~/Applications/OpenGHUB.
- macOS Intel : mises à jour depuis l'application, comme sur Apple silicon.
- Chaque fichier de la version porte une attestation de provenance GitHub, vérifiable avec `gh attestation verify`.
- Page de téléchargement : lien direct vers la version macOS Intel.
- L'application est lancée et vérifiée à chaque modification sur Mac Apple silicon et Intel, en plus de Windows et Linux.

## 0.3.2

- macOS (Apple silicon), en préversion : paquet d'installation dans ~/Applications/OpenGHUB, sans droits administrateur.
- macOS : profil changé automatiquement selon l'application au premier plan.
- macOS : démarrage avec la session, et icône dans la barre de menus.
- macOS : mises à jour depuis l'application, comme sous Windows et Linux.
- Scripts Lua : un script en boucle infinie reste toujours interruptible au changement de profil.

## 0.3.1

- Linux : prise en charge complète sous KDE Plasma, GNOME et Sway (Wayland), avec installation pour l'utilisateur et règle udev pour l'accès aux périphériques.
- Profils par jeu : jeux Heroic et Lutris détectés, recherche des jeux au démarrage, jeux Wine et Proton reconnus au premier plan.
- Commandes de jeu sans G HUB : les touches enregistrées par le jeu (moteurs Source 2, Source et Unreal) deviennent des commandes affectables.
- Mises à jour de l'application depuis les Réglages : vérification quotidienne, téléchargement automatique, contrôle d'intégrité SHA-256, canal stable ou bêta.
- Visites guidées des interrupteurs analogiques et de la personnalisation complète du clavier.
- Webcam : couleur du modèle détectée automatiquement, micro désactivé par le système signalé sous l'aperçu.
- Macros : le premier appui n'est plus perdu, et aucune touche ne peut rester enfoncée après un échec d'envoi.
- Affiches des jeux téléchargées depuis Steam lorsqu'elles manquent.

## 0.2.0

- Effets d'éclairage RIPPLE, KITT et DECOMPOSITION, et aperçu animé identique à ce que fait la souris.
- Économie d'énergie de l'éclairage : atténuation après inactivité, puis extinction.
- Effet de démarrage et d'arrêt, et alerte de batterie faible par l'éclairage.
- DPI avancé (X et Y séparés, distance de décollement) et taux de rapport sans fil, selon l'appareil.
- Webcam : champ de vision, orientation, mode diffusion, micro mono ou stéréo.
- Claviers : inversion Fn, mode jeu et touches désactivables.
- Commandes des jeux assignables depuis l'onglet Commandes, et étape « effet d'éclairage » dans les macros.
- Liens `openghub://` vers un appareil ou les réglages, présentation d'un nouvel appareil.
- Notes de version affichées une fois après une mise à jour.
- Agent plus sobre au repos : plus de vérification périodique inutile de l'inactivité.

## 0.1.0

- Réparer ou réinitialiser la configuration depuis les Réglages, avec une copie de sécurité avant la remise à zéro.
- Bloc de débogage dans « À propos » (Maj + clic sur la version) : versions, chemins et journaux.
- Effets d'éclairage animés par l'agent (vague de couleurs…) et effets enregistrés réutilisables.
- Glisser un profil sur une autre application pour le copier.
- Affichage à l'écran (OSD) du nouveau DPI et de la batterie faible.
- Interrupteur LIGHTSYNC et luminosité globale de l'éclairage.
- Verrou des affectations partagées entre tous les profils.
- Cycle de la sortie et de l'entrée audio par défaut depuis un bouton.
- Accessibilité : les boutons à icône ont un nom lisible par les lecteurs d'écran.
- Alignement des mouvements de la souris (angle snapping).
