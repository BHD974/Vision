# Mind Stone · 0.7.0 Intelligence Core

## Architecture initiale

Le moteur est une couche métier Rust déterministe et pure sous `src/domain/intelligence.rs`. Il ne possède ni client HTTP, ni accès aux fichiers médias ou au NAS. Les handlers HTTP protégés et les adaptateurs des intégrations lui fourniront uniquement des preuves déjà assainies.

Le moteur existant Media Doctor reste propriétaire de ses diagnostics, Storage Optimizer de ses inventaires, les objectifs existants de leur comparaison de qualité et le Download Center de la corrélation des identités. Mind Stone doit **consommer** ces résultats, pas dupliquer leurs règles.

## Contrat versionné à étendre

- `Source` : provenance explicite, sans URL amont ni secret.
- `Availability` : confirmed / partial / unknown / unavailable.
- `Evidence` : source et identifiant natif vérifié, jamais titre utilisé comme identité.
- `Finding` : code stable, catégorie, gravité, confiance et références de preuve.
- `Report` : sources, observations bornées, nombre total, nombre omis, statut incomplet.

La confiance représente la qualité des preuves, pas une probabilité calculée. Un rapport vide avec des sources non confirmées ne signifie pas « aucune anomalie ». Les identités incompatibles ou les preuves partielles ne deviennent jamais des rapprochements certains.

## Étapes du cycle

1. **0.7.0** : solidifier les contrats, adaptateurs en lecture seule, API protégée et première synthèse Vision, avec tests de concurrence et sécurité.
2. **0.7.1** : recommandations expliquées, non exécutables.
3. **0.7.2** : priorités reproductibles et justifiées.
4. **0.7.3–0.7.5** : intelligence qualité, stockage et corrélations vérifiées.
5. **0.7.6–0.7.7** : tableau de bord et stabilisation.

La disponibilité des API Plex, Quven, Tdarr Free et RDT-Client ne doit jamais être supposée. Smart Refresh centralise la fraîcheur. Aucune requête amont supplémentaire ne doit être introduite sans audit du coût.

## Invariants

Aucune action automatique (grab, upgrade, import, transcodage, suppression), aucune écriture sur les médias, aucun accès direct au NAS, aucun LLM ni service d'IA payant. Aucune fusion et aucune publication sans décision explicite de Tony.

## Vérifications attendues

Tests unitaires sur sources manquantes, invalides ou contradictoires, preuve absente, quotas, stabilité des sorties, séparation des sources, sessions, concurrence et absence de fuite. `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked --all-targets` et tests JavaScript.

## Lot groupé API protégée + adaptateurs + tests

- Route GET privée `/api/intelligence/summary` : lectures Radarr/Sonarr à la demande, à partir des handlers existants, sans lecture directe du NAS ni modification de médias.
- Les diagnostics Radarr Media Doctor et les fichiers à examiner du Storage Optimizer sont repris depuis les projections existantes ; les scans Sonarr `episodefile` ne sont **pas** relancés.
- La couverture Plex/Quven/Tdarr/RDT reste inconnue ; les outils Media Doctor et Storage Optimizer ne sont que partiellement inspectés. Les observations bornées ont leur provenance et leur niveau de confiance.
- L'intégration graphique Vision et le contrôle de rafraîchissement sont l'étape suivante après validation de la CI sur le SHA exact. Pas de collecte périodique.

## Robustesse des preuves

L'analyse dégrade explicitement la confiance des preuves tronquées ou devenues indisponibles en fin de calcul. Les sections de diagnostics et de stockage présentes mais malformées sont signalées comme partielles, avec compteur d'observations omises. Les tests vérifient la stabilité à entrées identiques, les sources contradictoires et le maintien des quotas.

## Incomplétude et quotas

Une observation non vérifiée invalide le statut de rapport complet, même lorsque toutes les sources explicitement enregistrées sont disponibles. Le navigateur ne peut pas afficher une couverture confirmée si l'une des huit sources est absente. La projection ignore sans erreur les observations malformées tout en conservant leur nombre comme omis. Le moteur limite à 500 observations affichables et à 8 preuves par observation, même sur 20 000 entrées.

## Gestion des requêtes navigateur

L'accueil déclenche une analyse via son contrôleur dédié ; Smart Refresh ne double pas cette lecture. Une seule analyse est permise à la fois, avec une fraîcheur de cinq minutes entre analyses automatiques. Une déconnexion annule le chargement en cours, invalide son ticket et purge immédiatement les données sensibles. Le délai réseau du navigateur est borné à trente secondes.

## Validation côté Vision

Le navigateur accepte seulement les codes d'observation connus, les niveaux de confiance explicites et des preuves composées d'identifiants natifs entiers strictement positifs. Les entrées invalides sont omises de l'affichage et comptabilisées sans jamais transformer le rapport en succès. Les champs amont ne sont pas interpolés comme du HTML.

## Concurrence et intégrité de la projection

Douze lectures concurrentes de l'API protégée sans intégrations configurées doivent rester déterministes et ne pas écrire d'état. Vision marque comme incomplets les compteurs incompatibles, rejette les preuves vides et limite celles qui excèdent huit références. Ce test ne remplace pas la recette avec Radarr/Sonarr réels.

## Validation des métadonnées d'observation

Vision exige une disponibilité et une gravité explicites pour chaque observation. Le niveau de confiance affiché ne peut pas être plus fort que la disponibilité de l'observation et de toutes ses sources de preuve. Un rapport contradictoire conserve son état incomplet et son comptage de preuves.

## Contrôle d'intégrité des diagnostics

La disponibilité Sonarr est enregistrée indépendamment du succès de Radarr, sans inventer d'observation Sonarr. Les diagnostics Radarr dont `totalFindings` est inférieur au nombre d'entrées signalent une incohérence, au lieu de laisser supposer une analyse complète. Aucun nouvel appel amont n'est effectué.

## Diagnostics sans compteurs fiables

Une section `diagnostics` présente ne suffit pas à établir un résultat complet : `totalFindings` doit être un entier non négatif au moins égal au nombre d'entrées livrées. Une valeur absente, mal typée ou contradictoire augmente le compteur des observations sans détail et maintient le rapport incomplet. Le traitement des grands totaux reste borné en mémoire.

## État complet côté navigateur

Même si une réponse affirme `incomplete: false`, Vision conserve l'état incomplet dès qu'une observation est explicitement non vérifiée ou que `totalFindings` ne correspond pas à la somme des entrées détaillées et omises. Ce contrôle supplémentaire ne modifie aucune donnée amont.

## Recette avant fusion

La fiche de validation manuelle est disponible dans `docs/INTELLIGENCE_RECETTE.md`. Elle décrit la couverture réelle des intégrations et les tests à effectuer avant toute fusion.

## Identifiants absents dans les diagnostics

Un diagnostic sans `mediaId` strictement positif ne produit plus d'observation sans preuve. Il reste comptabilisé parmi les observations sans détail et le rapport conserve son état incomplet ; aucune identité n'est reconstruite à partir du titre.
