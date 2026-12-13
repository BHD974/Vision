# Typed action proposals and deletion boundary

J.A.R.V.I.S. has no direct media deletion capability. The Gateway accepts only enum-based proposal kinds and does not expose a generic backend command or HTTP proxy.

For Radarr movie, Sonarr series and Seerr requests, proposals must provide a canonical typed catalogue target; a free-text title cannot become an executable instruction. Previous persisted proposals without targets may still deserialize, but do not pass fresh validation. Portainer and Lidarr proposals remain review-only and will require their own server-resolved target contracts before execution is added.

An assistant saying "the owner agreed" is not authentication. Future conversation-based approvals need a trusted human-authenticated channel outside model-controlled MCP input. Explicit human decisions must bind to immutable action parameters, expire, and prevent replay. ARR replaces files according to its own configuration; no direct media deletion route will be created.
