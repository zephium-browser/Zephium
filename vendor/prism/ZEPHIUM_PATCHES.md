# Zephium patches

Direct `chrono` use removed (std-only replacements, upstream tests kept and
extended):

- `prism-engine/src/transfer.rs`: `parse_server_timestamp` parses RFC 2822
  Last-Modified (GMT/UT/Z, US zones, numeric offsets) and FTP MDTM by hand.
- `prism-video/src/media/pack.rs`: ZIP entry times come from `SystemTime`, in
  UTC rather than local time (std has no time-zone database).
- `prism-video/src/probe.rs`: cookie-file expiry from `SystemTime::now()`.
- `chrono` dropped from both crate manifests and the workspace dependencies.

`chrono` still enters transitively through non-optional dependencies of
`prism-engine`: `m3u8-rs` (HLS), `dash-mpd-core` (DASH), `suppaftp` (FTP) and
`ntlmclient` (NTLM proxy/server auth). Zephium's own graph already has it via
`rmcp` and `oauth2`.

Proxy credentials kept off the command line:

- `prism-video/src/process.rs`: `args_without_proxy_credentials` removes a
  credentialed `--proxy scheme://user:pass@host` from yt-dlp's arguments and
  hands it to the child through `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`
  (both cases) instead, clearing `NO_PROXY`. A proxy without credentials
  stays an argument. Used by `run_capture` and `probe.rs` `run_job`; tests in
  `probe.rs` (`zephium_proxy_tests`).

Media tooling for YouTube, all opt-in through `VideoOptions` (upstream
defaults unchanged); tests `zephium_managed_tests` (`lib.rs`),
`zephium_ejs_tests` (`probe.rs`):

- `prism-video/src/model.rs`, `lib.rs`: `prefer_managed_ytdlp` makes
  `system_ytdlp_unusable` true for any yt-dlp found on PATH, so
  `needs_tools`/`needs_probe_tools`/`ensure_tools` install and then prefer the
  managed (current, SHA-256-verified) copy over a stale pip or package one.
- `prism-video/src/model.rs`, `probe.rs`: `ejs_remote_components` adds
  `--remote-components ejs:github` next to `--js-runtimes` (only when a
  JavaScript runtime is passed, i.e. never to a yt-dlp too old for it).
- `prism-video/src/model.rs`, `probe.rs`, `lib.rs`: `probe_timeout_secs`
  bounds `yt-dlp -J` (0 keeps upstream's 300 s); the timeout still kills the
  process tree.

No-watermark format choice (`zephium_watermark_tests` in `choices.rs`):

- `prism-video/src/model.rs`: `Format::preference` carries yt-dlp's
  `preference`; `Format::avoided` is true for a watermarked copy (format id or
  note containing `watermark`, id containing `download_addr`) or a negative
  preference.
- `prism-video/src/choices.rs`: when any clean video format exists, avoided
  ones are left out of the choices; within a height, a clean copy and then a
  higher preference win before frame rate, codec and bitrate. A site that
  only offers a watermarked copy still gets it.

TikTok and Instagram requests (`zephium_impersonate_tests` in `probe.rs`):

- `prism-video/src/model.rs`: `RequestContext::impersonate` (empty means
  none) names a curl_cffi target.
- `prism-video/src/probe.rs`: `context_args` passes `--impersonate <target>`
  for probe and download when `impersonate_target_ok` accepts it (one fixed
  alphabet argument, at most 32 characters, never starting with `-`). The
  adapter sets `chrome` with the tab's own User-Agent and the site's Referer,
  and asks again without impersonation when yt-dlp cannot impersonate.
- `prism-video/tests/plan.rs` (upstream test): the `RequestContext`
  initializer gains `impersonate: None`; nothing it asserts changed.

Carousel slides and row thumbnails (`zephium_slide_tests` in `model.rs`):

- `prism-video/src/model.rs`: `PlaylistEntry::media` (`SlideMedia { url, ext,
  video }`) keeps each flat-listed carousel item's own file: its best muxed
  `https` format, else its largest `https` image; `VideoInfo::medium_thumbnail`
  is the largest `https` thumbnail at most 720 px tall, which loads quickly
  and is never blank on a row.

Update checks (`crates/zephium-prism/src/updates.rs` tests):

- `prism-video/src/lib.rs`: `VideoService::latest_ytdlp_tag` and
  `latest_release_tag(repo)` resolve a GitHub `releases/latest` tag through
  the configured proxy, unauthenticated, without installing anything;
  `latest_release_tag` accepts only an `owner/name` of a fixed alphabet.

Enforced by the Zephium adapter (`crates/zephium-prism`), not patched here:

- `VideoOptions::cookies_from_browser` is never set: it would read other
  browsers' cookies. Space cookies go only through the per-job `--cookies`
  Netscape file, which upstream removes after the job.
- Video and file URLs are refused unless `http`/`https`, with a host, without
  embedded credentials and at most 4096 bytes (`policy::validate_url`).
- Tool checksums come from the same release as the binary: they prove the
  transfer, not the publisher.
- Downloads are written without an embedded or separate cover image
  (`embed_thumbnail`/`write_thumbnail` off), and a failed or stopped job's
  leftovers named `... [id].…` (cover images; on failure also `.part`,
  `.ytdl` and `.fNNN` streams) written since it started are removed.
- yt-dlp's error line reaches the person only through
  `view::error_detail`: one line, query strings, `name=value` secrets,
  `Cookie:`/`Bearer` values and user-folder paths removed.
