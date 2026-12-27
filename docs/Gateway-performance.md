# Délais et résultats partiels de la passerelle

## Recherches de versions

Pour `vision_arr_release_candidates`, les lectures simultanées d’un même assistant sur la même cible ARR partagent la recherche.
Un changement d’URL ou de clé du fournisseur invalide cette réutilisation.
La passerelle limite les recherches actives à deux et conserve au plus douze entrées en mémoire.

Après cinq secondes d’attente, `availability: pending` indique que le fournisseur travaille encore.
Répéter les mêmes arguments après `retryAfterSeconds`.
La recherche en cours peut continuer si le client ferme la connexion.
Elle dispose de 60 secondes au total.
Ne jamais interpréter une attente comme une liste vide.

Un résultat projeté peut être réutilisé pendant 45 secondes, une indisponibilité pendant trois secondes.
`sharedRead` indique une lecture partagée ou réutilisée.
`resultAgeMs` mesure son âge après réception et `searchDurationMs` sa durée côté Vision.
`busy` indique une saturation et `timeout` un dépassement de délai.

Les résultats servent uniquement à la consultation. Ils ne contiennent aucune autorisation de téléchargement. Les opérations manuelles de téléchargement conservent leurs vérifications indépendantes et ne consultent pas ce cache.

## Découverte et recherche locale

Discovery consacre au plus cinq secondes aux premières lectures après initialisation du client.
L’enrichissement partage une échéance globale de neuf secondes à partir du même départ.
Les recommandations sont lues par groupes de trois.
La passerelle applique également une limite extérieure de 14 secondes.

Une page déjà lue reste exploitable si la suivante échoue. Lire `catalogCoverage`, `trendsComplete`, `recommendationsComplete` et `deadlineReached`. Ces indicateurs décrivent le parcours borné des sources. Ils ne garantissent pas la couverture de tout le catalogue distant.

La recherche locale partage douze secondes entre catalogue, détails et éventuel repli Seerr. Une réponse partielle conserve les correspondances valides. Une erreur de détail ne constitue pas une preuve d’absence.

## Mesures administrateur

Le champ `metrics.byTool` de l’activité Gateway regroupe la fenêtre des 512 derniers appels en mémoire. Les valeurs `p50Ms` et `p95Ms` donnent les rangs arrondis au supérieur, avec le maximum et les effectifs par état. Les arguments et réponses ne sont pas conservés dans ces mesures.

Une réponse sans champ de disponibilité reconnu est classée `unspecified`.
Une erreur de protocole ou d’outil est comptée dans `errors`.
Les appels en attente sont comptés à part.
Les durées par appel ne mesurent pas le temps total entre le premier appel et l’obtention d’un résultat exploitable.

Pour comparer deux versions, employer les mêmes recherches et distinguer les lectures fraîches des réponses réutilisées. Relever les délais et la couverture. Un délai plus court avec une erreur ou une réponse incomplète ne suffit pas à démontrer une amélioration.
