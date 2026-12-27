# Consulter la musique avec J.A.R.V.I.S.

Les outils nécessitent les permissions `mcp` et `libraries`. Ils sont disponibles via MCP et les routes REST génériques des outils.

1. Recherchez un artiste avec `vision_music_search`. Choisissez son identifiant Lidarr après vérification des homonymes.
2. Appelez `vision_music_albums` avec `{"artistId":42}`. Chaque page contient jusqu’à 25 albums, triés par identifiant local. Reprenez avec `offset` égal à `nextOffset` tant qu’il est renseigné.
3. Pour repérer les albums sans fichier connu de Lidarr, ajoutez `"files":"absent"`. La valeur `present` signifie qu’au moins un fichier est répertorié. La valeur `unknown` distingue les statistiques manquantes. La présence d’un fichier ne prouve pas que toutes les pistes sont disponibles.

Le résultat couvre les albums répertoriés par Lidarr. Une réponse vide ne permet pas de conclure que l’artiste n’a publié aucun album. Les lignes sans identifiant exploitable, en double ou associées à un autre artiste sont exclues et comptabilisées dans `skipped`. Le champ `alreadyAdded` de `vision_music_discovery` concerne l’artiste uniquement, même si la recherche portait sur un titre ou un album.


## Sorties et discographie

Avec la permission `libraries`, utiliser le `deezerArtistId` fourni par la découverte musicale pour appeler `vision_music_discography` avec par exemple `{"deezerArtistId":7,"offset":0}`. Deezer doit être activé. Suivre `nextOffset` pour les pages suivantes de 25 sorties. Les dates dépendent du fournisseur et la liste peut être incomplète.

Ajouter `lidarrArtistId` pour comparer les titres après vérification de l’identité de l’artiste via MusicBrainz. Si cette vérification échoue, consulter `artistComparison`. Un titre identique ne garantit ni la même édition ni la présence de fichiers. Une absence de correspondance ne prouve pas qu’un album manque.

## Écoutes personnelles

Avec `personal_history`, appeler `vision_music_history` avec `{"page":0}`. Seules les pistes du compte Plex configuré apparaissent. Une page source de 50 événements peut ne contenir aucune piste de ce compte. Continuer avec `nextPage` si disponible. La fin de lecture reste inconnue.

L’option `lidarr:true` exige aussi `libraries`. Le rapprochement local par nom ignore les homonymes et ne confirme jamais une identité. Cet outil ne transmet aucun historique à Deezer ou MusicBrainz.
