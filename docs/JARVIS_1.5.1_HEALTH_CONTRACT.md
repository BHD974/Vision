# J.A.R.V.I.S. 1.5.1 — Integration Health

`vision_integration_health` checks live reachability for the 11 modeled integrations, with independent read-only probes bounded to eight seconds. Checks run concurrently and do not send download requests, modifications, notifications, or other write actions.

| Adapter | Bounded read-only check | Scope of confirmation |
| --- | --- | --- |
| Radarr | Authenticated movie inventory | Endpoint responds; not every Radarr feature |
| Sonarr | Authenticated series inventory | Endpoint responds; not every Sonarr feature |
| Plex | Overview endpoint | Plex responds; not complete playback health |
| Quven | Server endpoint | Quven responds; not every library feature |
| Tdarr | Server/node information | Connected API responds; not transcoding throughput |
| Seerr | Account endpoint | Credentials and endpoint respond; not request execution |
| Lidarr | Artist summary | Connected API responds; not downloads |
| RDT-Client | Authenticated transfer listing | Endpoint responds; not transfer throughput |
| Gotify | Unauthenticated version endpoint | Server responds; not notification delivery |
| Prowlarr | Authenticated fixed status endpoint | API responds; not indexer availability |
| Deezer | Public artist-search test (if enabled) | Catalog responds; not every category |

The service status is `notConfigured` (Deezer: disabled), `notProbed` (configured but not checked), `unavailable` (probe failed or timed out), or `reachable` (probe succeeded at request time). The result includes `configured`, `probePerformed`, `credentialsExposed:false` and `readOnly:true`.

No URLs, tokens, credentials, usernames, library titles, downloaded files, or upstream bodies are returned. Success is **not** continuous monitoring or proof that every operation works. In particular, Gotify reachability does not establish notification delivery and Deezer search cannot confirm a whole external catalog.
