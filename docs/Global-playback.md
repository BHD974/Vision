# Historique global Plex

L’outil de lecture seule `vision_unwatched_media` utilise le même registre pour MCP et REST (`POST /api/gateway/v1/tools/call`). Activer explicitement `global_history` sur la clé en plus de l’accès aux outils. Les anciennes clés conservent leurs permissions.

## Choisir la portée

- « Qu’ai-je regardé ? » relève de `vision_watch_history` et de `personal_history`. Ne jamais substituer une réponse globale en cas d’échec.
- « Quels films personne n’a regardés ? » utilise `unwatched`. Il s’agit d’une absence de lecture enregistrée dans les données accessibles.
- « Quels films ont été regardés par d’autres, mais pas par moi ? » utilise `othersNotMe`. Pour « moi seul », choisir `onlyMe`. Pour « pas par moi », choisir `notMe`.
- Le mode `notMe` masque les statistiques des autres spectateurs et refuse les filtres de popularité et d’inactivité.
  Ces trois comparaisons exigent les deux permissions et un compte Plex explicitement sélectionné. Les lectures sans compte identifiable ne permettent aucune exclusion certaine. Clarifier toute question ambiguë.

## Exemples REST

```json
{"name":"vision_unwatched_media","arguments":{"kind":"series","mode":"unwatched","genre":"Drama"}}
```

```json
{"name":"vision_unwatched_media","arguments":{"kind":"movie","mode":"all","minViewers":5,"mostPopular":true,"advance":false}}
```

Les types acceptés sont `movie`, `series` et `episode`.
Le mode par défaut est `unwatched` pour les films.
Choisir `all` pour inclure aussi les lectures connues ou `watched` pour exiger au moins une lecture.
La popularité classe les spectateurs distincts puis les lectures, par ordre croissant par défaut.

Le filtre `library` prend le numéro de section Plex.
Le genre est comparé en minuscules et inclut celui de la série pour un épisode.
`yearBefore` exclut l’année donnée.
`inactiveSince` accepte un instant Unix en secondes UTC et retient les lectures antérieures ou absentes.
Une date de lecture manquante exclut le titre de ce filtre.

## Lecture et actualisation

Le premier démarrage administrateur initialise un index SQLite local isolé par serveur et configuration Plex.
Il conserve les métadonnées utiles du catalogue, les dates et les empreintes des lectures et des comptes.
Protéger ce fichier comme les autres données privées de Vision.
Aucun nom de spectateur ni événement brut ne figure dans les réponses.

Dans les statistiques Plex, démarrer l’index global avec un budget de 1 à 48 pages de 50 lignes et un intervalle de 5 à 3 600 secondes entre passes. Le collecteur est désactivé par défaut. Vision consulte le plan local toutes les cinq secondes. La fenêtre réseau est de dix secondes par passe, dont trois secondes maximum par page. Catalogue et historique alternent. Chaque page validée et son curseur sont conservés dans la même transaction. Une pause ou une annulation conserve les observations et interrompt la passe à la prochaine vérification. La reprise utilise le dernier curseur validé. Un parcours terminé reste planifié à la cadence choisie. Vision vérifie la dernière page d’historique connue avant de reprendre au curseur précédent. Les observations et le catalogue existants sont conservés. Une frontière modifiée ou incohérente arrête la collecte pour vérification manuelle ; aucune réinitialisation automatique. Une actualisation de la fin de l’historique ne prouve pas une nouvelle couverture complète du catalogue ou de l’historique ancien.

Le panneau affiche les dernières données enregistrées. « Actualiser » relit le statut local sans lancer de collecte. Le pourcentage reste inconnu quand les totaux manquent ou divergent. Une collecte interrompue attend au minimum une minute, puis double le délai en cas d’échec répété. Après six échecs consécutifs, vérifier la source avant de reprendre. Une réponse 429 arrête toute la passe. Un délai numérique Retry-After plus long prime. Une valeur non numérique suspend la collecte pour vérification manuelle.

La route administrateur protégée `GET /api/plex/global-index` expose le statut. Utiliser POST sur la même route avec `{"start":{"intervalSeconds":15,"pages":8}}`, `"pause"`, `"resume"` ou `"cancel"`. Un second démarrage pendant un parcours actif conserve la planification existante. Pour modifier la cadence, annuler puis démarrer avec les nouveaux paramètres.

Pendant la collecte, `all` peut retourner les titres déjà indexés, même sans historique. `watched` retourne uniquement les lectures observées; `mostPopular:true` classe les observations disponibles, jamais un classement exhaustif. Un titre sans lecture observée alors que l'historique est incomplet porte `evidence:historyNotFullyScanned` et des compteurs nuls. Les modes `unwatched`, `onlyMe`, `othersNotMe`, `notMe` et le filtre `inactiveSince` attendent la fin des sources nécessaires au type et à la bibliothèque demandés (`queryScopeReady`); tant que ces sources restent à parcourir, `matchesPending:true` et une liste vide ne signifient pas zéro résultat. Les tailles de séries restent inconnues tant que le catalogue est incomplet. `matchCountComplete` concerne uniquement les pages disponibles, pas l'historique depuis l'origine; `paginationMayChange` signale un index encore en cours de collecte.

Une fois le parcours terminé, utiliser `page` à partir de zéro puis `nextPage` avec `advance:false` pour lire les résultats par 50.
Vérifier `lastPageAtUnix` et `startedAtUnix`.
Les appels MCP et REST de l’assistant lisent uniquement l’index. Les deux valeurs de `advance` restent acceptées. Les demandes `refresh:true` et `restartScan:true` sont refusées. Aucune commande de l’assistant ne supprime l’index.

## Limites

`availablePagesScanned` indique que les pages déclarées ont été parcourues.
`partial` indique un parcours incomplet ou des données imparfaites.
`unknown` indique que la pagination ne permet pas de confirmer la couverture.
Plex peut avoir purgé des événements ou changé pendant la collecte.
Aucune réponse ne garantit un historique intégral depuis l’origine.

Une série est évaluée à partir des épisodes présents dans le catalogue.
Le nombre de spectateurs est un minimum si des identités manquent.
Un événement de lecture ne prouve pas le visionnage complet.
`knownLogicalBytes` totalise les tailles logiques connues pour le filtre, hors tailles inconnues.
L’espace récupérable sur disque est inconnu.
Aucune suppression n’est proposée.

## États et preuves (1.7.5)

- `scanState` : notStarted, busy, error, inProgress, interrupted, partial ou completed.
- `scanTraversalFinished` et l'ancien `scanFinished` indiquent la fin du parcours, pas la fiabilité des données.
- `coverageComplete` concerne le scan global; `queryCoverageComplete` concerne le périmètre interrogé.
- `sourceCoverage` décrit les sources et leurs états persistants; `sourceTrackingComplete` est faux si un ancien index ne permet pas de reconstruire les sources déjà terminées.
- `progressPercent` est une estimation à partir des totaux déclarés. Elle reste nulle si les données sont insuffisantes ou pour le mode personnel `notMe`.
- `personalEvidence`, `coverageEvidence` et `resultEvidence` distinguent observation, absence limitée au périmètre indexé et résultat partiel. Une médiathèque vidéo explicitement vide peut produire zéro résultat dans un périmètre couvert. Une bibliothèque inconnue ou un inventaire incohérent ne prouve rien.

Global Playback utilise Plex uniquement. Quven relève de l'historique personnel; aucune comparaison globale Quven ni identité partagée entre les deux services n'est déduite. Les résultats sont des observations, pas une preuve de visionnage intégral ou d'absence depuis l'origine.

## Recette des six modes

Rejouer les six modes avec une identité personnelle sélectionnée, deux spectateurs, un titre sans observation, puis un historique partiel. Vérifier également l'absence de permission personnelle, les changements de compte et de serveur, les erreurs de pages, les doublons, les tailles inconnues, la pagination et la reprise après interruption. Les tests synthétiques du module global couvrent ces invariants; les six cas historiques J01–J06 doivent être rejoués par Muse sur un déploiement réel, avec un dénominateur séparé.

Vérifier également la reprise après erreur et la coalescence des démarrages administrateur.

## Lecture pendant une collecte

Avec `advance:false`, Vision ouvre SQLite en lecture seule. La progression et les résultats proviennent de la même transaction. Une collecte en cours partage uniquement sa vérification du serveur avec les lectures de la même configuration. Ces lectures peuvent attendre la réponse initiale de Plex, sans attendre la fin de la collecte. Avant la création de l’index, réessayer après la première page validée.

Hors collecte, Vision vérifie encore le serveur, car une même adresse peut désigner une autre installation. Aucun accès hors ligne garanti. Pour les requêtes globales simples, `sharedProbe` indique si la vérification est partagée et `pageRequests` compte uniquement les pages de données. Le compte personnel est résolu séparément pour chaque requête.

### Configuration changes

A changed Plex URL or credential disables the durable collection plan before
saving the new configuration. Returning to a previous configuration does not
reactivate the previous plan. Existing local indexed evidence is retained;
starting collection again requires an explicit administrator command. Saving
unchanged settings preserves the plan. If the settings save subsequently fails,
the collection stays disabled as a conservative recovery boundary.

A numeric Retry-After returned by an already in-flight pass is retained for
the same configured scope even when the administrator has paused or cancelled
that pass. The stopped phase stays stopped, the existing retry deadline is
never shortened, and obsolete progress is not published by that response.
Explicit resume/start and restart respect the persisted deadline.

A scheduled traversal binds to the verified opaque Plex installation key before
its first page request. A different machine at the same endpoint disables the
old plan without deleting its indexed evidence. An older unbound plan with
saved progress also requires explicit administrative start. The next page is
not requested after a detected cancellation, even when the previous page
failed. An already dispatched request may finish; obsolete progress is not
reported. No network request is performed while holding the schedule lock.

Local index schema initialization, resets, page commits and source diagnostics
are serialized with administrator controls and settings changes. A queued
control waits for an already executing SQLite transaction to settle; the
blocking closure retains the lock even if its async caller is dropped.
A stale revision cannot begin another local data commit. Already queued
controls settle before the next page dispatch. Network calls remain outside
the lock. The SQLite busy timeout is two seconds, not a hard end-to-end
control latency guarantee.

During periodic reconciliation, the history tail is verified at the configured
cadence. Catalogue discovery and traversal run separately when the previous
tracked catalogue observation is at least 900 seconds old, missing, incomplete,
or affected by a backward clock change. A consistent inventory schedules
current catalogue sources with persistent cursors, without clearing the index.
An empty coherent refresh also records its observation time. Previously
observed catalogue rows remain readable between refreshes; a new title or
removal may wait for the next traversal. This does not certify fresh catalogue
coverage, a provider change feed, or measured production speed.
The configured page budget still covers data pages, including the history
tail check; section discovery is separate, within the pass deadline.
Existing media with matching library, kind and parent may have their
metadata refreshed. New media are added; prior playback evidence stays
intact. Reconciliation counts distinct indexed catalogue records. During a partial refresh, prior catalogue rows remain readable.
A fully tracked, coherent catalogue traversal withdraws unobserved rows
from the local catalogue index only, preserving all playback and conflict
evidence. Invalid, duplicate or incomplete pages cannot justify withdrawal.
The result does not claim complete current coverage.

### Synthetic loopback scale tests

The existing Rust suite exercises the actual application with a loopback
Plex fixture of 10,000 films and 150,000 history events, and reconstructs
the server state between passes. The two scale tests emit bounded numeric
metrics for the report and autonomous worker paths. The evidence script validates these
metrics from the existing Cargo output, without repeating either test,
requiring the exact test successes, 3,200 data pages and coherent positive
measurements. It never imposes a wall-time threshold on a shared runner.
The report includes the data shape, units and explicit synthetic scope.
The report path's latency includes its loopback HTTP request; process peak
memory and CPU ticks are process-wide, not isolated worker measurements.
The autonomous worker time excludes configured waiting between passes and
cannot predict real collection duration. See the acceptance procedure in
`docs/Infinity-2.1-acceptance.md` before assessing an actual deployment.
