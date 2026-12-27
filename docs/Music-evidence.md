# Recherche musicale en lecture seule

Avec la permission `libraries`, utilisez `vision_music_search` avec `query` pour parcourir les artistes locaux. Les noms exacts passent en premier. Vérifiez `exactNameCount` avant de sélectionner un homonyme. Utilisez l’identifiant Lidarr, jamais le rang du résultat.

Appelez ensuite `vision_music_albums` avec `artistId`. Le filtre facultatif `query` recherche un fragment du titre sans distinction de casse. Les filtres `files` et `coverage` se cumulent avant pagination. Conservez les critères et recopiez `nextOffset` dans `offset` jusqu’à null. Les pages contiennent au plus 20 artistes ou 25 albums.

| coverage | Interprétation |
|---|---|
| noFiles | Lidarr déclare zéro fichier. |
| belowTotal | Le nombre de fichiers est inférieur au nombre de pistes annoncé. |
| equalTotal | Les deux compteurs concordent. |
| aboveTotal | Il y a plus de fichiers que de pistes annoncées. |
| unknown | Les compteurs ne permettent pas la comparaison. |

Ces compteurs ne vérifient ni les pistes individuelles, ni la qualité audio, ni l’édition. Un titre absent de Lidarr peut aussi être classé sous un autre nom.

## Discographie externe

`vision_music_discography` prend un `deezerArtistId` et éventuellement un `lidarrArtistId`. La comparaison requiert un lien MusicBrainz unique et cohérent. Un titre identique fournit seulement une piste de rapprochement. Les variantes d’édition reconnues, les types incompatibles et les homonymes ne reçoivent aucun compteur local.

Suivez `nextOffset`. Si `paginationBlocked` vaut true, signalez une couverture partielle. Aucun résultat de cette comparaison ne prouve à lui seul qu’un album manque.

## Écoutes

`vision_music_history` nécessite `personal_history`. L’option `lidarr` nécessite aussi `libraries` et rapproche les noms d’artistes localement. Un nom unique ne prouve pas l’identité. Ne transmettez pas les écoutes à un fournisseur externe.

Une page vide peut être suivie d’autres lectures. Suivez `nextPage` ou réessayez `retryPage` si la réponse Plex est incohérente. L’état de fin de lecture reste inconnu.
