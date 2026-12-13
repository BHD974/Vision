# Quven — intégration 0.6.1

Source : https://quven.tv/api/integration/v1 (consultée le 27 novembre 2026).

## Contrat et périmètre

Préfixe `/api/integration/v1`, authentification `X-Quven-Key` côté serveur uniquement. API amont exclusivement GET : `server`, `libraries`, `statistics`, `sessions`, `history`, `metrics`. Les cinq premières routes renvoient du JSON ; metrics est du texte Prometheus et reste hors du premier incrément. Historique paginé (limit 1–200, offset >= 0). Sessions : respecter refreshAfterSeconds, ne pas inventer d'identité de spectateur. Cache conditionnel ETag/304 ; limite amont 120 requêtes/minute par clé, traiter 429 sans retry agressif.

Ne pas promettre un inventaire par média, des identifiants TMDb/TVDb, des associations certaines, des appareils ou des chemins : le contrat actuel ne les fournit pas. Les compteurs Plex et Quven ne doivent pas être additionnés comme un inventaire unique.

## Cache et budget d'appels implémentés

- Cache uniquement côté serveur, partagé entre les requêtes authentifiées, indexé par chemin et empreinte SHA-256 de l'adresse et de la clé Quven ; aucune clé stockée en clair dans les clés de cache.
- Réponses validées conservées pour une durée limitée : serveur/bibliothèques 60 secondes, statistiques/historique 20 secondes, sessions selon `refreshAfterSeconds` (borné entre 1 et 120 secondes).
- Après expiration : requête conditionnelle `If-None-Match` si un ETag existe. Un `304` valide rafraîchit la réponse conservée ; un `304` sans données locales est une erreur.
- Plafond applicatif de 100 appels amont/minute, inférieur aux 120 appels/minute officiels ; un `429` coupe les nouvelles demandes pour 60 secondes, sans retry automatique.
- Le cache est invalidé à chaque changement de configuration et n'est pas servi à travers deux identifiants d'intégration distincts. Aucune valeur périmée n'est renvoyée après un refus d'authentification.
- Les tests mocks couvrent notamment `ETag` / `304`, la réutilisation locale, l'isolation des clés et la limitation des requêtes. Les résultats restent soumis à la CI et à la recette réelle.

## Revue de sécurité finale

- En cas de modification des paramètres Quven, le cache est vidé et une génération est incrémentée. Les anciennes requêtes ne peuvent plus sauvegarder leur résultat ni réserver une nouvelle requête réseau dans la nouvelle génération.
- Isolation des clés de cache par empreinte des identifiants de connexion. Les requêtes sont uniquement en lecture et les clés ne sont jamais transmises au navigateur.
- Tous les accès à l'API sont protégés par session et les mutations de paramètres par contrôle d'origine.
- Les données Quven ne permettent pas de déduire les identifiants utilisateur, les chemins NAS ou les correspondances Radarr/Sonarr.
- Un examen réel reste nécessaire : accès depuis un réseau Docker/host autorisé, validité des schémas JSON sur la version Quven installée, erreurs 401/429 et navigation multi-onglets. Une CI verte ne vaut pas recette réelle.

## Incréments

1. Client typé en lecture seule et variante Service, politique réseau existante, réponses bornées, erreurs françaises, tests mock.
2. Configuration chiffrée et test de connexion, routes protégées, aucune clé dans les réponses ou journaux.
3. Interface indépendante : état serveur, bibliothèques, statistiques, sessions et historique paginé ; cache par identité/configuration, isolation des erreurs, affiches limitées aux origines autorisées sans transmission de clé.
4. Tests de routes, sécurité, UI, cas 401/429/304, réponses invalides, pagination, absence de fuite, recette réelle.

Version 0.6.0 Hydra : publication et déploiement rapportés réussis, 19/19 contrôles fonctionnels rapportés le 27 novembre. La migration isolée a été omise par décision utilisateur ; les contrôles historiques exhaustifs et les tests de sécurité approfondis restent non attestés. Ne pas les déclarer réussis.

Aucune publication, fusion ou modification de Portainer dans cet incrément sans autorisation explicite.
 

## Extension 0.7.4 — contrat Quven v1.5.19

Référence publique : https://quven.tv/api/integration/v1/openapi.json (consultée le 30 novembre 2026).
L'API v1 expose désormais `playbackMethod` (`DirectPlay`, `DirectStream`, `Transcode`), `bitrateKbps`, et `viewer`/`device` facultatifs, uniquement si Quven les communique selon ses règles de confidentialité. `/sessions` expose aussi `totalBitrateKbps`. Ces champs sont préservés côté serveur et affichés comme données observées, sans valeur fictive quand ils sont absents. Les anciennes réponses v1 restent lisibles.

Le monitoring calcule les débits Quven seulement quand chaque session possède un débit individuel fiable ; un échantillon inconnu demeure inconnu, pas zéro. Les identités Plex et Quven ne sont jamais fusionnées. Les méthodes inconnues restent « mode inconnu ». Aucune permission Quven ne peut être contournée côté Vision.

## Media Doctor — pistes d’amélioration Quven 1.5.19

L’API en lecture seule `GET /api/integration/v1/improvable` est documentée sur https://quven.tv/api/integration/v1 ; seules les requêtes `libraryId` UUID, `reason` dans la liste permise, `page` bornée (1–200), `pageSize=50` et, pour les pistes de langue, `language=fr|en` sont relayées par Vision.

Le serveur renvoie uniquement les identifiants de catalogue, titres, affiches, qualités et raisons déclarées, jamais les chemins. La sélection des bibliothèques et l’inspection nécessitent une action utilisateur. Une recommandation « version redondante » ne déclenche aucun effacement, même si deux entrées semblent identiques. La pagination ne prétend pas à l’exhaustivité au-delà des pages autorisées.

## Revue du contrat OpenAPI v1 — 0.8.4

Schéma OpenAPI 3.0.1 transmis par l'administrateur du projet. Sept routes GET : server, libraries, statistics, sessions, history, improvable, metrics. Aucun transport MCP natif documenté. Le pont MCP de Vision reste indépendant.

Les identifiants externes TMDb, IMDb et TVDb sont disponibles uniquement dans les résultats improvable. L'historique expose un UUID mediaId, mais aucun identifiant externe ni identifiant de série parent. Un rapprochement positif de films peut être envisagé via un UUID commun et des identifiants externes concordants, sur la même installation. Les résultats improvable ne constituent pas un inventaire exhaustif. Ne jamais associer par titre seul ni assimiler un UUID d'épisode à celui d'une série.

L'historique paginé ne garantit ni la couverture depuis l'ajout du média ni la visibilité de tous les profils. Même une pagination terminée ne démontre donc pas une absence globale de lecture. Le statut indéterminé reste obligatoire en l'absence de preuve suffisante. Les débits totaux additionnent les débits connus, sans garantir que tous les flux sont renseignés.

Pour une couverture exhaustive de Media Doctor, demander en amont un inventaire paginé avec identifiants externes et date d'ajout, les identifiants parents des épisodes, ainsi que des informations explicites sur la couverture temporelle et les profils de l'historique. Aucune route non documentée ne sera appelée. La recette sur le serveur réel reste à effectuer.


## Quven 1.5.21 — 0.9.1 Beta · Quven Intelligence

Source de vérité : https://quven.tv/api/integration/v1/openapi.json (recontrôlée le 4 décembre 2026).
Le contrat OpenAPI v1 documente GET `/items` : `libraryId` (UUID), `kind`
(`movie`, `show`, `episode`), `page` (base 1), `pageSize` (1–500,
100 par défaut). Le nouvel endpoint Vision `GET /api/quven/items/:library/:kind/:page`
utilise des pages fixes de 100 et limite l'accès aux pages 1–500 pour borner
l'exploration. La route est protégée par la session existante. Pas de modification
de média, de NAS ni d'opération amont non-GET.

Projection sans chemins : `mediaId`, `kind`, `title`, `year`,
`tmdbId`, `imdbId`, `tvdbId`, `addedUtc`, `fileCount`,
`sizeBytes`, `seriesId`, `seasonNumber`, `episodeNumber`,
`episodeNumberEnd`. Les valeurs facultatives et les tailles absentes ne sont
jamais assimilées à zéro. Un titre commun entre Plex et Quven n'est pas
une preuve d'identité ; la correspondance doit être fondée sur les identifiants
catalogue vérifiés et le type de média.

GET `/history` expose maintenant, lorsqu'ils existent, les identifiants
catalogue, la série parente, la saison et l'épisode ainsi que `coverage`
(`oldestStartedUtc`, `newestStartedUtc`, `recordedSinceUtc`,
`importedCount`, `recordedCount`, `profileCount`). Ces champs
restent facultatifs pour les versions antérieures à 1.5.21. Les statistiques
de couverture décrivent la source, pas une preuve d'exhaustivité des lectures.
Une absence de lecture ne doit jamais être présentée comme une certitude
sans couverture et profils corroborés.

L'inventaire réutilise le client sécurisé SSRF, le cache ETag conditionnel,
la limitation d'appels et les plafonds de réponse JSON. Un serveur Quven
antérieur à 1.5.21 peut ne pas exposer `/items` : les autres routes
demeurent opérationnelles. La recette réelle et la CI de la branche restent
nécessaires avant toute fusion.


### Media Doctor — premier affichage Quven (PR #87)

Le panneau d'audit peut maintenant parcourir séparément les bibliothèques Quven
avec des pages d'inventaire de 100 titres. Les lignes sont observées par UUID
Quven ; aucun rapprochement physique Plex–Quven ni économie de stockage certaine
n'est déduit du titre. Le premier historique Quven paginé déjà chargé fournit
uniquement une preuve positive de lecture (film par mediaId, série par seriesId
parent d'un épisode). Une absence sur cette page conserve le statut « inconnu ».
L'historique incomplet ne prouve jamais un média jamais regardé. Le suivi
multi-pages de l'historique et la consolidation entre sources sont ultérieurs.

### Media Doctor — rapprochement historique

Les lectures Quven peuvent confirmer un visionnage Plex par identifiants de catalogue compatibles, sans comparaison de titres. Le bouton d’extension charge au maximum cinq pages de chaque historique par action. Les résultats restent partiels : la pagination par offset ne garantit pas un instantané stable et Quven ne fournit pas d’identifiant unique de lecture. Aucun compteur global de lectures ni économie physique n’est déduit de ces rapprochements.

La vue toutes bibliothèques inspecte Plex et Quven. Seuls les rapprochements réciproques uniques sont consolidés. Les tailles Quven ne sont pas additionnées aux tailles Arr dans cette vue, faute de preuve de fichiers physiques distincts.

### Storage Optimizer — inventaire Quven

L’analyse inspecte au maximum douze bibliothèques et une page de cent films ou séries par bibliothèque. Elle indique la couverture partielle, les tailles inconnues et les dix plus grands médias inspectés. Les tailles contradictoires pour un même identifiant restent inconnues. Aucun total physique ni gain futur n’est calculé, et les volumes Quven restent séparés des volumes Arr.

### Monitoring et contexte

Les archives Plex et Quven restent séparées : les imports peuvent se recouvrir. Le contexte Gateway expose uniquement les compteurs déclarés de couverture Quven, sans identités de profils ni historique brut, et ne conclut jamais à une absence de visionnage. Les classements de séries privilégient les identifiants parents natifs.

Storage Optimizer inspecte désormais jusqu’à 60 pages, avec un maximum de dix pages par bibliothèque et une rotation équitable. Monitoring utilise un budget distinct de douze pages et présente les ajouts datés comme un échantillon, non comme les derniers ajouts exhaustifs du serveur. Les entrées Plex et Quven restent identifiées séparément.

Une contradiction entre identifiants de catalogue pour une même identité native annule le rapprochement historique. Le contexte expose une confiance limitée et recommande uniquement l’examen des preuves positives, sans suppression ni estimation de gain.

### Recette 0.9.1 Beta

- Vérifier démarrage, version, authentification et paramètres conservés.
- Quven 1.5.21 : inventaire films/séries, pagination, dates, tailles inconnues.
- Media Doctor : sources individuelles et combinées, correspondances et historique étendu ; aucune absence globale déduite.
- Storage Optimizer : sous-totaux séparés, couverture partielle, aucun gain physique.
- Monitoring : ajouts datés, sources distinctes, couverture historique et sessions.
- Gateway : contexte sans identités privées, permissions et approbations inchangées.
- Ancien Quven ou API indisponible : dégradation explicite, Plex et Arr utilisables.
- Gotify : test visuel film/série/anime, format U+3164 inchangé.

La recette réelle reste à effectuer après publication explicitement autorisée.


## Quven MCP (0.9.1.1 Beta)

- La clé d'assistant `qva_` est distincte de la clé REST `qvn_`, chiffrée et propre à un profil.
- 0.9.1.2 : l'adresse exacte du serveur MCP (terminant par `/mcp`) est indépendante du REST ; le client réemploie la validation réseau SSRF sur son origine, sans redirection. Anciennes configurations dépourvues d'adresse : désactivées et réauthentification obligatoire. La clé reste chiffrée et liée à cette destination.
- La connexion MCP est désactivée par défaut. Test et sauvegarde effectuent uniquement `initialize`, `notifications/initialized`, puis `tools/list`.
- Seuls `search_titles`, `get_title`, `recently_watched`, `continue_watching` et `get_watchlist` sont présentés. Les outils de modification de Watchlist et tout outil inconnu sont exclus.
- La découverte n'exécute jamais `tools/call` et ne donne aucun droit d'exécution au Gateway ou au Human Approval Center.
- HTTPS privé ou HTTP réseau local autorisé selon la politique SSRF existante, DNS épinglé, aucune redirection, réponse limitée à 512 Kio.
- Désactivation possible sans ressaisir la clé et sans affecter l'API REST.
- L'intégration native fonctionne sans OpenJarvis ; l'exposition externe future exige une validation séparée.
