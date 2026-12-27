# Diagnostic Gotify

Avec la permission `integrations`, appeler `vision_gotify` avec un objet vide. La lecture utilise le journal local des événements ARR et les mêmes compteurs que la vue d’administration. Elle ne contacte pas Gotify et ne déclenche aucun envoi.

- `configured` indique si une connexion est enregistrée. `enabled` indique si la collecte et l’envoi sont activés dans les préférences.
- `collector` et `sources` décrivent le dernier passage du collecteur. Une erreur de collecte ne prouve pas une erreur d’envoi.
- `counts` compte les événements conservés. Plusieurs événements peuvent partager un même message. `serverAccepted` signifie que Vision a reçu une réponse de succès de Gotify. La réception sur chaque appareil reste inconnue.
- `uncertain` inclut les envois sans confirmation persistée. Ne pas les renvoyer automatiquement.
- `history` présente jusqu’à 25 résultats par source, classés par identifiant d’événement décroissant. Le journal ARR ne conserve pas la date d’envoi. Ne pas déduire une chronologie entre services. Un journal absent ou vide ne prouve pas qu’aucune notification n’a été envoyée.

Les titres, identifiants, messages, curseurs et textes d’erreur bruts restent privés. Les tests manuels et les alertes hors du collecteur ARR ne figurent pas dans ces compteurs.

## Présentation des imports

Les notifications utilisent un saut de ligne par champ, y compris en Markdown avec affiche. L’année fournie par le service est ajoutée une seule fois en fin de titre. Vision traduit les genres vidéo anglais reconnus dans la langue des notifications et conserve les termes personnalisés. Le codec VC-1 est reconnu dans les métadonnées du fichier.

Les affiches compactes sont émises sous forme d'images Markdown simples, suivies d'un lien distinct vers l'original. Les chemins publics reconnus de TMDB, TVDB et Cover Art Archive restent autorisés en HTTPS uniquement. Un chemin public sans miniature reconnue devient un lien; une URL non autorisée est omise. Aucun téléchargement d'image côté Vision, HTML ou CSS ajouté. Les synopsis ARR (films, séries et anime) sont limités à 700 caractères Unicode, avec une ellipse à la frontière d'un mot si nécessaire.

La cible de recette est un gabarit maximal de 500 × 750 pour une affiche verticale, avec proportions conservées. Pour rapprocher les tailles natives, Vision demande TMDB w342 (environ 342 × 513 pour un poster 2:3), conserve les tailles TMDB plus petites, TVDB _t (miniature native, typiquement 340 × 500) et Cover Art Archive 250 (pochette carrée). Ce choix conservateur n'agrandit pas les miniatures déjà petites. Les dimensions effectives dépendent des fournisseurs; le Markdown Gotify ne garantit pas une taille d'affichage maximale ni une limite absolue sur les pixels d'une image distante. Aucun proxy public ni nouveau service de redimensionnement n'est introduit. Le synopsis reste inchangé.

### Recette client (séparée de la CI)

Dans un environnement de recette autorisé, utiliser les aperçus manuels film, série et anime et un import musical contrôlé. Vérifier le texte complet, la miniature proportionnelle, le lien original et le regroupement des épisodes sur le Web et sur le client iOS utilisé. Relever le nom et la version du client, le type d'image et le résultat. Vérifier que la désactivation des affiches conserve le texte, et qu'une URL non reconnue ne crée pas d'image. Ne pas renvoyer automatiquement les notifications incertaines. Les tests de payload et la réponse Gotify ne certifient pas le rendu iOS.

## Attente du codec vidéo

La propriété facultative `tdarr` des catégories est désactivée par défaut. Exemple de configuration du serveur pour les notifications de films et d’épisodes uniquement.

```json
{"enabled":true,"codecs":["AV1","H265"],"hours":12,"expiry":"warn"}
```

Codes acceptés : AV1, H265, H264, VP9, MPEG-2 et VC-1. Le délai démarre à la date d’import ARR. Choisir 1, 6, 12, 24, 48 ou 72 heures, ou `null` pour une attente illimitée. À expiration, `send` autorise l’envoi normal, `warn` ajoute un avertissement et `wait` maintient l’attente.

Vision vérifie les métadonnées du fichier actuellement associé par Radarr ou Sonarr. Un codec inconnu ne confirme jamais la conformité. Les délais de catégorie restent applicables. La file et le curseur de vérification sont persistés. Le contrôle est ignoré sans intégration Tdarr. Aucun travail Tdarr n’est créé.

Dans Réglages > Notifications, le bloc Tdarr apparaît lorsqu’une connexion Tdarr est configurée.
Cocher l’attente, choisir un ou plusieurs codecs et enregistrer avec les catégories.
Pour attendre ensemble les épisodes déjà en file, activer le regroupement par saison (`groupSeason`).
Les séries sont distinguées par leur identifiant Sonarr et les saisons par leur numéro.
Le contrôle commun couvre jusqu’à 40 épisodes connus par groupe.
L’envoi reste limité à 20 éléments par passage et peut produire plusieurs messages selon les réglages.
Les éléments restants sont revérifiés au passage suivant.
Le délai maximal de chaque import reste prioritaire.
Les épisodes non encore importés ne sont pas pris en compte.

Vision vérifie au plus 40 fichiers par passage. Si un groupe ne tient plus dans ce budget, il passe en priorité au prochain cycle. Un service lent ou indisponible peut prolonger l’attente. Lorsqu’un envoi est autorisé à expiration sans accès au fichier courant, la notification identifie les anciennes métadonnées comme les dernières connues. Elles ne prouvent pas la conformité du fichier actuel.

Avec l’attente de codec active et un délai de catégorie positif, un import et son amélioration reçus dans la même fenêtre partagent une notification d’amélioration. Une amélioration arrivée après la fenêtre conserve sa propre notification. Les événements déjà livrés restent exclus lors des collectes suivantes.

Les vérifications sont lancées par groupes de cinq au maximum.
Un groupe de vingt épisodes peut ainsi être vérifié en quatre vagues.
Chaque vague reçoit une part du temps restant, avec un maximum de trois secondes par fichier et douze secondes par passage.
Les vagues rapides laissent plus de temps aux suivantes.
Un changement de catégorie détecté après les contrôles reporte l’envoi.
Une réponse absente ou tardive ne confirme aucun codec.
Si la langue des notifications change pendant l’attente, Vision reconnaît les champs techniques des cinq langues pour éviter de juxtaposer un ancien codec et le nouveau.

Après une attente, la vérification d’un épisode ne confirme pas à elle seule que la saison entière est encore complète. Vision identifie donc le statut de saison conservé comme historique et le retire si le fichier de l’épisode est indisponible.

Dans chaque source de `history`, `retainedEvents` compte tous les événements valides conservés et `serverAcceptedEvents` ceux acceptés par Gotify, même au-delà des 25 résultats affichés. Plusieurs événements peuvent partager un message. La réception sur appareil reste inconnue.
