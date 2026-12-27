# Recherche de séries

Avec la permission `libraries`, appeler `vision_search_media` avec par exemple `{"mediaType":"series","query":"Example","year":2024}`.

La recherche locale interroge le catalogue Sonarr sans demander la liste des dossiers racines. Elle utilise le titre principal, le titre original si disponible, le titre de tri et jusqu’à 50 alias non vides renvoyés par Sonarr. Un alias peut être une chaîne ou un objet avec un champ `title`. Aucune traduction externe n’est demandée.

Pour distinguer les adaptations, préciser l’année ou utiliser un identifiant exact comme `tvdb:123`. Si plusieurs séries correspondent, confirmer l’identité avant de demander les détails.

## Films et nouvelles adaptations

Avec `mediaType` réglé sur `movie`, la recherche simple lit le catalogue Radarr sans demander les dossiers racines ni calculer les diagnostics de stockage. La recherche détaillée conserve le catalogue complet pour les objectifs qualité.

Les deux services prennent en compte jusqu’à 50 alias distincts par œuvre, sous forme de texte ou d’objets. Un même alias peut désigner plusieurs adaptations. Vérifier `requiresDisambiguation` et préciser l’année ou un identifiant externe avant de choisir.
