# 0.7.2 — Lidarr artist integration

Scope: issue #66. Vision manual discovery and future Jarvis use the same protected backend. Identify an artist by name, or through song/album clues when reliable lookup is available. Present identity and MusicBrainz ID, disambiguate, check existing artists, then require explicit confirmation before adding the entire artist. Never add individual albums or tracks.

## Implementation stages

1. Encrypted connection settings, NetworkPolicy and authenticated status probe.
2. Read-only artist lookup and existing artist checks by MusicBrainz ID; verify upstream contract before implementing writes.
3. Read-only root folder and quality/metadata profile choices. Require explicit valid choices; no silent defaults. Recheck identity, configuration and duplicates under a local operation lock before POST. Disable automatic search on add; verify whole-artist monitoring behavior against Lidarr API. No automatic retry after ambiguous response.
4. Manual Vision interface with identity confirmation, status, and Smart Refresh. Future Jarvis may identify artists from song/album clues but must not silently select ambiguous matches.
5. Mock and security tests, real-server acceptance, version and documentation.


## Discovery API (read-only)

`GET /api/lidarr/artists/search?query=<title>&kind=artist|song|album`

- `kind=artist` is the backward-compatible default and uses Lidarr artist lookup.
- `kind=song` uses MusicBrainz recording search; `kind=album` uses MusicBrainz release-group search. The backend extracts credited artists, not individual tracks or albums for addition.
- Every result includes `foreignArtistId` (validated MusicBrainz artist UUID), `artistName`, `disambiguation`, `artistType`, and `alreadyAdded`. Clue results additionally include `matchedTitle` and `matchType`.
- Homonymous artists with different IDs remain distinct. Identical IDs are deduplicated and membership is based on the fresh Lidarr library.
- A clue is **not proof** that the desired artist is unique; users must select the correct MusicBrainz identity before any future write.
- No Lidarr API key is ever sent to MusicBrainz. MusicBrainz uses a fixed HTTPS-only host, DNS-pinned public IP, no redirects/proxies, bounded JSON, and a per-instance one-request-per-second limiter.
- The endpoint is in the authenticated router. It performs no modification or download.

## Read-only choices and guarded artist creation

- `GET /api/lidarr/options` returns the configured quality profiles, metadata profiles and root folders (read only).
- `POST /api/lidarr/artists/validate` accepts `foreignArtistId` (MusicBrainz artist UUID), `artistName` (exact canonical name), `qualityProfileId`, `metadataProfileId` and `rootFolderId`. It rechecks current upstream identity, existing library and option IDs without modifying Lidarr. It returns an explicit confirmation preview.
- `POST /api/lidarr/artists` accepts the same payload plus `confirmed: true`; without this flag it refuses to send anything. It reacquires identity, profiles, root path and library data before submission, checks for configuration changes and prevents simultaneous requests for the same artist.
- The backend submits one whole monitored artist with `addOptions.monitor = all`, `monitorNewItems = all`, and `searchForMissingAlbums = false`; never a song or album. The server may subsequently perform its own periodic monitoring per user configuration.
- Ambiguous upstream responses are rejected with a manual verification warning, **not automatically retried**. Real Lidarr acceptance is required before publication.

## Manual Vision interface (implemented on feature branch)

- The **Musique** navigation tab searches artists directly or resolves song/album clues into MusicBrainz artist identities. The result cards explicitly distinguish already-present artists, and never allow track- or album-only creation.
- Selecting an artist opens a Cosmic Dark confirmation dialog. Quality profile, metadata profile and root folder must all be selected explicitly; no defaults are applied.
- **Vérifier la sélection** performs a read-only server-side validation. Only a fresh successful validation of the *current* artist and selected options unlocks the final confirmation. Changing an option or closing the dialog invalidates any pending validation.
- **Confirmer l'ajout** is a separate, explicit POST. Errors of uncertain outcome require checking Lidarr manually before trying again; the frontend never retries automatically. Successful additions do not launch a new lookup or download.
- Lidarr configuration is managed through the standard secured settings dialog, with encrypted credentials and a dashboard status card. The tab reads configuration automatically when opened; searching or adding requires a manual gesture.
- The HTML footer/sidebar and Cargo package metadata identify version 0.7.2.

## Remaining acceptance

- Confirm real MusicBrainz results and connectivity from the running container.
- Verify profile/root-folder discovery and guarded artist creation with a real Lidarr server. **Do not create a real artist without explicit user authorization.**
- Review the new JS race-condition test, final CI and responsive manual visual acceptance.
- Do not merge/publish until explicitly approved by the user.

No deletion, modification of existing artists, automatic downloads, upgrades, imports or direct NAS access. Lidarr's own scheduled behavior remains under its configuration. API version and actual server behavior must be verified before release.
