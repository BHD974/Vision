# Operational control and playback reliability

Vision separates configuration, observation, consent, dispatch and provider
readback. See [Gateway](JARVIS_GATEWAY.md) and
[confirmation contract](Operational-confirmation-contract.md). A successful
HTTP response or an operation receipt is not proof of completion. Never
automatically retry uncertain dispatches.

Portainer assistant restart and start proposals are retired; administrator
controls remain separate. Use [the current Portainer contract](Infinity-portainer.md).
Seerr and ARR observations are bounded and paginated; a partial result
cannot prove absence. Follow provider totals and nextPage when applicable.
No automatic grabs, profile changes or provider writes without consent.

Global Playback and Personal History keep distinct source-bound collections
and evidence. A targeted current Plex question uses the direct live reader.
See [Global Playback](Global-playback.md), [Personal History](Personal-history.md)
and [Plex Live First](Plex-live-first-hotfix.md).
Historical absence is not a current watch flag or lifetime absence.

Evaluate the intended provider and account before use. Synthetic tests
and actual live-provider acceptance are distinct.
