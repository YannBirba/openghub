# Éclairage logiciel de G HUB (F-LGT-06) — relevés

Sources : renderer de G HUB 2025.3 (`resources/app.asar`, lecture seule),
réglages de G HUB de l'utilisateur (`settings.db`, lecture seule),
`lghub_agent.exe` (chaînes).

## Effets et blocs de paramètres (renderer, table `Pb`)

| Effet | Bloc |
|---|---|
| FIXED | `fixedParams` |
| BREATHING | `breathingParams` |
| CYCLE, COLOR_CYCLE_S | `cycleParams` |
| COLORWAVE, COLORWAVE_S | `colorwaveParams` |
| RIPPLE, RIPPLE_S | `rippleParams` |
| CUSTOM | `customParams` |
| KITT | `kittParams` |
| DECOMPOSITION | `decompositionParams` |
| SIGNATURE_FRAME_ACTIVE / _INACTIVE | `frameDataParams` |
| SIGNATURE_ALGORITHMIC_ACTIVE / _INACTIVE | `dualColorParams` |

Effets « sources » à part : `KEYFRAME`, `STARLIGHT`, `ECHO_PRESS`,
`SCREEN_SAMPLER`, `AUDIO_VISUALIZER` (Windows seulement), `COMMAND`.

Champs lus par le renderer (vue « onboard » des effets) :

* `cycleParams` / `colorwaveParams` : `periodInMs`, `intensity` (affichée
  `round(100 × intensity)` %, donc 0–1), `saturation` (affichée `/255`).
* `breathingParams` : `color`, `periodInMs`, `intensity`.
* `rippleParams` : `color`, `periodInMs`, `saturation`.

## Cartes observées

Les 15 cartes `SYNC_LIGHTING_SETTINGS` des réglages de l'utilisateur
n'utilisent que `FIXED` (`syncLightingSettings.effects[]` :
`{id, zoneType, fixedParams: {color: {hex}}}`).

## Matériel

La G502 HERO n'a que OFF / FIXED / BREATHING / CYCLE en firmware (0x8070,
`docs/evidence/g502-probe.md`). Un effet logiciel (COLORWAVE, KITT,
DECOMPOSITION…) doit donc être calculé par l'agent et envoyé zone par zone
(`setZoneEffect` FIXED, rampe NO) tant qu'il est actif.
