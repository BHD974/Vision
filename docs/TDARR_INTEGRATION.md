# Tdarr 0.6.2 — integration contract

Reference: user-exported OpenAPI 3.0.3, API v2, Tdarr 3.10.00 Free. Runtime response fixtures and license capabilities remain unverified.

## Security

Reuse NetworkPolicy, protected routes, encrypted settings and server-side credentials. Authentication header: x-api-key. Never expose upstream credentials, raw upstream errors or arbitrary proxy routes. No media filesystem access. No upstream mutations, even through GET. No automatic transcode, scan, restart, verdict, deletion or worker adjustment.

## Allowlist candidates

All upstream paths are relative to /api/v2. Enable only individually reviewed operations.

- GET /status: server version, OS, uptime, engine; public status alone does not prove authentication.
- GET /get-nodes: authenticated node map; worker schema requires real fixtures.
- GET /nodes/ready: readiness and reasons.
- POST /get-res-stats: process and OS resource information.
- POST /stats/query: fixed server-generated queries, at most 50 per batch; per-query status ok, pro_required, invalid or error. Never accept arbitrary upstream metrics from the browser.
- POST /stats/get-pies and /stats/get-streams: optional libraryId, generic response schema.
- POST /stats/get-space-saved, /stats/get-running-worker-hist, /stats/get-worker-verdict-hist: optional historical capabilities.
- GET /job-reports/{jobId}: validated identifier, bounded response, sanitized text only.
- POST /search-job-reports: bounded searchTerms.
- POST /get-db-statuses: generic status object.
- POST /auth-status: data.saU boolean; semantics of this flag require verification.

Mixed-purpose /cruddb and /client/{clientType} remain disabled until specific read-only payloads are verified. Never expose generic CRUD, user/key collections, arbitrary modes or client types. Node polling is deferred pending side-effect review.

## Normalization

Distinguish unavailable, forbidden, empty, stale and failed data. Never substitute zero for missing metrics. Use units returned by stats/query; do not assume bytes or timestamps. Do not infer GPU utilization, bit depth or queue progress from undocumented fields. Preserve source identifiers; no title-only cross-service matches. Reports may contain sensitive paths or command arguments; redact before display or omit when safe redaction is not established.

## Delivery

1. Configuration, authenticated probe, typed client.
2. Nodes, activity, libraries and queues where verified.
3. Native statistics and capability-aware analytics.
4. History and safe diagnostics.
5. Protected routes, native JS interface, hostile-input tests, Rust/JS/Docker CI and user acceptance on Free.

Cache in AppState, never hold locks over network I/O. Poll only active views; bound requests and coalesce concurrent refreshes. No license bypass. Visual redesign deferred. Merge, publish and deployment require separate approval.

## Tdarr Free — consolidation 0.6.2

Validation utilisateur sur serveur Tdarr 3.10.00 Free : version, un node enregistré, dispatch prêt, ressources OS/processus, métriques natives globales et staging fonctionnels. La licence Pro n'est pas utilisée.

Seules les métriques natives confirmées `totals.files`, `totals.transcodes`, `totals.healthChecks`, `totals.spaceSaved` et `live.staged` sont demandées à `stats/query`. Les métriques sur sept jours, taux de réussite, ratios, estimations, nombre de workers actifs et historiques ne sont plus interrogés. La route Vision de l'historique workers a été retirée.

`stats/get-pies` retourne huit catégories observées sur le serveur Free, mais seules leurs quantités sont interprétées de manière sûre ; aucune répartition par codec ou par bibliothèque n'est inférée. Les 15 entrées de diagnostic BDD sont techniques et ne sont pas affichées en supervision. Aucun champ brut potentiellement sensible n'est transmis au navigateur.

Le cache de statistiques est lié à la configuration et invalidé lors d'une modification. Les tests et la recette après consolidation restent nécessaires avant fusion ou publication. Les endpoints de bibliothèques, de files et de détails de nodes ne sont pas ajoutés sans schéma Free vérifié.

## Lecture par la passerelle

Avec la permission `tdarr`, `vision_tdarr` expose les ressources, le nombre de nœuds enregistrés, la disponibilité du dispatch et les cinq métriques natives mises en cache. Lire le statut de chaque métrique avant sa valeur. Une erreur de mesure ne prouve pas un échec de transcodage. Le nombre de fichiers en staging ne mesure ni les workers actifs ni le nombre total de tâches en attente.

Les champs `activeWorkers` et `fileErrors` restent nuls faute de données vérifiées. Une indisponibilité du dispatch ou des statistiques ne supprime pas les ressources observées.
Si l’unité de l’espace économisé est absente, ne pas convertir ni interpréter sa valeur en octets.

`processing.stagedFiles` restitue uniquement un nombre entier positif ou nul issu de `live.staged` avec statut `ok`. Lire `stagedStatus` pour connaître le statut de la mesure. La profondeur de file, les transcodages actifs et les fichiers en échec restent inconnus sans données dédiées.
