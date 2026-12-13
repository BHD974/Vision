# Theme Studio — 0.7.9.1

Open **Paramètres → Options → Thèmes & Apparence** as an administrator.

## Palettes and opacity

Pick Cosmic Dark, Mind Stone, Space Stone, Time Stone, Reality Stone, Soul Stone, Infinity Dark or Custom. Color inputs immediately set a custom palette. The opacity slider affects the artwork layers. Use “Restaurer les couleurs d'origine” to reset just palette and opacity; image overrides are not deleted.

These visual preferences use the existing browser-local settings approach and remain available after an ArrManager update. Like the sidebar menu preferences, they are specific to the browser. The login page can use the same local palette before the user signs in.

The navigation sidebar and upper toolbar use pure black backgrounds in every palette. On desktop, the sidebar artwork stays pinned to the bottom of the viewport when the page scrolls. The Vision banner retains its dark overlay for legibility. The redundant standalone cosmic character upload is no longer offered; the character is part of the hero artwork.

## Artwork uploads

Upload PNG, JPEG or WebP files (up to 8 MiB); favicon also accepts ICO. Image signatures are checked server-side instead of trusting the file extension. Recommended sizes are displayed in Options, and are *guidelines* rather than minimum resolutions.

Each change is saved under `ARR_MANAGER_CONFIG_DIR/theme-studio` (normally `/config/theme-studio`), using only a fixed set of filenames. The `/config` mount must remain persistent in Portainer. The bundled original asset remains available as a fallback and is restored using each asset's **Restaurer** button. Changes can be made without replacing the Docker image. No media or NAS files are accessed.

The image routes `/theme-assets/:kind` are intentionally public so that logo and login background are available before authentication. Avoid uploading photos or artwork with private information, including identifying EXIF metadata. The asset status and write endpoints are session-protected:
- `GET /api/theme/assets`: which overrides exist;
- `POST /api/theme/assets/:kind`: authenticated raw-image upload with an 8-MiB body limit;
- `DELETE /api/theme/assets/:kind`: explicit reset of one image override.

All write endpoints inherit the existing same-origin and session checks. Unsupported MIME signatures, undeclared MIME types, invalid asset identifiers and oversized files are rejected. The public serving route sends `Cache-Control: no-store` to avoid stale artwork after replacement.

## Release verification

Run Rust formatting, Clippy with warnings denied, unit and router tests, Node tests and Docker CI. Inspect responsive Options, the anonymous login gate (checkbox, background, logo and favicon), image upload/revert, invalid uploads, and persistence after updating via Portainer.

Theme Studio checks file signatures and basic structure; it does not strip embedded image metadata. Use artwork without personal or sensitive metadata, since artwork endpoints are public.
