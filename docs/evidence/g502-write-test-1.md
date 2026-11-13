# Test matériel n°1 — écritures sur la G502 HERO réelle (2026-11-14, sans interaction physique)

Contexte : utilisateur absent (aucun bouton pressé). G HUB arrêté (`lghub_agent.exe`, `lghub_system_tray.exe`),
service de mise à jour laissé actif. Binaires : `spy.exe` et `ogh-agent.exe` (build x86_64-pc-windows-gnu).

| Étape | Commande | Résultat |
|---|---|---|
| 1. Lecture 0x8110 avec G HUB arrêté | `spy.exe` | 11 boutons ; **mapping `[1,2,3,4,5,0,0,0,0,0,0]`** laissé par G HUB ; mode Host |
| 2. Agent Open G HUB sur la vraie souris | `ogh-agent.exe --memory` | `device attached id=dev00000000 name=G502 HERO` ; `diverted=[5,6,7,8,9,10] spy=true` |
| 3. Mapping pendant notre agent | `spy.exe` | `[1,2,3,4,5,0,0,0,0,0,0]`, **identique à G HUB** |
| 4. API WebSocket 9110 | GET `/devices/list` | `dev00000000 g502_hero ACTIVE USB` |
| | GET `/mouse/dev00000000/info` | DPI 100–25600 pas 50, défaut 1000, report rates 1000/500/250/125 |
| | GET `/mouse/dev00000000/dpi` | 2400 (profil par défaut appliqué au démarrage, base vierge `--memory`) |
| | SET `/mouse/dev00000000/dpi {"value":1600}` puis GET | **1600 relu sur l'appareil** |
| | GET `/lighting/dev00000000/state` | blanc sur les 2 zones (carte par défaut appliquée) |
| | GET `/onboard_profiles/.../onboard_mode` | `onboardMode: false` |
| 5. Arrêt brutal de l'agent + relance G HUB | `taskkill /F`, `lghub_system_tray.exe --minimized` | G HUB redémarre l'agent ; mapping `[1..5,0×6]` ; DPI 800 et LED `#2D7D99` rétablis |

## Conclusions
- **Confirmé** : G HUB détourne lui aussi G6–G11 via 0x8110 en mode hôte (code 0) et garde G1–G5 natifs ; le code natif d'un bouton n vaut n+1. Notre plan de mapping est identique.
- **Confirmé** : écriture DPI en mode hôte (0x2201) et application d'un profil au démarrage.
- **À tester avec l'utilisateur** : ordre réel des bits du spy (appuis physiques), exécution des macros/touches,
  DPI Shift maintenu, couche G-Shift, icône de zone de notification, restauration à l'arrêt propre (Quit).
- **Constat** : avec une base vierge, l'agent applique son profil par défaut (DPI 2400, blanc) et écrase l'état
  de la souris → au premier lancement, importer automatiquement le `settings.db` de G HUB s'il existe.
