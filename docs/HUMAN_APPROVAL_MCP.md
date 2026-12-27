# Human Approval Center et MCP Bridge

Le Gateway et MCP sont désactivés par défaut. Activer MCP dans l'onglet JARVIS, puis créer une clé avec la permission mcp et les permissions de chaque outil. Utiliser POST /api/gateway/v1/mcp avec Authorization: Bearer <clé> et Content-Type: application/json. Transport HTTP JSON-RPC sans état, versions 2025-11-25, 2025-06-18 et 2025-03-26. Compatibilité client à valider.

Le catalogue des outils MCP est filtré selon les permissions de la clé. La liste exacte est fournie par tools/list. Utiliser tools/list pour découvrir les schémas autorisés. Aucun outil MCP ne prend une décision humaine. Les opérations déléguées explicitement autorisées utilisent uniquement `vision_operation_confirmation` (voir Operational-confirmation-contract.md). Les grabs et autres opérations non déléguées restent soumis à une confirmation humaine dans Vision.

POST /api/gateway/v1/actions/propose requiert propose. Champs kind, title, justification, consequences. Types : film_add, seerr_request, lidarr_artist, quality_review, storage_review. Expiration 24 h. Historique local human-approvals.json, maximum 2000 entrées. Les décisions administrateur restent inertes jusqu'à une confirmation humaine distincte pour les actions prises en charge. L'interface affiche les opérations par pages de 100, avec les résultats incertains en priorité, puis les propositions en attente. Les filtres permettent de retrouver les résultats incertains, les propositions en attente et les envois confirmés. Un lien de proposition sélectionne son entrée sans autoriser une action. Aucun accès NAS, suppression ou téléchargement automatique.

Exemple de découverte MCP : {"jsonrpc":"2.0","id":1,"method":"tools/list"}.

### Transport MCP

Les clients natifs doivent omettre l’en-tête Origin. Les requêtes portant cet en-tête sont refusées. La compatibilité avec un client MCP réel reste à valider.

### Operational tracking

The session-only inbox retains its raw proposal records and additionally returns
a `tracking` object keyed by proposal ID. Each entry contains the same execution
state and advisory next step used by the assistant-facing tracking contract.
The interface displays the attempt timestamp and provider-specific outcome.
A submission is not proof of completed import, download or media availability.
An unknown result must remain blocked against replay; these views do not
perform a provider mutation or reset an attempt.

### Validation et conservation

À la limite de 2000 entrées, les décisions terminales les plus anciennes peuvent être retirées pour accueillir de nouvelles propositions ; les propositions en attente ne sont pas évincées. Si aucune place ne peut être libérée, la création est refusée.

Les tests automatisés couvrent l'initialisation, les permissions, le refus d'Origin, les notifications sans identifiant et le rejet des propositions en double. La recette avec un client MCP réel et les essais de redémarrage sur le serveur de production restent nécessaires.

### Separate human Seerr execution (1.5.0)

Approval alone remains inert. A fresh approved typed Seerr proposal can be prepared in the authenticated dashboard using the existing Seerr confirmation dialog. The session-protected POST /api/approvals/:id/execute-seerr requires explicit account confirmation, matching TMDb identity, standard (non-4K) format and explicit server/root folder. Seerr rechecks availability, account and destination before sending the selected request. Delegated requests use the separate confirmation contract and require explicit series seasons.

The attempt marker is persisted before dispatch. A verified request ID yields submitted; any error after the marker yields outcome_unknown. No automatic replay is permitted, including another proposal for the same typed target. Attempted records are retained; at capacity the inbox can refuse new proposals. This conservative policy requires manual investigation in Seerr and has no automatic reconciliation/reset. Other proposal kinds remain review-only except for the human ARR additions described below. Real integration tests remain pending.

### Human Radarr/Sonarr execution (1.5.1)

Approved typed film and series proposals can be inspected in the authenticated dashboard. Select a root folder and quality profile, validate the canonical media identity, then explicitly confirm the addition. The session-only execution endpoint rechecks identity, destination, origin permissions, expiry and previous attempts before dispatch. Radarr uses TMDb IDs; Sonarr uses TVDB IDs. Additions are monitored but do not initiate an immediate search. Sonarr uses season folders and monitors all seasons. An attempt is persisted before dispatch; an uncertain result blocks automatic replay. Verify the configured ARR instance manually before taking further action. Gateway keys cannot execute this endpoint. Live provider acceptance remains to be tested.

### Exact ARR quality review

Use `vision_propose` with kind `quality_review`, the usual title, justification and consequences, and a `release` object containing the exact arguments of `vision_arr_release_candidates` including `selectionRef`. Omit `target`. This requires both libraries and propose. The same payload works on the Gateway proposal route.
Vision compares a bounded ARR observation, replaces the proposed display title and consequences, and stores the typed selection in the existing inbox. If the read is pending, wait for the candidate check to complete before proposing. No substitute is allowed. A human review decision does not dispatch a download.

### Download Station session controls

Only a Vision administrator session can use these two POST endpoints. Assistant keys remain read-only for transfers. Obtain a current `taskRef` from a complete Download Station snapshot. Raw DSM IDs are never accepted.
1. POST `/api/downloads/station/preview` with `taskRef` and `action` (`pause` or `resume`). Review the returned title, state and action.
2. After human approval, POST `/api/downloads/station/confirm` with the same taskRef and action, the returned single-use `confirmation` and `confirm: true` within 120 seconds.
3. Check `verified`. A timeout, missing receipt or inconclusive state requires manual inspection before considering another preview. An attempted token cannot be replayed. The short-lived journal blocks another preview for two minutes after an uncertain dispatch.
No cancellation, deletion, bulk command or RDT write is exposed.

### Administrator release confirmation

A reviewed ARR candidate has a separate download button in the administrator inbox. An approval alone does not download anything. The authenticated session must confirm the same selection reference. The server repeats the search without the comparison cache, checks the provider identity and rejections, and records the attempt before sending the fresh row. An ambiguous outcome remains blocked for manual investigation. Queue observation requires a matching download identifier and media, and does not establish import.

### Direct Seerr season selection

When the provider supplies usable season numbers, the administrator request dialog offers the entire series or a list of individual seasons. No choice is preselected. Season zero, invalid numbers and ambiguous duplicates are excluded. Explicit subsets are checked again against Seerr before submission. A full-series approval cannot be silently changed to a subset. The existing duplicate and availability checks may prevent requests for partially available shows.

### Current provider observation

The administrator can use GET /api/approvals/:id/observe after a recorded
attempt or receipt. Radarr, Sonarr and Lidarr compare canonical catalogue
identity and, if available, the recorded local ID. Seerr reads the recorded
request ID and checks media and seasons; without a receipt a bounded current
request page may reveal a match but cannot establish a receipt. Request format
is not established by legacy proposal metadata. ARR releases require a transfer
reference and matching media in a bounded queue or import history read. Absence
from the observed pages does not prove failure. The endpoint exposes only a classified observation, never raw
provider payloads. Configuration and journal state are checked again before
returning. It does not prove historical installation, causation, completion,
or authorize retry. The original journal is not modified.

### Administrator review of uncertain or submitted attempts

After a read-only observation, the authenticated administrator may explicitly
record its review via POST on the same endpoint with confirmed=true,
reviewRef and expected (the observed classification). Vision checks the
snapshot and configuration reference, reads the provider again and rejects
changed evidence. The review is persisted in a separate bounded document,
not the execution ledger. Only the matching snapshot is exposed in
administrator tracking and the owning assistant's status/list; a late receipt
invalidates the projection until a new review. This is historical inspection
evidence, not a new human execution approval or proof of causation or completion.
It does not clear an attempt or permit retries. No free-text notes or raw
provider responses are stored.

### Follow-up and development acceptance

An exact ARR import event is reported separately from a queue observation.
The retained history check is limited to 100 events and requires a matching
transfer reference, media identity and explicit import event type. A request
without a receipt may be observed in the first 50 Seerr requests but remains
an uncertain execution; no receipt is inferred. Reviewed uncertain attempts
remain uncertain and protected against replay; the inbox offers a separate
filter for those still awaiting administrator review. Historical reviews
are not live provider state, even after a restart. Portainer-specific
restart evidence belongs to Portainer Operational Intelligence; its
execution remains human-gated. Real-provider and assistant-client
acceptance remains separate from automated development checks.

### Portainer administrator preflight

The protected GET /api/approvals/:id/preflight-portainer endpoint inspects a
fresh exact container and current restart policy after human approval. It
requires the originating key's propose and portainer scopes, rejects expired,
legacy numeric, previously attempted and conflicting proposals, and checks the
inbox again after provider I/O. Review eligibility is observational only. A server-owned keyed configuration
and policy binding is stored with each new proposal; legacy unbound proposals
remain inert. The administrator preflight returns a reviewRef bound to the
immutable proposal and fresh sanitized observations. A separate protected
POST /api/approvals/:id/execute-portainer with confirm=true and that reviewRef
repeats inspection, checks the origin, configuration and policy, and persists
an attempt in the existing inbox before invoking the exact restart endpoint.
No Gateway key can invoke this route. Provider acceptance, running state and
health observations are recorded separately and do not establish that the
restart caused the observed state. No automatic retry is allowed. A prior
attempt blocks further assistant-originated restart attempts for the exact
target until explicit administrative closure. Manual controls remain unchanged.
Administrator confirmation UI remains pending.

The attempt stores the canonical UTC Docker StartedAt baseline before dispatch.
A strictly later timestamp on the same running container is restart observation,
not causation or application readiness. Missing or invalid timestamps fail
closed before dispatch. The protected GET/POST /api/approvals/:id/review-portainer
reads current evidence and records explicit administrative closure only after a
matching fresh read. It never issues a command. An in-process operation permit
excludes concurrent dispatch and closure without holding inbox locks across
provider I/O. Only a separate proposal created strictly after closure may pass
the prior-attempt guard. Changed configuration or policy and unavailable,
stopped or incomplete targets remain blocked. The UI is a subsequent checkpoint.

The Portainer administrator page now supports exact-container opt-in and removal,
including removal of stale entries no longer present in inventory. An opt-in
requires a fresh sanitized inspection and explicit confirmation; optimistic
policy revision checking rejects a stale browser edit. Policy and settings
writes are serialized against protected restart operations. The Human Approval
Center provides exact read-only inspection, separate confirmation and manual
closure; command acceptance, observed restart and health are displayed separately.
Policy changes can invalidate existing approvals and prevent reconciliation of
old attempts, and the UI warns before changing the list. Manual restart controls
remain independent. The five interface locale catalogs contain the new labels.
