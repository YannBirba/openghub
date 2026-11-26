Open G HUB pour Windows
=======================

Contenu du dossier
------------------
- ogh-ui.exe     : l'interface (la fenêtre que tu ouvres).
- ogh-agent.exe  : le service qui parle à la souris. L'interface le lance
                   toute seule, à côté d'elle, si besoin.
- locales\       : les traductions (le français et l'anglais suffisent).
- install-windows.ps1 : installe l'application pour ton utilisateur.

Les shaders DirectX de l'interface sont embarqués dans ogh-ui.exe et
compilés au lancement par d3dcompiler_47.dll (fourni avec Windows 10 et 11).
Le paquet produit depuis WSL (scripts/package-windows.sh) fonctionne donc
sur n'importe quel Windows, sans SDK ni Rust installés.

Journal
-------
L'interface écrit son journal dans %LOCALAPPDATA%\OpenGHUB\ogh-ui.log,
même sans console. Envoie ce fichier en cas de problème.

Installation
------------
Lance OpenGHUB-setup.exe (un seul fichier, aucun droit administrateur) :
- l'application est copiée dans %LOCALAPPDATA%\Programs\OpenGHUB ;
- un raccourci "Open G HUB" apparaît dans le menu Démarrer ;
- elle figure dans Paramètres > Applications > Applications installées,
  d'où on la désinstalle ;
- Open G HUB démarre à la fin.
Une nouvelle version s'installe par-dessus (l'ancienne est arrêtée puis
remplacée). Installation silencieuse : OpenGHUB-setup.exe /S.

La désinstallation retire le programme, le raccourci, l'entrée et le
démarrage avec Windows. Les réglages restent dans %LOCALAPPDATA%\OpenGHUB ;
ceux de G HUB ne sont jamais touchés.

Sans installeur (archive zip)
-----------------------------
1. Dézippe l'archive où tu veux.
2. Ouvre PowerShell dans ce dossier et lance :

       powershell -ExecutionPolicy Bypass -File install-windows.ps1

   L'application est copiée dans %LOCALAPPDATA%\Programs\OpenGHUB et un
   raccourci "Open G HUB" apparaît dans le menu Démarrer. Aucun droit
   administrateur n'est nécessaire.

Désinstallation
---------------
       powershell -ExecutionPolicy Bypass -File install-windows.ps1 -Uninstall

Premier lancement
-----------------
- Sans souris branchée, l'écran d'accueil affiche "Connectez votre matériel".
  Pour voir l'interface avec une G502 simulée, lance-la avec la variable
  OGH_DEMO=1 (par exemple dans PowerShell : $env:OGH_DEMO=1; .\ogh-ui.exe).
- Au premier lancement avec une vraie souris, l'agent peut importer tes
  réglages G HUB (fichier %LOCALAPPDATA%\LGHUB\settings.db). G HUB n'est
  jamais modifié par cette importation.
- G HUB et Open G HUB peuvent tourner en même temps, mais pas piloter la
  souris en même temps : ferme G HUB pour tester les écritures.

Limites connues
---------------
- Les écritures sur la vraie souris ne sont pas encore validées.
- Webcams : détection et réglages image (UVC) sous Windows seulement ; scripts Lua non implémentés.
- Les traductions autres que l'anglais et le français ne sont pas relues.
