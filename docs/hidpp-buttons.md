# Boutons en mode hôte — 0x8110 MouseButtonSpy (G502 HERO)

Comment Open G HUB capte les appuis des boutons de la souris en **mode hôte** et exécute les
assignations du profil actif (touches, macros, DPI, cycle de profils, G-Shift). Rédigé uniquement
à partir de sources publiques (citées) ; aucun code Logitech ni code GPL n'a été copié — seuls des
faits de protocole sont repris, réimplémentés dans `crates/ogh-hid/src/features/button_spy.rs`.

## 1. Contexte matériel **[V]**
La G502 HERO (046d:c08b, firmware U1 27.03.B0010) expose `0x8100 OnboardProfiles` (index 12) et
`0x8110 MouseButtonSpy` (index 13), **pas** `0x1B04 ReprogControlsV4` : la « diversion » de
contrôles façon Solaar/MX n'existe pas sur cette souris (`docs/evidence/g502-probe.md`).
Mémoire embarquée : 11 boutons par profil, dans l'ordre
`gauche, droite, milieu, G4 précédent, G5 suivant, G6 DPI shift, G7 DPI−, G8 DPI+, G9 cycle de
profil, inclinaison droite, inclinaison gauche` (profils 4–5 du probe : `ShiftDpi, PreviousDpi,
NextDpi, CycleProfile, TiltRight, TiltLeft` aux index 5–10). Les emplacements G HUB du modèle
(`g502hero_g1_m1` … `g502hero_g11_m1`) ont pour cartes par défaut, dans le même ordre : clics 1–5,
`DPI_SHIFT`, `DPI_DOWN`, `DPI_UP`, `PROFILE_CYCLE`, `WHEEL_RIGHT`, `WHEEL_LEFT`.

## 2. La feature 0x8110

### Faits vérifiés dans les sources publiques **[S]**
| fn | nom | paramètres → réponse |
|----|-----|----------------------|
| 0 | `getMouseButtonCount` | → `count` (u8) |
| 1 | `startMouseButtonSpy` | — |
| 2 | `stopMouseButtonSpy` | — |
| 3 | `getMouseButtonMapping` | → un code par bouton |
| 4 | `setMouseButtonMapping` | un code par bouton (16 octets) |
| ev 0 | `mouseButtonEvent` | état de 16 boutons, `u16` gros-boutiste |

- L'événement rapporte les boutons **physiques**, indépendamment du remappage et du profil.
- Code de mappage : `1..16` = bouton HID émis, `0` = bouton désactivé dans le rapport HID souris
  standard ; l'espion continue de le signaler.
- Le mappage ne s'applique **qu'en mode hôte** (`0x8100 setOnboardMode(host)`) ; avec un profil
  embarqué actif il est ignoré.
- Le mappage est **volatil** : il revient à l'identité quand la souris est réinitialisée /
  rebranchée.

Sources : C. Vuchener, *hidpp* — `src/libhidpp/hidpp20/IMouseButtonSpy.h` (description de la
feature, numéros de fonctions, lecture gros-boutiste de l'événement)
<https://github.com/cvuchener/hidpp> ; README de *invisible-ptt*
<https://github.com/marhag87/invisible-ptt> (code 0 = bouton masqué au système, l'espion le
rapporte toujours ; mode hôte requis ; mappage perdu au sommeil / à l'extinction) ; OpenLogi
PR #1350 <https://github.com/AprilNEA/OpenLogi/pull/1350> et PR #2179
<https://github.com/AprilNEA/OpenLogi/pull/2179> (essais matériels sur G502 X, G502 X Plus,
G502 Lightspeed, G903).

### Faits rapportés par des essais tiers sur matériel voisin **[T]**
- G502 Lightspeed (407f) : bit 3 = G4, 4 = G5, 5 = G6 DPI shift, 6 = G7 DPI−, 7 = G8 DPI+,
  8 = G9 cycle de profil, 9/10 = inclinaison droite/gauche ; mappage lu `01 … 0b` (11 boutons).
  C'est exactement l'ordre des boutons du profil embarqué de la G502 HERO.
- G502 X / X Plus : ordre différent (bit 4 = DPI shift, 5 = suivant…) → la table bit→bouton
  dépend du modèle.
- Exemple d'un outil : `0x0020` = « slot 5 (G6) » → bit *n* = valeur `1 << n`.
- Un bouton DPI remappé à 0 ne change plus le DPI ; en mode hôte, un bouton DPI laissé à son code
  d'origine se comporte de façon incohérente (pas d'un seul cran de capteur) : le logiciel hôte
  doit gérer lui-même les niveaux DPI du profil (le firmware ne les connaît pas en mode hôte).
- En mode hôte, le cycle de profils embarqués n'existe plus.

### Hypothèses d'Open G HUB **[H]** (à confirmer sur la G502 HERO réelle)
- H1 : sur la G502 HERO, le bit *n* de l'événement = le bouton d'index *n* du profil embarqué =
  l'emplacement `g<n+1>` (déduit de la G502 Lightspeed, même famille).
- H2 : le code de mappage natif du bouton *n* est `n + 1` (mappage identité observé sur
  d'autres modèles) ; un bouton dont la carte effective est « clic *n + 1* » sur les deux couches
  G-Shift garde ce code et reste géré par le système.
- H3 : `startMouseButtonSpy` n'émet pas l'état courant ; l'agent part d'un masque vide.
- H4 : la réponse à `stopMouseButtonSpy` est reçue par toutes les poignées ouvertes sur la
  collection HID++ (vrai pour hidraw, hid.dll et IOHIDDevice en général) : elle réveille le fil
  d'écoute qui se termine alors (sinon il se termine au plus tard après 60 s).
- H5 : `DPI_UP` / `DPI_DOWN` s'arrêtent aux extrémités, `DPI_CYCLE` boucle ; `PROFILE_CYCLE` et
  `CYCLE_GHUB_PROFILE` passent au profil suivant de l'application du profil actif ;
  `G_SHIFT` est actif tant que le bouton est maintenu.
- H6 : G HUB fait de même (mode hôte + mappage + espion) ; non observé directement.

## 3. Implémentation

### ogh-hid
- `features::button_spy` : API typée (fonctions 0–4), `ButtonMask`, `ButtonMapping`,
  `parse_event` / `event_report`.
- `Transport::open_listener` : seconde poignée en lecture sur le même appareil (hidraw : seconde
  ouverture de `/dev/hidrawN` ; Windows/macOS : seconde ouverture hidapi). Le noyau / hid.dll
  copient chaque rapport d'entrée vers chaque poignée.
- `NotificationListener` (`notify.rs`) : bloque dans l'OS (`poll`, lecture overlapped, file
  IOKit) jusqu'à l'arrivée d'un rapport — **aucun polling** ; renvoie `Notification::Buttons` ou
  `Notification::Other`. Le chemin requête/réponse du `Channel` ignore déjà ces notifications.
- Simulateur : 0x8110 complet (compte, start/stop, mappage), `SimHandle::press_button` /
  `release_button` / `set_buttons` émettent l'événement si l'espion tourne, `native_buttons()`
  donne les boutons HID que verrait l'OS (mappage appliqué en mode hôte), écouteurs multiples,
  « débranchement » à la fermeture de la poignée principale.
- Exemple `spy` : test manuel (§5).

### ogh-agent (`buttons.rs`)
1. Après chaque application de profil (`apply_to` : rattachement, changement de profil actif,
   d'assignation, de carte…), l'agent calcule le **plan** : pour chaque bouton, carte effective
   (profil → assignation persistante → défaut du modèle → carte intégrée) des couches normale et
   G-Shift pour l'état M courant. Bouton « natif » (code `n + 1`) si la carte est son propre clic
   sur les deux couches ; sinon **dévié** (code 0).
2. S'il y a au moins un bouton dévié : écriture du mappage (si changé), `startMouseButtonSpy`,
   démarrage d'un fil d'écoute `ogh-spy-<id>` (128 Kio de pile) bloqué sur la seconde poignée.
   Sinon : mappage identité restauré puis `stopMouseButtonSpy`. Idem au passage en mode embarqué
   (diffusion `/onboard_profiles/<id>/onboard_mode`) et à l'arrêt de l'agent.
3. Chaque événement → tâche tokio : diff avec l'état précédent, résolution de l'emplacement
   (`<prefix>_g<N>_m<M>` ou `_shifted` si G-Shift est maintenu et que la carte n'est pas
   `G_SHIFT_DEFAULT`), exécution :
   - touches, boutons et molette souris, médias, séquences → `MacroPlayer` sur un fil `ogh-input`
     créé au premier appui (l'injecteur OS n'est ouvert qu'à ce moment) ; relâchement transmis ;
   - `DPI_UP/DOWN/CYCLE/DEFAULT/SHIFT/GO_TO_SHIFT` → `setSensorDpi` sur les niveaux de la carte
     `MOUSE_SETTINGS` active (shift : valeur `shiftDpi` tant que maintenu) + diffusion
     `/mouse/<id>/dpi` ;
   - `PROFILE_CYCLE`, `CYCLE_GHUB_PROFILE` → profil suivant ; `G_SHIFT` → couche décalée tant que
     maintenu ; carte « aucune action » → bouton désactivé ; audio / éclairage → ignorés (journal).
4. Retour visuel : `GET` / `SUBSCRIBE /input_tracker/events` (extension Open G HUB,
   `input_tracker.ButtonEvent`) : `deviceId, slotId, cardId, pressed, gShift, handling`.
5. `--no-button-remap` (ou `AgentConfig::remap_buttons = false`) laisse tous les boutons au
   firmware.

Coût au repos : rien quand aucun bouton n'est dévié ; sinon un fil bloqué dans le noyau (réveil
de sécurité toutes les 60 s ≈ 0,017/s) et aucune autre activité.

Risque connu : si l'agent est tué (pas d'arrêt propre), les boutons déviés restent muets jusqu'au
débranchement de la souris (mappage volatil) ou au redémarrage de l'agent.

## 4. Tests automatisés (simulateur)
`cargo test -p ogh-hid --test button_spy` et `cargo test -p ogh-agent --test buttons` :
mappage par défaut (G6–G11 déviés), touche assignée (RecordingSynth reçoit A↓/A↑, pas de clic
natif), DPI shift maintenu (2400 → 1200 → 2400), DPI+/DPI−, couche G-Shift, inclinaison →
molette horizontale, « aucune action », cycle de profils, passage en mode embarqué, désactivation,
diffusion des événements, restauration à l'arrêt.

## 5. Procédure de test matériel (manuelle, Windows) **— écrit dans la souris (RAM uniquement)**
Prérequis : G HUB **quitté** (icône de la zone de notification → Quitter, et vérifier dans le
gestionnaire des tâches qu'aucun `lghub*.exe` ne tourne), sinon il réécrit mappage et mode.
Binaires : `cargo build --release --target x86_64-pc-windows-gnu -p ogh-hid --example spy` et
`cargo build --release --target x86_64-pc-windows-gnu -p ogh-agent` (sortie dans
`target/core/x86_64-pc-windows-gnu/release/`).

1. **Lecture seule** : `spy.exe` → attendu `11 buttons`, `mapping [1..11]`, `onboard mode
   Some(Host)` ou `Onboard`. Noter les valeurs.
2. **Espion seul** (aucun mappage) : `spy.exe --listen 30`, appuyer successivement sur chaque
   bouton. Vérifier H1 : gauche = bit 0, droite = 1, milieu = 2, G4 = 3, G5 = 4, G6 = 5, G7 = 6,
   G8 = 7, G9 = 8, inclinaison droite = 9, gauche = 10. Noter tout écart (et si un événement
   arrive dès le démarrage, H3 est fausse).
3. **Déviation** : `spy.exe --divert 3,5 30` → G4 ne doit plus faire « précédent » dans le
   navigateur, G6 ne doit plus changer le DPI, mais les deux apparaissent dans les événements.
   À la fin, l'outil restaure mappage et mode : vérifier que G4 refait « précédent ».
   En cas de plantage : débrancher / rebrancher la souris.
4. **Agent** : `ogh-agent.exe --memory` (OGH_LOG=debug pour le détail). Journal attendu :
   `button mapping … diverted=[5, 6, 7, 8, 9, 10] spy=true`. Vérifier : G7/G8 changent le DPI
   (niveaux 1200/2400/3200/6400 du profil par défaut), G6 maintenu = 1200 DPI puis retour,
   inclinaisons = défilement horizontal, G9 sans effet visible tant qu'il n'y a qu'un profil.
5. **Assignation** : avec l'UI (`ogh-ui`) ou un client WebSocket, assigner une touche (ex. carte
   `0f82f693-5b78-4cf5-867e-010400000000` = « A ») à `g502hero_g4_m1` : G4 tape « a » dans un
   éditeur, plus de « précédent ». Remettre la valeur par défaut : G4 refait « précédent ».
6. **Mode embarqué** : basculer le mode embarqué dans l'UI → journal `spy=false`, les boutons
   reprennent le comportement des profils embarqués.
7. **Arrêt** : Ctrl-C sur l'agent → mappage identité et espion arrêté (G6–G11 retrouvent le
   comportement firmware). Relancer G HUB ensuite si on le souhaite.

Consigner les résultats (et toute correction de H1–H4) dans `docs/evidence/`.
