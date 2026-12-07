# Human Approval Center et MCP Bridge

Le Gateway et MCP sont désactivés par défaut. Activer MCP dans Options, puis créer une clé avec la permission mcp et les permissions de chaque outil. Utiliser POST /api/gateway/v1/mcp avec Authorization: Bearer <clé> et Content-Type: application/json. Transport HTTP JSON-RPC sans état, protocole 2025-03-26. Compatibilité client à valider.

Outils : vision_status (status), vision_integrations (integrations), vision_libraries (libraries), vision_analysis (intelligence), vision_context (context et permissions des sections), vision_propose (propose). Aucun outil de décision ou d'exécution.

POST /api/gateway/v1/actions/propose requiert propose. Champs kind, title, justification, consequences. Types : film_add, seerr_request, lidarr_artist, quality_review, storage_review. Expiration 24 h. Historique local human-approvals.json, maximum 2000 entrées. Les décisions administrateur restent inertes. L'interface affiche les 100 premières propositions, en attente en priorité. Aucun accès NAS, suppression ou téléchargement automatique.

Exemple de découverte MCP : {"jsonrpc":"2.0","id":1,"method":"tools/list"}.

### Transport MCP

Les clients natifs doivent omettre l’en-tête Origin. Les requêtes portant cet en-tête sont refusées. La compatibilité avec un client MCP réel reste à valider.

### Validation et conservation

À la limite de 2000 entrées, les décisions terminales les plus anciennes peuvent être retirées pour accueillir de nouvelles propositions ; les propositions en attente ne sont pas évincées. Si aucune place ne peut être libérée, la création est refusée.

Les tests automatisés couvrent l'initialisation, les permissions, le refus d'Origin, les notifications sans identifiant et le rejet des propositions en double. La recette avec un client MCP réel et les essais de redémarrage sur le serveur de production restent nécessaires.
