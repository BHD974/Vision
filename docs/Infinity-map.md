# Infrastructure Map

## Inventory contract

Use vision_portainer with topology=true and one positive environment.
Do not pass a containerId. Each page covers up to 50 containers, ordered
by full ID. Follow nextOffset. References are only meaningful within
the same environment and unchanged list. Never merge different snapshots
on the basis of an ordinal. The observation timestamp is local, not a
provider guarantee. The inventory never establishes a physical host.

Only the existing Portainer container list is requested. No inspection,
network discovery calls, mounts or commands. Network membership uses the
reported Docker network ID. Named volumes use Docker mount metadata.
Compose project and service labels resolve declared service membership
and dependencies within that project. Their values never appear in the
links. Cycles are preserved. No reachability or causal relationship
is inferred from a shared network or volume.

Exclude all duplicate full container IDs, invalid IDs and malformed
records. Summarize hidden bind mounts without paths. Report unknown
networks and mounts separately. Links are capped at 32 per container.
Missing declarations are not evidence of independence. This API never
grants actions. The map is a read-only projection of existing metadata.

## Administrator map

Select a Portainer environment and open Map. The protected GET view
accepts only offset and the environment. Network and volume links are
solid. Dashed links represent declarations, with arrowheads for declared
dependencies. Expand the container names below the drawing for full labels
and sources. Filter the current page by name, ID, health or state. Zoom
and scroll without requesting new data. Closing, refreshing, switching
environments or clearing the session discards the diagram and late replies.
The five-locale DOM test covers these controls with synthetic data.
Real desktop and narrow viewport rendering remain acceptance checks.

## Interpreting signals

An exclamation mark identifies a stopped, paused, restarting or unhealthy
container. Intent is unknown. A previous local alert is separate evidence
for the exact environment and container ID. The map sends no notifications.

A question mark identifies a possible impact along declared Compose links.
Distance counts links to one nearest affected service across the inventory,
including off-page rows. Each service is visited once. Only declarations
shared by every observed replica are followed. A service starts propagation
only if every observed replica has a signal. Excluded or missing rows may
change the result. Shared networks and volumes never propagate risk.
Neither an outage nor its cause is established by this analysis.

## Annotations and access

Optional Docker labels already present on a Compose container can describe
additional links. For example, vision.depends_on=api,cache declares two
links manually. vision.possible_depends_on=db indicates a hypothesis.
These are unverified operator hints. Vision never creates or edits labels.
Only plain service names within the same project and environment resolve.
Unknown targets contribute to the unresolved count. Neither type of
annotation drives impact propagation. Dotted lines distinguish hypotheses
from dashed declarations. Expand a row to see the source.

The administrator GET requires a session. Assistant requests require mcp
and portainer permissions on the same active key. A failed provider gives
an unavailable result with no inventory. No scan or alternate host is tried.
The synthetic router test exercises both transports, malformed parameters,
separate keys, key removal and an unavailable endpoint. Live readability
and provider compatibility still require administrator acceptance.
