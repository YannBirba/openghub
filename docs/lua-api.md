# API de scripts Lua d'Open G HUB

Open G HUB exécute les scripts Lua des profils avec l'API « G-series » de
Logitech G HUB (Lua 5.4). Le script du profil actif tourne seul ; un nouvel
enregistrement, un changement de profil ou l'arrêt de l'agent interrompt le
code en cours.

## Point d'entrée

```lua
function OnEvent(event, arg, family)
    OutputLogMessage("event = %s, arg = %s\n", event, arg)
end
```

Événements :

| Événement | `arg` |
|---|---|
| `PROFILE_ACTIVATED` | 0 |
| `PROFILE_DEACTIVATED` | 0 (environ 1 s pour finir) |
| `MOUSE_BUTTON_PRESSED` | numéro du bouton (1 = gauche, seulement après `EnablePrimaryMouseButtonEvents(true)`) |
| `MOUSE_BUTTON_RELEASED` | numéro du bouton |

`family` vaut `"mouse"`.

## Fonctions prises en charge

| Fonction | Effet |
|---|---|
| `OutputLogMessage(fmt, ...)` | écrit dans la console de l'éditeur (`string.format`) |
| `OutputDebugMessage(fmt, ...)` | idem |
| `ClearLog()` | vide la console |
| `Sleep(ms)` | attend `ms` millisecondes (interruptible) |
| `GetRunningTime()` | millisecondes depuis le chargement du script |
| `GetDate([format[, time]])` | comme `os.date` |
| `PressKey(k, ...)`, `ReleaseKey(k, ...)`, `PressAndReleaseKey(k, ...)` | touches par nom G HUB (`"a"`, `"lctrl"`, `"f5"`, `"spacebar"`…) ou scancode |
| `PressMouseButton(n)`, `ReleaseMouseButton(n)`, `PressAndReleaseMouseButton(n)` | 1 gauche, 2 milieu, 3 droit, 4 précédent, 5 suivant |
| `IsMouseButtonPressed(n)` | état d'un bouton de la souris |
| `MoveMouseRelative(dx, dy)` | déplace le pointeur |
| `MoveMouseWheel(clics)` | molette verticale |
| `EnablePrimaryMouseButtonEvents(bool)` | événements du clic gauche |
| `GetMKeyState()`, `SetMKeyState(n)` | banque mémoire (toujours 1 sur une souris) |
| `PlayMacro(nom)`, `PressMacro(nom)`, `ReleaseMacro(nom)`, `AbortMacro()` | macro du jeu du profil actif (sinon une macro de même nom ailleurs) jouée par son nom ; tenue entre `PressMacro` et `ReleaseMacro` ; `AbortMacro` arrête tout |
| `MoveMouseTo(x, y)`, `MoveMouseToVirtual(x, y)` | pointeur placé en absolu, 0–65535 sur chaque axe (écran principal / tout le bureau ; Linux : tout le bureau, via un pointeur virtuel absolu ; macOS : écran principal) |
| `GetMouseSpeed()`, `SetMouseSpeed(n)`, `IncrementMouseSpeed(n)`, `DecrementMouseSpeed(n)` | vitesse du pointeur du système, 1–20, pour la session seulement (Windows ; ailleurs 10 et journalisé) |
| `SetMouseDPITableIndex(n)`, `SetMouseDPITable({dpi…}, n)` | niveau DPI n (à partir de 1) des souris ; la table remplace les niveaux jusqu'à la prochaine application du profil |
| `IsModifierPressed(nom)` | `lalt`, `ralt`, `alt`, `lshift`, `rshift`, `shift`, `lctrl`, `rctrl`, `ctrl` (Windows ; ailleurs `false`) |
| `IsKeyLockOn(nom)` | `capslock`, `numlock`, `scrolllock` (Windows ; Linux par les voyants du clavier) |
| `GetMousePosition()` | position du pointeur, 0–65535 sur chaque axe (Windows ; ailleurs 0, 0) |

## Présentes mais pas prises en charge

Ces fonctions existent pour que les scripts G HUB se chargent, mais elles
écrivent seulement « … is not supported by Open G HUB » dans la console :
`SetBacklightColor`.

## Bibliothèques

`string`, `table`, `math`, `utf8`, les fonctions de base, et `os.time`,
`os.clock`, `os.date`. Pas d'accès aux fichiers ni aux processus, pas de
`require` ni de `load`.
