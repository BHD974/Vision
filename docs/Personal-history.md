# Historique personnel

L’outil `vision_watch_history` nécessite la permission `personal_history`. Une lecture Plex doit correspondre au compte sélectionné. Quven utilise la clé MCP du profil configuré. Sa lecture directe couvre uniquement les entrées récentes disponibles. Un résultat vide ne prouve pas l’absence de visionnage.

En mode combiné, consulter `sourceCoverage[].identityEvidence` pour savoir comment chaque historique a été sélectionné. Vision ne vérifie pas que les comptes Plex et Quven appartiennent à la même personne. Les événements peuvent se recouper.

Les identifiants externes numériques fournis explicitement permettent un rapprochement avec le catalogue local. Un identifiant d’épisode ne sert jamais à identifier une série. Les caractéristiques du fichier Radarr actuel ne prouvent pas quel fichier a été regardé.

Une page Plex courte suivie d’autres événements selon le total annoncé interrompt le parcours. Réessayer la même page avec `nextPage`. La vérification précède le filtrage des comptes. Une page personnelle vide peut donc avoir une suite.

À la dernière page autorisée (200 000, décalage 10 000 000), `sourcePageLimitReached` signale une suite inaccessible. Le curseur revient au début pour le prochain cycle complet. Un curseur persistant hors limites repart également de zéro. Chaque index conserve au plus 20 000 événements.

Les périodes utilisent des dates UTC inclusives. Un événement sans horodatage UTC valide reste consultable sans filtre de période. Quven distingue une fin signalée, une fin explicitement non marquée et un état inconnu. Plex ne prouve pas la fin de lecture.

Pour une série Quven, un TVDB parent unique peut suffire si le TMDB manque dans Sonarr. Des identifiants contradictoires ou plusieurs correspondances empêchent la confirmation.

## Permissions et couverture des filtres

La permission `personal_history` suffit pour lire les événements personnels. La passerelle vérifie en plus `libraries` pour `enrich=true`, la comparaison par `series_id` et les recommandations. Celles-ci nécessitent aussi `requests`.

Sans `libraries`, les filtres par genre et le regroupement utilisent uniquement les données personnelles disponibles, sans interroger Radarr ou Sonarr. Si le catalogue ne fournit aucun genre exploitable, les genres Plex disponibles prennent le relais. Les listes ne sont pas fusionnées.

`filterCoverage` compte les événements examinés et retenus avant regroupement et pagination des résultats. Les champs `missingRequestedTitles`, `missingRequestedDates` et `missingRequestedGenres` comptent les métadonnées inutilisables pour les critères demandés. Un événement peut manquer de plusieurs champs.

Ces compteurs décrivent seulement les pages examinées ou les événements de l’index. Ils ne mesurent pas la couverture de toute la bibliothèque. Une liste vide ne prouve jamais l’absence de visionnage.

Le champ facultatif `genreMode` accepte `all` (ET, comportement historique et valeur par défaut) ou `any` (OU). Il s'applique à l'ensemble des termes de `genre` et `genres`. Sans terme, aucun filtre de genre n'est appliqué. Les alias connus (par exemple Policier/Crime, Documentaire/Documentary, Drame/Drama, Science-fiction/Sci-Fi) sont comparés sans modifier les libellés originaux. Les catégories distinctes, notamment Anime et Animation, ne sont pas fusionnées. Les genres inconnus ne correspondent à aucun filtre.

`filterCoverage.genreCoverage` décrit les genres connus, inconnus et explicitement vides avant filtrage. Les horodatages Plex décrivent les métadonnées réellement observées, pas la date du visionnage. Un cache ancien sans horodatage conserve une fraîcheur inconnue. Le collecteur enrichit progressivement le cache Plex local sans réécrire les événements; une lecture indexée ordinaire réutilise le cache sans nouvelle requête. Les rapprochements ARR restent soumis à `libraries` et exigent une identité externe unique et cohérente.

## Musique

Avec `vision_music_history` et `lidarr=true`, la permission `libraries` est obligatoire. Vision peut lire une métadonnée artiste Plex locale liée à un identifiant parent positif et vérifier un identifiant MusicBrainz explicite et unique contre le catalogue Lidarr configuré. Sans cet identifiant, un nom unique reste un candidat non vérifié. Un identifiant contradictoire ou ambigu ne déclenche pas de repli par nom. Aucun appel MusicBrainz, Deezer ou service externe n'est effectué pour cet enrichissement. Les clés locales de recherche Plex ne sont pas retournées. Les compteurs de couverture ne prouvent ni l'identité de toutes les observations ni la durée d'écoute.

## Confidentialité et invalidation

Les changements de connexion Plex, Quven MCP ou Jellyfin invalident l'index concerné et les métadonnées Plex associées, sous le verrou d'historique. Une lecture en cours ne peut pas repeupler un index invalidé. La sélection d'un autre compte efface toujours tous les index personnels.

Les recommandations personnelles utilisent une liste de tendances générique Seerr; les identifiants des titres vus, les genres personnels et les événements ne sont jamais envoyés dans la requête de découverte. Vision filtre les titres déjà observés et classe localement par recoupement de genres connus. En l'absence de recoupement, les résultats sont explicitement génériques. La couverture reste partielle et l'absence de visionnage n'est jamais prouvée. Cela remplace les appels de recommandations par identifiant de titre personnel.

Pour la recette 1.7.5, vérifier séparément les genres historiques, l'enrichissement Plex
borné, les listes explicitement vides, les filtres all/any et la couverture par source.
La couverture réelle et les performances de l'installation restent à mesurer après déploiement.

## Résultats groupés et pages

Pour une consultation de l’index, avec ou sans regroupement, `page` est une position en pages de 50 lignes à partir de zéro. `pages` accepte de 1 à 4 pages consécutives. Suivre `nextPage` tant qu’il est renseigné. Une demande de deux pages à partir de 0 se poursuit à 2. Les modes spécialisés `recommend` et `series_id` ont leur propre format et exigent `pages=1`. Une modification de l’index entre deux appels peut faire évoluer le classement.

Le filtre s’applique aux événements avant regroupement. Les groupes identifient un film ou une série par identifiants compatibles, jamais par titre seul. Le tri privilégie la date UTC la plus récente, puis l’ordre des clés de groupe. Les observations non résolues forment une ligne récapitulative distincte en fin de liste. Les épisodes sont comptés dans leur série. La même paire saison et épisode peut être observée plusieurs fois.

Chaque ligne indique `observationsBySource`. Deux sources qui référencent le même film peuvent ajouter deux observations à un seul groupe. Cela ne démontre ni une identité de spectateur commune ni deux visionnages distincts. Les genres équivalents sont regroupés sous un libellé observé.

Avant pagination, `matchedStatistics.grouping` indique le nombre d’observations, les groupes résolus, les groupes présents sur plusieurs sources, les observations non résolues, les groupes avec identifiant TMDB et le nombre de lignes. Seuls les groupes résolus disposant d’un identifiant TMDB positif alimentent les graines de recommandation. Les données privées restent locales.

## Couverture et conservation

Chaque index personnel conserve au maximum 20 000 observations par source. `sourceCoverage[].retentionLimit` rappelle cette limite et `indexTruncated` signale un écrêtage. Les événements sans date ne prouvent aucune antériorité. Même sans écrêtage, les données disponibles ne garantissent pas un historique exhaustif.

Avant filtrage et pagination, `filterCoverage.genreCoverage.byKind` et `bySource[].byKind` comptent les observations par type. Pour chaque ligne, `considered` est le dénominateur, `withGenres` compte les événements portant des genres, `explicitlyEmpty` les listes explicitement vides et `unknown` les observations sans preuve. Les deux premières catégories constituent `known`. Les deux dernières constituent `withoutGenres`. Une liste vide ne satisfait aucun filtre de genre. Une catégorie absente ne permet aucune conclusion sur le catalogue.

Après filtrage et avant pagination, `matchedStatistics.grouping.byKind` décrit les groupes résolus de films et de séries, avec ou sans genres. Chaque série compte une seule fois même si plusieurs épisodes sont retenus. Les épisodes non rattachés restent dans les observations non résolues. Les intitulés de sources ou de types inattendus sont remplacés par des catégories génériques.

## Épisodes Plex et preuve du genre

Vision privilégie l’identifiant de série fourni dans l’historique Plex. Si ce champ est absent et que l’épisode possède une clé Plex valide, une passe peut lire la fiche exacte de l’épisode et conserver uniquement son lien vers la série. La passe suivante vérifie la fiche de la série. Une clé de saison, le titre, le GUID de l’épisode ou un identifiant numérique Quven ne suffisent jamais à établir ce lien. Une fiche absente, ambiguë ou contradictoire ne fournit aucun genre parent.

`parentIdentityEvidence` distingue le parent présent dans l’historique (`plexHistory`), la relation confirmée par la fiche de l’épisode (`plexEpisodeMetadata`) et un conflit (`conflict`). Le statut `parentLookupPending` signifie que la relation n’est pas encore exploitable. Les genres de catalogue ARR nécessitent la permission de bibliothèque et une correspondance exacte. À défaut, les tags historiques exploitables priment sur les métadonnées Plex. `catalogue.genreEvidence` indique la source, `catalogue.genreScope` le niveau film, épisode ou série. Un genre de série ne démontre pas qu’un épisode possède lui-même ce tag.

## Planifier la collecte personnelle

Dans les réglages de la passerelle, le formulaire de collecte personnelle permet d’activer ou de suspendre les prochaines passes, de régler l’intervalle entre 60 et 86 400 secondes et de choisir 1 à 4 pages par passage. La configuration initiale conserve l’intervalle de 60 secondes et quatre pages. La passerelle doit être active. L’intervalle part de la fin de la passe précédente et le plan est relu toutes les 15 secondes. La suspension laisse finir la passe en cours et conserve les données. Elle ne modifie ni l’identité ni les permissions.

La route administrateur protégée `GET /api/settings/gateway/personal-schedule` renvoie les réglages enregistrés. Pour les remplacer, envoyer par POST un objet tel que `{"enabled":true,"intervalSeconds":900,"pages":2}`. Si la configuration est illisible ou invalide, la collecte automatique ne démarre pas.

Chaque source paginée peut recevoir un passage récent et un passage de reprise si son curseur est positif et que la collecte récente a réussi. Pour Plex, après une fin de parcours observée au curseur enregistré, la reprise historique automatique est différée pendant une heure. Le passage récent reste actif, la reprise explicite reste possible et le délai survit au redémarrage. La couverture expose `backfillDeferredUntilUnix` lorsque ce délai est applicable. Un recul de l’horloge ne bloque pas la reprise. Cette cadence ne prouve ni un delta stable ni une couverture exhaustive : des événements hors des pages récentes peuvent attendre la prochaine réconciliation. Aucun gain de performance réel n’est encore mesuré. Quven reste limité à la page récente accessible. La collecte Plex alimente l’index personnel indépendamment de la disponibilité des métadonnées. Une consultation de l’index lit les métadonnées Plex en cache. Les recherches ARR autorisées, les requêtes directes de pages et les recommandations gardent leurs propres accès réseau.

L’enrichissement de fond Plex traite au plus 256 clés par passe, par lots de 16, avec un maximum de 32 requêtes dans une fenêtre de 12 secondes. Le curseur et les fiches sont persistés. Le cache conserve jusqu’à 10 000 fiches par configuration active. Une nouvelle fiche peut remplacer la plus ancienne. Le renouvellement du cache intervient après 24 heures et préserve le curseur. L’éviction ne modifie pas les genres capturés sur les événements. Un HTTP 429 arrête le lot et reporte les lectures de métadonnées au moins 60 secondes, ou davantage si le délai numérique du fournisseur l’exige. Un délai non numérique entraîne une attente conservatrice de 24 heures.

### Mesure reproductible

Le jeu synthétique simule 572 lectures de films et 9 649 lectures d’épisodes Plex avec des clés répétées, ainsi que dix observations Quven sans correspondance prouvée. Sur deux passes et une relecture après redémarrage simulé, neuf requêtes locales ont suffi pour attribuer un genre aux 10 221 événements Plex vérifiables. Les dix autres restent inconnus. Le test vise toutes les fiches synthétiques vérifiables et aucune attribution sans preuve. La couverture réelle dépend de la présence des identifiants, de la variété du catalogue et des métadonnées fournies.

### Limite de pagination

Lorsque Plex ou Jellyfin annonce une suite au-delà de la page maximale
autorisée, l'index conserve le curseur borné et expose
`sourcePageLimitReached:true` dans `sourceCoverage`. La reprise historique
automatique cesse à cette limite, y compris après redémarrage, sans
déclarer une fin de parcours ni suspendre les passages récents.
Une reprise explicite reste possible pour vérifier une évolution de la
source. Les anciennes formes d'index restent compatibles.

### Fusion des observations Plex

La déduplication des observations sans identifiant fournisseur conserve
uniquement les clés candidates du lot entrant. Elle ne construit plus
un ensemble de toutes les clés déjà indexées et ne parcourt pas cet
ensemble lorsqu'aucune observation entrante n'est dépourvue de clé.
La distinction des événements fournisseur, la migration des anciennes
observations, les genres capturés et la rétention restent inchangés.
Un test synthétique couvre un index à la limite de 20 000 événements.
Le chargement JSON et la fusion peuvent encore parcourir l'index ;
aucune mesure de durée ou de mémoire en production n'est revendiquée.

### Cohérence du profil pendant les passes

La collecte récente et sa reprise automatique utilisent le même profil
capturé pour chaque source. Un changement de révision interrompt la
collecte avant la page suivante ou après le retour de la requête en cours,
sans enregistrer ses observations. Les contrôles existants à l'écriture
et à la restitution restent actifs. Une requête déjà envoyée ne peut pas
être annulée rétroactivement. Le test synthétique vérifie le refus d'une
reprise devenue obsolète avant tout accès au fournisseur.

### Cohérence de la pagination Plex

Les champs de pagination `offset` et `size`, lorsqu'ils sont fournis par
Plex, doivent correspondre à la page demandée et au nombre de lignes
reçues. Une incohérence ou un type invalide interrompt la passe sans
avancer le curseur au-delà de la dernière page validée. Les réponses
anciennes sans ces champs restent acceptées par les contrôles existants.
Cela ne garantit pas la stabilité du catalogue entre deux requêtes.
