# Media Doctor

## Metadata evidence

Use the existing administrator scan. Identified Radarr movies with files
and Sonarr episode files belonging to the requested series share one
diagnostic pass. No extra API call, background task or filesystem access.
Series coverage and the existing 500-finding limit remain separate from
the counts of fields available across inspected records.

A zero size is a provider declaration. Missing bitrate, language or
subtitle data is unknown. A named profile is not a measurement. Only a
landscape frame at most 1280 × 720 against 1080p/i or at most 1920 × 1080
against 2160p raises a discrepancy for review. Cropping alone does not
trigger it. Neither this rule nor a high bitrate establishes actual visual
quality, a fake upscale, corruption, completeness or physical integrity.

The report projects selected technical fields, not the raw mediaInfo
object. Audio languages and subtitle labels are bounded declarations,
not proof of actual tracks, dubbing variants or accessibility features.
Unrecognized codecs and dynamic ranges can remain unknown.

## Movie audit

Open the film audit in Media Doctor. The comparison covers loaded Plex
pages across the selected libraries, before display filters. Only explicit
movie editionTitle values in a small allowlist identify theatrical, IMAX,
extended and director’s cuts. Missing or compound labels stay unclassified.
The film title never determines its edition.

Rows need distinct Plex IDs, one common TMDb movie ID, no conflicting
IMDb IDs, a matching explicit edition, one version and one part each,
equal positive sizes and durations, matching video and audio codecs,
resolution and container to suggest a possible duplicate. Quven rows
do not establish a second copy. A match can still represent different
tracks, releases, subtitles or two references to one file. No redundancy,
deletion recommendation or savings are inferred. Multiple versions on
one Plex item are counted separately from duplicate candidates.

## Suggestions in existing searches

Run the existing Radarr or Sonarr search. Review the additional criteria
claimed by a result and those recognized on the current file but missing
from the offer. An apparent increase in resolution, bitrate or size has
no intrinsic bonus. Scoring uses the configured objective groups and
overrides. The title alone never verifies a track. A technical conflict
makes the candidate score uncertain. A known movie edition needs a
compatible marker before a suggestion. Ambiguous changes are withheld.

Prowlarr results are leads. A possible season pack can show a conditional
projection across episode objectives, never verified coverage. An episode
hit does not get the season projection. No candidate is submitted by this
analysis. Selection, explicit confirmation, revalidation and the existing
manual override rules are unchanged.

## Assistant boundary

vision_media_doctor needs mcp and intelligence. It accepts no arguments,
uses a single Radarr catalog read and performs no root discovery or file
inspection. The administrator's full catalog and storage view are separate.
Assistant findings omit the free-form audio language and subtitle labels.
Coverage counts remain available. At most 50 findings are returned from
the bounded set of 500, with the original totals retained. Source absence
is unavailable. A failed scan is never a clean bill of health.

The router regression uses 550 synthetic entries on both transports,
separate keys, forged arguments, loss of configuration, a root request
counter and private fixture fields. No provider acceptance is implied.
