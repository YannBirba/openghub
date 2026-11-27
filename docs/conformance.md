# Suite de conformance

G HUB ne livre aucune suite de tests : les tests Jest sont retirés du build. La conformance
d'Open G HUB se mesure donc sur le **comportement observé** de l'agent G HUB. Notre agent doit
répondre comme le sien. La crate `crates/ogh-conformance` rejoue un corpus de requêtes
enregistrées sur G HUB 2025.3 et compare les réponses de notre agent à celles de G HUB.

## 1. Le corpus (`tests/corpus/ghub-2025.3/`)

Un fichier JSON par cas : `{id, seq, category, kind, description, template, device, request, response}`.
`seq` est la position du cas dans l'enregistrement : les rejeux suivent cet ordre (voir plus bas).
`request.wire` contient le texte exact envoyé (G HUB renvoie tel quel, dans `result.what`, les
messages qu'il rejette). `response` est la réponse de G HUB anonymisée, ou `null` quand il n'a pas
répondu. `manifest.json` résume l'enregistrement et liste les routes exclues.

| Type (`kind`) | Cas | Contenu |
|---|---:|---|
| `read` | 191 | `GET` sur chaque route lisible de `docs/api-reference.md`, `%(id)s` développé pour la G502 HERO (`dev00000000`) et la StreamCam (`dev00000001`) |
| `read-variant` | 12 | Les mêmes routes avec le payload que l'UI envoie vraiment (`/cards {}`, `/devices/resources {deviceModel,id,deviceType}`, `/dfu/info {includeReleaseNotes}`…) |
| `error-probe` | 41 | Chemin inconnu, appareil inconnu, payload invalide ou absent, mauvais verbe, enveloppes malformées |
| `subscribe` / `unsubscribe` | 87 + 87 | `SUBSCRIBE` puis `UNSUBSCRIBE` sur chaque route abonnable (un seul appareil) |

Total : **418 cas**. Résultats G HUB : 55 `SUCCESS`, 121 `NO_SUCH_PATH` et 15 `INVALID_ARG` sur les
lectures simples.

Faits établis par le corpus (et contraignants pour notre agent) :
- G HUB **ne répond jamais** à `SUBSCRIBE` ni à `UNSUBSCRIBE`, même sur une route inconnue ou en
  lecture seule.
- Une fonctionnalité absente de l'appareil donne `NO_SUCH_PATH`, avec le libellé
  `message path '<path>' not found.`. Un identifiant d'appareil inconnu donne la même réponse.
- Une route existante appelée avec un verbe non géré donne `INVALID_ARG` et
  `no handler for 'GET <path>'.`. Ce n'est pas `NO_SUCH_PATH`.
- Le routage dépend de l'état **de la connexion** : après un `SUBSCRIBE` sur un chemin (même
  inconnu), un `GET` sur ce chemin répond `INVALID_ARG "no handler for 'GET <path>'."` au lieu de
  `NO_SUCH_PATH`. Ce n'est pas global : sur une connexion neuve, `GET /devices/driver_info` donne
  `NO_SUCH_PATH`, même si l'UI de G HUB est abonnée à ce chemin. Le corpus doit donc être rejoué
  dans l'ordre d'enregistrement (`seq`). Un rejeu trié par identifiant inversait deux sondes
  d'erreur en mode `diff`.
- Payload attendu mais absent : `INVALID_ARG` et `Wrong payload format!`. Les champs inconnus ou
  mal typés d'un payload objet sont ignorés (`SUCCESS`).
- Un message que G HUB ne sait pas lire (JSON tronqué, `msg_id` numérique, `payload` qui n'est pas
  un objet, y compris `null`) reçoit `{"msgId":"","verb":"OPTIONS","path":"INVALID_MESSAGE_RECEIVED","origin":"",
  "result":{"code":"INVALID_ARG","what":"<texte reçu>"}}`. Sans `msg_id`, il n'y a aucune réponse.

### Réenregistrer le corpus

Prérequis : G HUB lancé sous Windows ; commandes lancées depuis WSL (l'agent `ws://localhost:9010`
n'est joignable que par `powershell.exe`).

```sh
python3 -I tools/record_ghub_corpus.py plan     # liste des requêtes (aucun envoi)
python3 -I tools/record_ghub_corpus.py record   # enregistre, anonymise, écrit le corpus (~3 min)
python3 -I tools/record_ghub_corpus.py check    # recherche de fuites dans le corpus
python3 -I tools/record_ghub_corpus.py import RAW.txt   # reconstruit depuis une capture brute
```

**Sécurité.** Seuls `GET`, `SUBSCRIBE` et `UNSUBSCRIBE` sont envoyés. La règle est vérifiée deux
fois : par le script Python, puis par `crates/ogh-conformance/assets/ghub_sender.ps1`, qui refuse le
lot entier avant même de se connecter. Les `GET` ayant un effet de bord (appairage, rapport de
plantage, appels cloud, création de script, réparation de configuration…) sont exclus
(`UNSAFE_GET`, recopié dans `manifest.json`).

**Anonymisation.** Les numéros de série sont remplacés par les valeurs des fixtures d'`ogh-model`
(`100000001`, `ABCD0001`). Les chemins `C:\Users\<nom>` deviennent `C:\Users\user`, le nom de la
machine est masqué, les identifiants d'instance USB/HID sont mis à zéro et les adresses e-mail
remplacées. Les clés `hostId`, `*token*`, `*secret*`… sont supprimées. Le script échoue si une
valeur interdite subsiste, et le test `corpus_is_sanitised` refait la vérification.

Le corpus dépend de l'état de la machine (appareils branchés, profils, jeux installés). Les
comparaisons portent donc sur la structure. Les valeurs ne sont comparées qu'aux endroits
explicitement listés.

## 2. Le moteur

### Niveaux de comparaison (cumulatifs)

| Niveau | Vérifie |
|---|---|
| `code` | Présence d'une réponse ; `msgId`, `verb`, `path`, `origin` ; `result.code` |
| `type` | `payload["@type"]` (ou l'absence de payload) |
| `schema` | Compatibilité structurelle du payload : chaque champ envoyé par G HUB doit exister avec le même type JSON ; nos champs en plus sont tolérés ; un tableau est comparé par le schéma de ses éléments (union des éléments enregistrés ; un champ absent d'un élément devient optionnel) ; un objet indexé par des identifiants (`devNNNNNNNN`, UUID, nombres, signatures `MOUSE.g502_hero.0.…`, ou pointeurs listés dans `maps`) est comparé par le schéma de ses valeurs ; `null` et les tableaux vides acceptent tout |
| `value` | Égalité exacte aux pointeurs JSON listés (`values`, avec `*` comme joker) ; `1` = `1.0` |

Niveau par défaut : `schema`. Les valeurs « statiques » de la G502 (plage DPI 100–25600 au pas
de 50, taux de rapport 1000/500/250/125, identité et capacités dans `/devices/list`) sont
contrôlées au niveau `value`. `result.what` aussi : le libellé des erreurs fait partie du contrat.

### Attentes (`tests/corpus/expectations.toml`)

Les règles `[[rule]]` portent sur des motifs glob d'identifiants de cas. Champs disponibles :
`status` (`pass`, `expected-diff`, `skip`), `accept` (niveau à partir duquel un écart est
accepté ; par exemple `value` pour une palette originale de même schéma), `level` (plafond),
`values`, `ignore`, `maps`, `targets` (`ours` / `diff`), `reason` (obligatoire hors `pass`) et
`difference` (lien vers `docs/differences.md`, obligatoire hors `pass`). Les tests vérifient que
chaque règle s'applique à au moins un cas et que chaque `D-NNN` existe.

Verdicts : `pass` ; `FAIL` (écart inattendu) ; `expected-diff` (écart accepté) ; `fixed` (déclaré
différent mais désormais conforme : l'attente est périmée et doit être retirée) ; `skip`.

### Appareils

Avant de rejouer le corpus, le moteur envoie `GET /devices/list` à la cible et associe chaque
appareil enregistré à un appareil de la cible de même modèle (`--map-device A=B` force
l'association). Avec `ogh-agent --sim`, la G502 enregistrée correspond à la G502 simulée
`dev00000000`. Les cas visant un appareil absent de la cible sont ignorés : c'est le cas de la
StreamCam tant que les webcams ne sont pas prises en charge (D-009).

## 3. Utilisation

```sh
# Notre agent (WebSocket ; port 9110 par défaut ou $OGH_AGENT_PORT)
ogh-agent --sim --memory --no-hardware &
ogh-conformance run --target ws://127.0.0.1:9110 --junit junit.xml --json report.json

# Agent embarqué (G502 simulée), sans rien lancer
ogh-conformance run --in-process [--level value] [--filter 'get__mouse__*']

# Différentiel en direct : mêmes requêtes envoyées à G HUB (via powershell.exe, depuis WSL) et à notre agent
ogh-conformance diff --ghub-via-powershell --ours ws://127.0.0.1:9110
# Sous Windows, en natif : ogh-conformance diff --ghub ws://localhost:9010 --ours ws://127.0.0.1:9110

ogh-conformance list    # taille du corpus par catégorie
```

Envoi : contre une URL WebSocket ou `--in-process`, les requêtes partent toutes à la suite
(pipeline) et les réponses sont associées par `msgId`. Les réponses aux trames illisibles
(`OPTIONS INVALID_MESSAGE_RECEIVED`, sans `msgId`) sont reconnues parce que `result.what` contient
le texte envoyé. Une requête reste « sans réponse » quand tous les `GET` corrélés ont reçu la leur
et que la connexion est restée muette 300 ms. Une exécution complète prend environ 1 s. Contre un
vrai G HUB (`diff --ghub URL`, ou `--ghub-via-powershell`), l'envoi est séquentiel : 3 s d'attente
maximale par `GET`, 800 ms par (dés)abonnement, environ 3 min pour tout le corpus.

Sorties : tableau par catégorie, rapport JUnit XML (une suite par catégorie) et rapport JSON
(détail des écarts de chaque cas). Code de sortie : 0 sans échec inattendu, 1 en cas d'échec
inattendu, 2 en cas d'erreur d'usage ou de connexion.

Avec `cargo test -p ogh-conformance` :
- tests unitaires du moteur (comparaison, attentes, verdicts, rapports, protections lecture seule) ;
- `tests/corpus.rs` : le corpus se charge, est anonymisé et couvre toutes les routes `GET` de la
  référence API ; il est conforme à lui-même à tous les niveaux ; les attentes sont valides et
  documentées ;
- `tests/agent.rs` : exécution complète contre l'agent embarqué (`AgentHandle`, G502 simulée,
  à travers son serveur WebSocket). Le test affiche le score (`CONFORMANCE: …`) et écrit
  `$CARGO_TARGET_DIR/conformance/{report.json,junit.xml}`. Il n'échoue pas sur les écarts,
  sauf si `OGH_CONFORMANCE_MIN_SCORE=<pourcentage>` est défini. La CI (`.github/workflows/ci.yml`)
  fixe ce seuil à **95 %**. En revanche, les données
  statiques de la G502 (`GET /mouse/dev00000000/info` au niveau `value`) **doivent** correspondre.

## 4. Score actuel (2026-11-14, `ogh-agent` 80b7e84, G502 simulée)

| Mesure | Niveau `schema` (défaut) | Niveau `value` |
|---|---|---|
| Cas exécutés / ignorés | 348 / 70 (StreamCam, D-009) | 348 / 70 |
| Conformes | 341 | 335 |
| Écarts acceptés (`expected-diff`) | 7 | 13 |
| Échecs inattendus | **0** | **0** |
| Attentes périmées (`fixed`) | 0 | 0 |
| **Conformance stricte** | **98,0 %** | **96,3 %** |
| Avec écarts acceptés | 100 % | 100 % |
| Par niveau (hors attentes) | code 98,0 %, type 98,0 %, schéma 98,0 % | valeur 96,3 % |
| Durée (`--in-process`) | ≈ 1 s | ≈ 1 s |

Écarts acceptés au niveau `schema` : `/overwolf/extensions` (D-007),
`/dfu/info` (2, D-004), `/scarif/status` (D-005), l'effet d'arrêt et la synchro état du PC servis
pour la G502 (2, D-012), les réglages de notification de la G502 (D-013). Au niveau `value` s'y ajoutent les palettes
originales (4, D-008), les chaînes non servies par `/resources/localized_packages` (D-010) et la
liste de ressources vide de `/devices/resources` (D-011). Les données statiques de la G502 (plage
et pas DPI, taux de rapport, identité et capacités) sont identiques à celles de G HUB.

Historique : 26,1 % au premier passage (2026-11-13). Les corrections de l'agent (30789f9,
4106fb0) ont porté le score à 96,3 %. Le harnais a ensuite été corrigé : association des
réponses aux trames illisibles, ordre d'enregistrement, et 29 attentes périmées retirées.
Le 2026-11-27, nouvelles routes et nouveaux écarts : codes `NO_SUCH_PATH` alignés sur G HUB (angle
snapping, taux sans fil, webcam), `/devices/pairable` complet, F-INT-07 conforme, D-012 et D-013
assumés ; le score strict passe à 97,7 % parce que deux écarts voulus sont désormais comptés.
Puis `/api/v1/integrations` au schéma de G HUB (intégrations locales, F-INT-01) : 98,0 %.

Pour aller plus loin : prendre en charge la StreamCam (70 cas ignorés) et réduire les écarts
assumés si l'on choisit d'émuler ces routes avec des réponses vides, comme pour les comptes et
la communauté (voir « Écarts résolus » dans `docs/differences.md`). Il faudra aussi réenregistrer
le corpus quand G HUB change de version (§1).
