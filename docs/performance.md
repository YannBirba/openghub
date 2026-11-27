# Performance et empreinte — objectifs Open G HUB

Principe : **toutes les fonctionnalités restent actives en arrière-plan** (bascule auto de profils,
macros, éclairage, mémoire, hotplug), mais le coût au repos doit être quasi nul.

## Architecture d'exécution
| Mode | Processus | Contenu |
|---|---|---|
| Fenêtre ouverte | `ogh-ui` (GPUI) + `ogh-agent` | UI GPU, rendu à la demande |
| Fenêtre fermée (fond) | `ogh-agent` seul + icône de zone de notification | aucun contexte GPU, aucune police chargée |

Fermer la fenêtre termine le processus UI. L'agent tourne seul et la relance depuis la zone de notification
prend moins de 300 ms. L'agent est une petite application native (tray), pas un service système.

## Budgets cibles (agent seul, au repos, 1 souris + 1 webcam)
| Indicateur | Cible | Référence G HUB 2025.3 (mesurée) |
|---|---|---|
| RAM (RSS / working set) | ≤ 15 Mo | lghub_agent ≈ 62 Mo + tray ≈ 50 Mo + updater ≈ 15 Mo |
| CPU au repos | ~0 % (aucun réveil périodique > 1/s) | — |
| Réveils/s au repos | ≤ 1 (idéalement 0, tout événementiel) | — |
| Taille binaire agent (release, stripped) | ≤ 8 Mo | 66 Mo |
| Démarrage agent → appareils prêts | ≤ 500 ms | — |
| Latence bascule de profil (focus jeu → appliqué) | ≤ 100 ms | — |
| UI : démarrage à froid → première image | ≤ 400 ms | — |
| UI : frame | 60–120 fps, 0 rendu quand rien ne bouge | — |

## Règles d'implémentation
- **Événementiel, pas de polling** :
  - hotplug : `RegisterDeviceNotification`/`CM_Register_Notification` (Windows), `IOHIDManager` (macOS), netlink uevent (Linux) ;
  - premier plan : `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` (Windows), notifications `NSWorkspace` (macOS), propriété `_NET_ACTIVE_WINDOW` X11 ou polling 1 s en repli sous Wayland ;
  - les timers servent seulement aux effets animés logiciels, et uniquement tant qu'un effet de ce type est actif.
- **Agent** : runtime tokio `current_thread`, pas de pool de threads ; E/S HID sur un seul thread bloquant par appareil, réveillé par lecture ; stockage SQLite en WAL avec écritures groupées (debounce 500 ms) ; release `opt-level=3`, `lto="thin"`, `codegen-units=1`, `panic="abort"`, `strip=true`.
- **UI** : aucune animation infinie quand la fenêtre est masquée ou sans focus (respiration/glow suspendus) ; listes virtualisées (catalogue de jeux : 700 entrées) ; chargement paresseux des 20 langues (une seule chargée) ; images d'appareils en vectoriel.
- **Multi-plateforme** : Windows 10/11, macOS 13+, Linux (X11/Wayland). Chaque backend natif est derrière `cfg(target_os)` avec un repli fonctionnel.

## Mesure
`scripts/bench-idle.sh` : lance l'agent (release) avec une G502 simulée, mesure RSS, CPU et
changements de contexte (= réveils) sur une fenêtre (Linux : `/proc/<pid>/status`). Windows :
`scripts/ui-mem.ps1`, `Get-Process`.

### Mesures (2026-11-27, WSL2, `--sim`, fenêtre de 30 s)
| Indicateur | Mesuré | Cible |
|---|---|---|
| RSS | 11,3 Mo | ≤ 15 Mo |
| CPU | 0,03 % | ~0 % |
| Threads | 5 | — |
| Réveils du thread principal par une minuterie | 0 | ≤ 1/s |

La veille de l'éclairage (F-LGT-14/17) ne scrute plus toutes les 3 s : tant que tout est allumé,
elle attend le prochain seuil possible (entre 3 s et 60 s, le temps d'inactivité venant du système) ;
elle ne revient à 3 s que lorsqu'un appareil est éteint ou atténué, pour le rallumer vite. Les
changements de contexte encore comptés sous WSL2 (≈ 3/s) viennent des événements udev des canaux
Hyper-V reçus par la surveillance du branchement (≈ 4 messages/s), absents d'un vrai poste Linux.
