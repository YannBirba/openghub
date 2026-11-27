# Différences connues avec G HUB

Liste des écarts **assumés** entre Open G HUB et Logitech G HUB 2025.3. Chaque entrée a un
identifiant stable `D-NNN`, référencé par `tests/corpus/expectations.toml` (champ `difference`).
La suite de conformance (`docs/conformance.md`) accepte ces écarts, et seulement eux. Toute autre
différence de réponse est une erreur à corriger dans l'agent.

Une entrée n'est ajoutée que si l'écart découle d'une décision de conception documentée
(`docs/investigation.md` §8, `docs/features.md` §28, `docs/architecture.md`). Elle n'est jamais
ajoutée parce qu'une route n'est « pas encore faite ».

## D-004 Pas de mise à jour firmware (DFU)

- **G HUB** : `GET /dfu/info` répond `INVALID_ARG` sans payload et `dfu.Info.Map` avec
  `{includeReleaseNotes}`.
- **Open G HUB** : DFU hors périmètre ; renvoi vers l'outil officiel, aucun binaire Logitech
  redistribué. La route `/dfu/info` n'existe pas. Les (dés)abonnements à `/dfu/*` restent
  silencieux, comme chez G HUB.
- **Raison** : `docs/features.md` §28 (Firmware).
- **Cas** : `get__dfu__*`.

## D-005 Pas d'analytique d'usage (« scarif »)

- **G HUB** : `GET /scarif/status` (partage des données d'usage).
- **Open G HUB** : aucune télémétrie, la route n'existe pas.
- **Raison** : `docs/investigation.md` §8, `docs/features.md` §28.
- **Cas** : `get__scarif__*`.

## D-007 Pas d'applets cloud ni d'Overwolf

- **G HUB** : `GET /api/v1/integrations*` (applets OBS, Discord…, plugins LPS, téléchargés depuis
  ses dépôts) et `GET /overwolf/extensions`.
- **Open G HUB** : pas d'applets Logitech ni d'Overwolf. `GET /api/v1/integrations` répond au
  schéma de G HUB en ne listant que les intégrations locales d'Open G HUB (OBS par obs-websocket,
  éclairage réactif Counter-Strike par game-state, F-INT-01/02/05), qui ne parlent qu'à 127.0.0.1.
  Les instances actives et les états répondent au format G HUB (F-INT-07).
- **Raison** : `docs/features.md` §28 (applets cloud).
- **Cas** : `get__overwolf__*`.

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

## D-010 Aucune chaîne Logitech servie par `/resources/localized_packages`

- **G HUB** : `GET /resources/localized_packages {packages:["core/data/strings/common"]}` renvoie le
  paquet `available: true` avec toute la table de chaînes de l'interface.
- **Open G HUB** : même message, même structure, mais le paquet est `available: false` et sa table
  `strings` est vide. Les textes d'Open G HUB sont originaux et vivent dans l'UI. Seules les
  différences de valeur sont acceptées : `strings` est comparé comme une table clé → chaîne.
- **Raison** : `docs/investigation.md` §8 (textes Logitech remplacés).
- **Cas** : `get__resources__localized_packages@common`.

## D-011 Pas d'images d'appareils Logitech dans `/devices/resources`

- **G HUB** : `GET /devices/resources {deviceModel,id,deviceType}` liste les images de l'appareil
  (`device_image`…, servies sur `127.0.0.1:9180` depuis les dépôts).
- **Open G HUB** : même message (`devices.Resource.List`), liste `resources` **vide**. L'UI dessine
  des silhouettes vectorielles originales. Seules les différences de valeur sont acceptées.
- **Raison** : `docs/features.md` §28 (images d'appareils), `docs/investigation.md` §8.
- **Cas** : `get__devices__resources@g502`.

## D-012 Effet d'arrêt et synchro état du PC pour tout appareil éclairé

- **G HUB** : `GET /lighting/<id>/firmware/shutdown` et `/firmware/pc_shutdown` répondent
  `NO_SUCH_PATH` pour une G502 HERO (pas de prise en charge dans le firmware).
- **Open G HUB** : les deux documents sont servis pour tout appareil à zones LED
  (`firmware_lighting.Boot.Effect`, `util.BoolValue`), et l'effet est joué en logiciel par
  l'agent à la fin de la session (F-LGT-16).
- **Raison** : la fonction est utile sans prise en charge firmware ; rien n'est écrit dans la
  mémoire de l'appareil.
- **Cas** : `get__lighting__*__firmware__shutdown`, `get__lighting__*__firmware__pc_shutdown`.

## D-013 Réglages de notification pour tous les modèles

- **G HUB** : `GET /notifications/devices/config {deviceModel}` répond `INVALID_ARG` pour un
  modèle sans notifications (la G502 HERO).
- **Open G HUB** : chaque modèle a ses réglages (`deviceNotificationSettings`), parce que l'agent
  émet des notifications pour tout appareil (OSD de DPI, batterie, F-NOT-08 / F-NOT-09).
- **Raison** : les notifications d'Open G HUB ne se limitent pas aux casques et aux appareils
  sans fil.
- **Cas** : `get__notifications__devices__config@g502`.

## Écarts résolus

Ces identifiants ne sont pas réutilisés. Le produit n'a toujours ni compte ni cloud, mais
l'agent répond désormais sur le fil comme G HUB : messages vides ou valeurs locales par défaut,
dont le schéma est conforme.

- **D-001 Pas de compte Logitech** : `GET /accounts/get_account` renvoie un `accounts.LogiAccount`
  vide, comme G HUB hors connexion.
- **D-002 Pas de communauté cloud** : `GET /community/query/defaults` renvoie un
  `community.QueryDefaults` conforme au schéma.
- **D-003 Pas de pipeline de mises à jour G HUB** : `/updates/channel`, `/updates/periodic_check` et
  `/updates/pipeline/info` sont servis avec le schéma de G HUB.
- **D-006 Pas de recommandations d'appareils** : `GET /recommendation_timestamp` renvoie un `util.Time`.
- Dans D-004, D-005 et D-007, les (dés)abonnements ne sont plus des écarts : comme G HUB, l'agent
  ne répond jamais à `SUBSCRIBE`/`UNSUBSCRIBE`. `GET /crash_reporting/status`
  répond lui aussi avec le schéma de G HUB.
