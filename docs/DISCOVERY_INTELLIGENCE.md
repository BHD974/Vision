# Discovery Intelligence — 0.9.3 Beta

## Objectif et périmètre

Discovery expose des suggestions en lecture seule : films, séries complètes, animes et artistes. Le moteur est déterministe, sans LLM, sans coût API payant et sans action automatique. Toute demande Seerr ou ajout d'artiste Lidarr passe ensuite par le parcours existant de vérification et de confirmation.

## Sources et exclusions

- **Radarr/Sonarr :** identités TMDb cataloguées, propres à leur type film/série.
- **Seerr :** demandes et disponibilités connues, tendances et, si disponibles, titres similaires. Pagination des demandes plafonnée à dix pages et huit secondes ; les exclusions déjà collectées sont conservées en cas de réponse partielle. Sa couverture est indiquée. Une identité canonique exclue ne peut être réintroduite par une deuxième réponse du fournisseur.
- **Plex :** historique des lectures identifié sur le serveur et métadonnées exactes `ratingKey + type + Guid TMDb`, plafonnées à huit consultations par chargement. Aucune correspondance à partir du seul titre.
- **Quven :** identités TMDb explicites dans l'historique, avec séries parentes pour les épisodes ; archive Monitoring du serveur correspondant en priorité, repli sur l'API Quven.
- **Lidarr / Deezer :** artistes de Lidarr servant uniquement de références indirectes ; les références Deezer doivent correspondre à une identité MusicBrainz unique du catalogue Lidarr ; les artistes similaires doivent également être résolus et absents du catalogue.

Plex et Quven peuvent partager la même médiathèque ; leurs utilisateurs ne sont jamais rapprochés par supposition. Les signaux de lecture individuels ne sont pas attribués à une personne lorsque plusieurs lecteurs sont identifiés ou que le propriétaire de la lecture est inconnu.

## Raisons, catégories et dégradation

- `observed_media_similarity` : similaire à une lecture observée, sans affirmation de préférence explicite.
- `observed_genre_overlap` : genre partagé par au moins deux titres observés distincts du même type film/série.
- `observed_collection` : autre film d’une collection TMDb reliée à un film effectivement visionné.
- `observed_people_overlap` : acteur ou réalisateur partagé par identifiant TMDb exact, après vérification de la fiche du candidat.
- `server_format_signal` : préférence de format observée dans le serveur, pas un profil personnel.
- `provider_trending` : tendance Seerr générique.
- `deezer_similar_artist` : similarité Deezer basée sur une référence issue du catalogue Lidarr.

Un anime est identifié conservativement lorsque le média est une série TV, comporte le genre Animation TMDb 16 et déclare une origine japonaise ou une langue originale japonaise. Sans preuves suffisantes, il reste classé Série. Les listes de films, séries et animes se partagent la capacité de présentation pour éviter qu'une catégorie abondante masque les autres.

Les échecs de source sont isolés : aucune API indisponible ne prouve l'absence d'un titre, ni une préférence de l'utilisateur. L'interface affiche les couvertures partielles. Les affiches sont limitées aux domaines et chemins déjà autorisés.

## Sécurité et limites

- Les routes Discovery sont protégées comme les autres routes `/api`.
- Les identités canonisées sont nécessaires pour exclusion et décision ; aucun rapprochement ambigu par titre.
- Les recherches, lectures d'historiques et résolutions sont plafonnées ; pas de verrou conservé pendant les appels réseau.
- Aucune nouvelle commande de grab, de recherche d'albums manquants ou d'accès au NAS.
- La recherche de similarité dépend de la disponibilité de Seerr et n'est pas une prédiction de goût. Les relectures de films Quven terminées et distinctes renforcent la sélection des références ; les genres sont analysés sur six références au maximum. Le rapprochement de réalisateurs, acteurs et collections utilise uniquement les identifiants TMDb fournis par Seerr : au plus douze fiches candidates sont enrichies par chargement (650 ms chacune), et les informations de crédits ne sont pas exposées dans la réponse Discovery. Les préférences individuelles et les rapprochements d’identités de profils entre Plex et Quven restent hors périmètre. Les identités Deezer reposent sur le résolveur existant (nom unique ou lien MusicBrainz en cas d'ambiguïté), et non systématiquement sur un lien explicite.

## Recette 0.9.3

1. Vérifier les filtres Tous, Films, Séries, Animes et la provenance affichée.
2. Contrôler les exclusions sur Radarr/Sonarr/Seerr et les historiques Plex/Quven avec des médias connus.
3. Couper provisoirement une API et vérifier l'absence de faux statut « non présent ».
4. Essayer séries complètes et animes : aucune demande de saison partielle ; confirmation obligatoire.
5. Contrôler Discovery musique, identités MusicBrainz, affiches Deezer, rejets des homonymes et artistes existants.
6. Valider le maintien des notifications Gotify, de Media Doctor, de Storage Optimizer, du Monitoring et de Theme Studio.
7. Vérifier les raisons de similarité et de genre, ainsi que le repli sur les tendances sans historique exploitable.
8. Vérifier les suggestions de collections, acteurs et réalisateurs : provenance explicite, identité TMDb exacte, absence de doublons et exclusion des médias connus.
9. Contrôler les affiches portrait, les détails de suggestion et les diagnostics anime, y compris lorsque la source ne fournit aucun résultat.
10. Vérifier Seerr avec un titre absent, un titre déjà demandé et une réponse sans `mediaInfo` : aucun envoi sans confirmation ; disponibilité inconnue si les preuves manquent.
11. Contrôler les affiches Quven dans Media Doctor et Monitoring, puis la persistance des paramètres après redémarrage.
12. Valider CI Rustfmt, Clippy, tests Rust/JS sur le SHA final avant toute fusion.

La recette sur une instance réelle reste obligatoire : les tests automatisés ne garantissent pas la couverture des données de chaque serveur.
