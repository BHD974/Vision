# Passerelle MCP de Vision

Utilisez une clé dédiée à chaque assistant. Dans les réglages J.A.R.V.I.S., activez la passerelle et MCP, puis accordez le périmètre MCP et les seules permissions métier nécessaires. Le diagnostic se consulte dans les réglages administrateur, avec les mesures d’activité. Actualisez la vue après un essai.

## Interpréter le diagnostic

- **Version commune** signifie que Vision a produit une réponse compatible avec la version demandée. Vérifiez ensuite que le client termine l’initialisation et découvre ses outils.
- **Contre-proposition** signifie que le client doit accepter la version proposée ou interrompre la connexion. La dernière version commune peut dater d’une tentative antérieure avec la même clé.
- **Version invalide** indique une date absente, mal formée ou impossible. Vérifiez aussi les informations du client et ses capacités.
- Le nombre d’outils correspond aux permissions lors de la tentative. Après un changement de droits, relancez la découverte.
- Une tentative est enregistrée par clé active, dans une fenêtre de 24 heures, avec au plus 16 entrées en mémoire. Un redémarrage efface ces données. Seuls des noms de logiciels reconnus et des versions numériques courtes sont affichés. Les requêtes rejetées avant le traitement de l’initialisation, notamment les échecs d’authentification, ne sont pas incluses.

## Contrat HTTP

Envoyez des requêtes JSON-RPC 2.0 par POST à `/api/gateway/v1/mcp` avec une authentification Bearer, un corps `application/json` et un en-tête Accept incluant `application/json` et `text/event-stream`. Vision répond en JSON sans session persistante. Les clients natifs ne doivent pas transmettre Origin ou Referer.

1. Envoyez `initialize` avec un identifiant entier ou texte, `protocolVersion`, `capabilities` et `clientInfo` avec nom et version. Les révisions `2025-03-26`, `2025-06-18` et `2025-11-25` sont proposées pour le profil outils avec clé Bearer préconfigurée. Une date inconnue reçoit `2025-11-25` en retour. La découverte OAuth et les flux SSE ne sont pas fournis.
2. Après accord, envoyez `notifications/initialized` sans identifiant. Une notification acceptée reçoit HTTP 202 sans corps. Vision ne promet pas d’interrompre une opération à réception d’une notification d’annulation.
3. Vérifiez `ping`, puis `tools/list`. Le catalogue filtré tient sur une page. Les curseurs inconnus sont refusés. Les ressources et modèles de ressources ne sont pas annoncés et leur consultation retourne -32601.
4. Si la permission de statut est accordée, testez `tools/call` avec `vision_status` et un objet d’arguments vide. Aucun accès à une action supplémentaire ne découle de la négociation.

Les requêtes GET authentifiées reçoivent HTTP 405. Un POST qui exclut le JSON reçoit HTTP 406. Pour les appels suivants, un en-tête MCP-Protocol-Version absent est toléré pour les clients historiques. Un en-tête dupliqué ou non pris en charge produit HTTP 400. Le protocole de juillet 2026 avec métadonnées de version par requête n’est pas pris en charge. Ces requêtes reçoivent HTTP 400 avant tout appel d’outil. Un client compatible avec les deux générations peut reprendre avec `initialize`.

## Reconnexion et permissions

Un client compatible avec les deux générations peut essayer la découverte de juillet 2026, constater le refus HTTP 400, puis ouvrir une nouvelle négociation avec `initialize`. Vision ne déclare aucune prise en charge native de juillet 2026.

Après reconnexion, renvoyez la clé et la révision négociée. Deux clients peuvent employer le même identifiant JSON-RPC sans partager leurs droits. Un outil interdit et un nom inconnu renvoient la même erreur. Vérifiez le catalogue de la clé active avant de demander des permissions supplémentaires.

Le nom du logiciel et sa version doivent être des chaînes non vides sans caractère de contrôle. Les métadonnées `_meta` facultatives des requêtes doivent être un objet.
