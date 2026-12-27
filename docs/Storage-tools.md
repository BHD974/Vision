# Capacité des volumes

Avec la permission `storage`, appeler `vision_storage` sans paramètre. Les champs historiques de premier niveau décrivent toujours les fichiers Radarr. Leur taille logique peut différer de l’espace occupé sur le disque.

La section `capacity.sources` contient les résultats indépendants de Radarr et Sonarr (`/api/v3/diskspace`) et de Lidarr (`/api/v1/diskspace`). Chaque appel est limité à 12 secondes. Le champ `receivedAtUnix` indique la réception en secondes UTC. L’âge de la mesure dans le service reste inconnu.

Chaque volume fournit sa capacité, son espace libre, son occupation en octets et son pourcentage libre. Une valeur libre nulle signale un volume plein. Les mesures incohérentes et les entrées au-delà de 128 par service sont comptées dans `skipped`. Un service indisponible ne signifie jamais qu’il reste zéro octet.

Les numéros de volumes valent uniquement pour la réponse courante. Vision masque les chemins et libellés. Une capacité identique ailleurs (`sameCapacityElsewhere`) peut correspondre à un montage partagé ou à deux disques de même taille. Ne pas additionner ces mesures. Aucun total physique ni délai avant saturation ne peut être déduit de cet instantané seul.

## Tendance par montage

`sameReadingElsewhere` indique une autre observation de capacité et d’espace libre identiques dans cette réponse. Même dans ce cas, deux services peuvent décrire des disques différents. Vision ne fusionne aucune mesure et ne calcule aucun total physique.

Chaque consultation alimente un historique local, sans collecte en arrière-plan. Vision conserve au plus huit mesures par montage et 384 montages. Une empreinte SHA-256 du service, de son URL et du chemin sert de clé interne. Le fichier ne contient ni chemin, ni URL, ni jeton en clair.

Une mesure est retenue au plus une fois par 24 heures hors réinitialisation. Un intervalle supérieur à sept jours, une capacité différente ou une hausse de l’espace libre recommence la série. Les montages sans chemin ou ambigus ne produisent pas de tendance.

Après quatre mesures, si l’espace libre décroît à chaque intervalle et si le débit maximal ne dépasse pas le double du débit minimal, `forecast.status` vaut `conditional`. Les deux durées en jours divisent l’espace libre actuel par les débits observés le plus rapide et le plus lent.

Cette fourchette suppose que ces rythmes se maintiennent. Elle ne garantit aucune date. Un remplacement de disque au même chemin et à capacité égale peut passer inaperçu. Le champ `forecastAvailable` indique qu’au moins un montage dispose d’une estimation.

`historyStorage` indique la persistance des relevés. Si le fichier est illisible, Vision garde les mesures instantanées sans écraser l’historique.
