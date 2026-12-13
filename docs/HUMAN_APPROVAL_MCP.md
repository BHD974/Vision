# Human Approval Center et MCP Bridge

Le Gateway et MCP sont désactivés par défaut. Activer MCP dans Options, puis créer une clé avec la permission mcp et les permissions de chaque outil. Utiliser POST /api/gateway/v1/mcp avec Authorization: Bearer <clé> et Content-Type: application/json. Transport HTTP JSON-RPC sans état, protocole 2025-03-26. Compatibilité client à valider.

Le catalogue contient 42 outils MCP, filtrés selon les permissions de la clé. Utiliser tools/list pour découvrir les schémas autorisés. Aucun outil de décision ou d'exécution.

POST /api/gateway/v1/actions/propose requiert propose. Champs kind, title, justification, consequences. Types : film_add, seerr_request, lidarr_artist, quality_review, storage_review. Expiration 24 h. Historique local human-approvals.json, maximum 2000 entrées. Les décisions administrateur restent inertes jusqu'à une confirmation humaine distincte pour les actions prises en charge. L'interface affiche les 100 premières propositions, en attente en priorité. Aucun accès NAS, suppression ou téléchargement automatique.

Exemple de découverte MCP : {"jsonrpc":"2.0","id":1,"method":"tools/list"}.

### Transport MCP

Les clients natifs doivent omettre l’en-tête Origin. Les requêtes portant cet en-tête sont refusées. La compatibilité avec un client MCP réel reste à valider.

### Validation et conservation

À la limite de 2000 entrées, les décisions terminales les plus anciennes peuvent être retirées pour accueillir de nouvelles propositions ; les propositions en attente ne sont pas évincées. Si aucune place ne peut être libérée, la création est refusée.

Les tests automatisés couvrent l'initialisation, les permissions, le refus d'Origin, les notifications sans identifiant et le rejet des propositions en double. La recette avec un client MCP réel et les essais de redémarrage sur le serveur de production restent nécessaires.

### Separate human Seerr execution (1.5.0)

Approval alone remains inert. A fresh approved typed Seerr proposal can be prepared in the authenticated dashboard using the existing Seerr confirmation dialog. The session-protected POST /api/approvals/:id/execute-seerr requires explicit account confirmation, matching TMDb identity, standard (non-4K) format and explicit server/root folder. Seerr rechecks availability, account and destination before sending a full-media request. No Gateway or MCP execution tool exists.

The attempt marker is persisted before dispatch. A verified request ID yields submitted; any error after the marker yields outcome_unknown. No automatic replay is permitted, including another proposal for the same typed target. Attempted records are retained; at capacity the inbox can refuse new proposals. This conservative policy requires manual investigation in Seerr and has no automatic reconciliation/reset. Other proposal kinds remain review-only except for the human ARR additions described below. Real integration tests remain pending.

### Human Radarr/Sonarr execution (1.5.1)

Approved typed film and series proposals can be inspected in the authenticated dashboard. Select a root folder and quality profile, validate the canonical media identity, then explicitly confirm the addition. The session-only execution endpoint rechecks identity, destination, origin permissions, expiry and previous attempts before dispatch. Radarr uses TMDb IDs; Sonarr uses TVDB IDs. Additions are monitored but do not initiate an immediate search. Sonarr uses season folders and monitors all seasons. An attempt is persisted before dispatch; an uncertain result blocks automatic replay. Verify the configured ARR instance manually before taking further action. Gateway keys cannot execute this endpoint. Live provider acceptance remains to be tested.
