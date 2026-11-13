# Différences connues avec G HUB

Liste des écarts **assumés** entre Open G HUB et Logitech G HUB 2025.3. Chaque entrée a un
identifiant stable `D-NNN`, référencé par `tests/corpus/expectations.toml` (champ `difference`).
La suite de conformance (`docs/conformance.md`) accepte ces écarts, et seulement eux. Toute autre
différence de réponse est une erreur à corriger dans l'agent.

Une entrée n'est ajoutée que si l'écart découle d'une décision de conception documentée
(`docs/investigation.md` §8, `docs/features.md` §28, `docs/architecture.md`). Elle n'est jamais
ajoutée parce qu'une route n'est « pas encore faite ».

## D-001 Pas de compte Logitech

- **G HUB** : `GET /accounts/get_account` répond `SUCCESS accounts.LogiAccount` ; abonnements à
  `/accounts/account_update` et `/accounts/user_info_refreshed`.
- **Open G HUB** : aucun compte ni SSO (profil local uniquement). Les routes `/accounts/*`
  n'existent pas (`NO_SUCH_PATH`).
- **Raison** : `docs/features.md` §28 (compte et SSO : aucune alternative).
- **Cas** : `get__accounts__*`, `(un)subscribe__accounts__*`.

## D-002 Pas de communauté cloud

- **G HUB** : `/community/*` interroge le service « lumen » (`ghub.logitech.io`).
- **Open G HUB** : pas de communauté en ligne ; le partage passe par l'export et l'import de fichiers.
- **Raison** : `docs/features.md` §28.
- **Cas** : `get__community__*`, `(un)subscribe__community__*`.

## D-003 Pas de pipeline de mises à jour G HUB

- **G HUB** : `/updates/channel`, `/updates/pipeline/info` et `/updates/periodic_check` décrivent le
  canal, le dépôt et la vérification périodique (`updates.ghub.logitechg.com`).
- **Open G HUB** : les mises à jour viennent des releases du projet. Seul `/updates/status`
  est servi, avec le schéma de G HUB.
- **Raison** : `docs/architecture.md` (pas de mise à jour en ligne imposée), `docs/features.md` §28.
- **Cas** : `get__updates__channel`, `get__updates__pipeline__info`,
  `get__updates__periodic_check` et leurs (dés)abonnements.

## D-004 Pas de mise à jour firmware (DFU)

- **G HUB** : `/dfu/info` (`INVALID_ARG` sans payload, `dfu.Info.Map` avec `includeReleaseNotes`).
- **Open G HUB** : hors périmètre ; renvoi vers l'outil officiel, aucun binaire Logitech redistribué.
- **Raison** : `docs/features.md` §28 (Firmware).
- **Cas** : `get__dfu__*`, `(un)subscribe__dfu__*`.

## D-005 Pas de télémétrie ni de rapport de plantage

- **G HUB** : `/crash_reporting/status` (Sentry), `/scarif/status` (analytique d'usage).
- **Open G HUB** : aucune télémétrie ; journaux locaux uniquement.
- **Raison** : `docs/investigation.md` §8, `docs/features.md` §28.
- **Cas** : `get__crash_reporting__*`, `get__scarif__*` et leurs (dés)abonnements.

## D-006 Pas de recommandations d'appareils

- **G HUB** : `GET /recommendation_timestamp` (`util.Time`), lié à `device-recommendation.logitech.com`.
- **Open G HUB** : fonctionnalité supprimée.
- **Raison** : `docs/features.md` §28.
- **Cas** : `get__recommendation_timestamp`.

## D-007 Pas d'applets cloud ni d'Overwolf

- **G HUB** : `/api/v1/integrations*` (applets OBS, Discord…, plugins LPS) et `/overwolf/extensions`.
- **Open G HUB** : supprimés au départ. Des intégrations locales sont envisageables plus tard
  (obs-websocket, par exemple).
- **Raison** : `docs/features.md` §28 (applets cloud).
- **Cas** : `get__api__v1__*`, `get__overwolf__*` et leurs (dés)abonnements.

## D-008 Palettes d'éclairage originales

- **G HUB** : `/lighting/palette/{gsignature,mono,pastel,vibrant}` renvoient les couleurs de Logitech.
- **Open G HUB** : mêmes messages (`lighting_support.Color.Palette`), même schéma, **couleurs
  originales**. Seules les différences de valeur (niveau `value`) sont acceptées. Un écart de
  schéma reste une erreur : par exemple `mono` doit utiliser des entrées `rgba`, comme G HUB.
- **Raison** : `docs/investigation.md` §8 (contenus Logitech remplacés par des ressources originales).
- **Cas** : `get__lighting__palette__{gsignature,mono,pastel,vibrant}`.

## D-009 StreamCam : pas encore de prise en charge des webcams

- **G HUB** : la StreamCam (`dev00000001`) expose `/uvc/%(id)s/{deep,global}/settings` et
  `/devices/resources` avec un payload propre aux caméras.
- **Open G HUB** : la prise en charge UVC n'existe pas encore. Les cas qui visent la StreamCam sont
  **ignorés** (`skip`) quand on teste notre agent ; en mode `diff`, ils restent comparés.
  L'entrée sera retirée quand les webcams seront prises en charge.
- **Cas** : `*dev00000001*`, `get__devices__resources@streamcam`,
  `get__notifications__devices__config@streamcam`.
