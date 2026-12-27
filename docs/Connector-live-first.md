# Vision — live-first connector boundaries

Use scoped direct provider reads for current catalogue, state and metadata
where implemented. Plex live reads are described in the
[2.1.1 contract](Plex-live-first-hotfix.md). Global Playback and Personal
History are separate server-side historical collections, not a prerequisite
for live status. Other integrations retain their own read contracts,
permissions and provider-specific limitations.

## TrueNAS 25.10 capacity

Configure only a private HTTPS origin in Settings → Integrations. Supply
the account name and a dedicated API key with read-only pool query access.
Mount its issuing root CA as a single DER certificate at
`/run/secrets/truenas-ca.der` read-only. The server certificate must
match the allowed private host or IP. Missing trust, invalid TLS, public
or mixed DNS answers and redirects fail closed. No general proxy,
plaintext fallback, credential forwarding or custom method input.

The client pins the vetted socket, authenticates with
[auth.login_ex](https://api.truenas.com/v25.10/api_methods_auth.login_ex.html)
(API_KEY_PLAIN over WSS, user information disabled) on /api/current,
then requests [pool.query](https://api.truenas.com/v25.10/api_methods_pool.query.html)
with only size and free. At most 128 complete pool rows; a 129th row
invalidates the sample. No names, topology, paths or pool health claims.
Limit 256 KiB per message and 15 seconds after DNS. A failed login or
incomplete response never authorizes saving. A configured read requires
one-shot consent or a current opted-in schedule bound to the ciphertext.

TrueNAS uses its own encrypted Recovery selection so legacy DSM and
Unraid archives keep their original member sets. Restore CA trust
separately. Recheck monitoring consent after rotation. A live appliance
test remains required before claiming hardware compatibility.
