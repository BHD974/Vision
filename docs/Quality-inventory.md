# Inventaire qualité

Avec les permissions MCP et libraries, appelez `vision_quality_inventory` par MCP ou par la route générique des outils REST. Les lectures utilisent les métadonnées Radarr. Vision ne lit aucun fichier sur disque.

```json
{"codec":"nonAv1","french":"absent","offset":0}
```

Les filtres se cumulent. Omettez un champ pour accepter toutes ses valeurs.

- `codec` accepte av1, nonAv1 ou unknown. Un codec inconnu ne compte pas comme un codec différent d’AV1.
- `french` et `multi` acceptent present, absent ou unknown. Une langue française identifiée ne permet pas de déduire la variante du doublage ou la langue originale.
- `objective` accepte satisfied, upgrade, unconfigured ou unknown. Le score et son plafond proviennent des objectifs du film après héritage. Une valeur nulle indique une évaluation indisponible.

La page examine au plus 200 films avec fichier et identifiant valide, triés par identifiant Radarr, et renvoie au plus 50 correspondances. Réutilisez `nextOffset` comme `offset` avec les mêmes filtres, même après une page vide. Arrêtez à null ou en cas d’indisponibilité. Le catalogue est relu à chaque appel et peut changer entre deux pages. `totalFiles` compte les films admissibles avant filtrage.

Pour Sonarr, utilisez `vision_series_details` avec seriesId et éventuellement season. Les épisodes référencent les métadonnées des fichiers de leur propre série. Un fichier nul indique qu’aucune fiche technique n’a pu être associée. Consultez aussi hasFile et episodeFilesAvailable.

## Parcourir Sonarr

Passez `source` à `sonarr` pour parcourir les séries dans l’ordre des identifiants. Chaque appel traite une série, avec 200 épisodes inspectés et 50 correspondances au maximum. Pour une seule série, indiquez `seriesId` dès le premier appel. Sinon, commencez sans identifiant ni décalage. Conservez source et filtres et remplacez les paramètres de pagination par les champs de `nextPage` à chaque appel, jusqu’à null. Une série indisponible doit être signalée et peut être réessayée par son identifiant.

Le résultat compte les épisodes avec fichier. Plusieurs épisodes peuvent partager un même fileId. Un statut partial signale des fiches de fichier manquantes sur la page, même si les filtres ont exclu ces épisodes. Les objectifs intègrent les réglages de bibliothèque, de série, de saison et d’épisode.

## Filtres communs à Radarr et Sonarr

- `minScore` et `maxScore` sont des bornes entières inclusives de 0 à 100 sur le pourcentage de critères satisfaits. Toute borne exclut les scores inconnus. `scoreSource` indique le calcul Vision sur les objectifs hérités. `maximum` inclut les critères encore inconnus.
- `language` recherche un code reconnu dans les pistes audio (fr, en, ja, es, de, it, ko ou zh).
- `vff`, `vfq` et `originalVersion` acceptent present, unknown ou absent. Seules les mentions explicites VFF, VFQ et VO dans les langues audio constituent des indices positifs. Sans mention, la variante reste inconnue et ne correspond jamais à absent.
- La source `arrMediaInfo` désigne les métadonnées fournies par ARR. Les noms de fichiers ne sont pas analysés. VO sans code de langue laisse la langue indéterminée.

Exemple pour les épisodes ayant une mention VFF et un score connu inférieur à 60.

```json
{"source":"sonarr","vff":"present","maxScore":59}
```
