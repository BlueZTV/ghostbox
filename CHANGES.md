# GhostBox 0.4.33

- All popup dialogs (History, Backup/Restore, Add Creator, Playlist, Smart Playlist, Sync, Tag Manager, Stats, Command palette, Keys) now close when you click/tap the dimmed backdrop outside the card — same as the Now Playing sheet. Clicks inside the card still do nothing. Service worker v39.

# GhostBox 0.4.32

- Card actions decluttered: the two download controls ("↓ Offline" + MP3 arrow) are now one ↓ button that opens a small menu — "Download MP3" or "Save offline" (flips to "Remove offline copy" once saved). Same menu on mobile; closes on outside tap/Escape. Service worker v38.

# GhostBox 0.4.31

- Nerd EQ polish: EQ presets (Flat/Warm Bass/Voice/Night/Crisp) now carry 10-band curves too and apply them in nerd mode; band points are draggable directly on the response graph; the graph baseline is centred again (boost is kept out of the EQ curve) so flat 0 dB aligns with the band points; preset "User EQ" renamed "User"; preset buttons stay on one line, band label+value share one line. Service worker v37.

# GhostBox 0.4.30

- **Nerd EQ** (Tools menu toggle, per-device like creator icons): reveals a 10-band graphic EQ (32 Hz–16 kHz peaking bands, ±12 dB) in the Audio FX pane with a live purple frequency-response curve (pure-JS biquad math, plus grid + band markers). The 3-band sliders hide while nerd mode is on; the 10-band stage takes over the audio chain. Bands auto-save per device. Service worker v36.

# GhostBox 0.4.29

- Now Playing waveform: the played (purple) part now splits the exact bar at the playhead and the white playhead is centred on the true fraction (it was offset ~8px left because the has-wave thumb is 3px wide, not 16px) — purple and playhead line up. Mini-player thumb also uses its real width.
- Audio FX: new **User EQ** preset — dragging Bass/Mid/Treble auto-saves the curve into the User EQ slot (persisted, survives reload), and clicking User EQ recalls it. Preset "Late Night" renamed to "Night" to fit the sixth button. Service worker v35.

# GhostBox 0.4.28

- Back follows the usual player rule: past 5 s into the track it restarts the current track; pressed within the first 5 s it goes to the previous track. Service worker v33.

# GhostBox 0.4.27

- Back now goes to the previous track: the player keeps a session play history (up to 100 entries) and the Back button / lock-screen previous-track steps backwards through it; with no earlier track it restarts the current one as before. Service worker v32.

# GhostBox 0.4.26

- DB + serving trims: unused indexes (idx_files_cat, idx_files_mtime) dropped so file inserts/updates don't maintain dead indexes; orphan waveform rows cleaned at open; PRAGMA optimize on shutdown; /api/index.json omits trailing null replay-gain fields (client reads i[8]/i[9] with != null) — raw index 472 KB -> 433 KB.

# GhostBox 0.4.25

- Roulette / Play All Shown row now sits below the filter toolbar and playlists row, directly above the library grid (was at the very top under the header). Service worker v31.

# GhostBox 0.4.24

- Moved the Roulette / Play All Shown row to the top of the page (directly under the header) so it is always visible without scrolling past the grid. Service worker v30.

# GhostBox 0.4.23

- Backend efficiency: index brotli at quality 2 (rebuild ~25 ms instead of ~47 ms for +2.6% bytes); card-size thumbnails are pre-generated when cover art is extracted (first scroll no longer spawns an ffmpeg resize per cover, with a fast path that skips the blocking task when the small file exists); creator profile pictures are read asynchronously instead of blocking a runtime worker.

# GhostBox 0.4.22

- Cover-art check tightened: an MP3 counts as having art only when the APIC picture is at least 10 KB (a few-hundred-byte frame is a broken embed and is repaired on the next import).

# GhostBox 0.4.21

- Cache-bust the app icon URLs (`?v=2` on the icon links, manifest icons and service-worker precache, SW v29) so browsers that cached the old icon fetch the new centred one.

# GhostBox 0.4.20

- Centered the "GB" monogram vertically in the app icon (it sat ~12% too high). Service worker v28.

# GhostBox 0.4.19

- New app icon: obsidian background, violet gradient "GB" monogram with a soft glow, full-bleed
  square (no self-drawn border/corners) so iOS/Android masks look clean; added a 180x180
  `apple-touch-icon` and the matching `/icon-180.png` route.
- Lock-screen media controls: removed the seek-backward/seek-forward handlers so iOS/Android show
  previous/next track buttons instead of the ±10 s skip buttons.

# GhostBox 0.4.18

- Reverted the 0.4.17 cache change: `/audio` responses send `Cache-Control: no-cache` again.

# GhostBox 0.4.17

- `/audio` responses now send `Cache-Control: public, max-age=604800` instead of `no-cache`, so a
  CDN in front of the app (Cloudflare, which checks Access before cache) and the browser can cache
  tracks: repeat listens and seeks come from cache instead of re-crossing the origin uplink.

# GhostBox 0.4.16

- **Cover-art enforcement in the importer**: `+ Add Creator` / `ghostbox import` now
  fetches thumbnails as files (`--write-thumbnail --convert-thumbnails jpg`, with the source page as
  `--referer` so hotlink-protected image CDNs answer) and attaches the cover itself with ffmpeg
  instead of relying on yt-dlp's `--embed-thumbnail` post-processor (which could abort the whole
  download on those hosts). After each download it checks the MP3 for an APIC frame and logs how
  many files still lack cover art.

# GhostBox 0.4.15

- **Creator importer is now Rust.** The Python helper (`tools/add_creator.py`) is gone; the importer
  is a module inside the `ghostbox` binary (`src/import.rs`), used by `+ Add Creator` in-process and
  runnable directly as `ghostbox import <url> [--category NAME] [--folder-suffix SUF] [--lib DIR]`.
  It still shells out to `yt-dlp` for video sites and `ffmpeg` for audio conversion, and keeps the
  custom scraper for profile-style audio hosts. No external script or `tools/` directory is needed;
  the Docker image and release tarballs no longer ship Python code. `GHOSTBOX_ADD_CREATOR_CMD` stays
  as an optional external override.

# GhostBox 0.4.14

- Categories are generic library words (Podcasts, ASMR, Music, Ambient, ...). The import tool no
  longer invents a category from the source site: new downloads land in `General` unless you pass
  `--category`. The scanner's default is unchanged (`General`), and README now explains that the
  folder name under each creator is the category, with generic examples. The screenshots' demo
  library uses `Ambient`, `Sleep`, `Focus` and `Synth`.

# GhostBox 0.4.13

- **Faster seeking**: the waveform / progress scrubber now previews while you drag (bar, thumb and time
  follow the finger) and commits a single `currentTime` on release instead of firing a range request on
  every pointer event. Progress repaints pause while scrubbing so the preview never snaps back. The
  audio element now uses `preload="auto"` so buffered regions seek instantly.
- **Fix**: crossfade no longer plays the next track while muted (it skips when muted and cancels if you
  mute mid-fade), so letting a track run to the end with the player muted stays silent.

# GhostBox 0.4.12

- **First-load speedups**: `/api/new` returns only id + title (the strip shows 3 titles; it was sending
  full items, up to 637 KB when `since=0`), and the client skips that request entirely on a first visit.
  The index fetch now starts inline from `<head>` so it overlaps app.js/css instead of waiting
  (index request begins ~230 ms sooner; first card measured 714 ms to ~480 ms).
- Static files precompress at brotli quality 11 (app.js 38.8 KB to 32.0 KB; built once per file change);
  the index keeps q4 so revision rebuilds stay fast. Extracted art now sends
  `Cache-Control: public, max-age=31536000, immutable`.
- **Fix**: the Now Playing sheet's dimmed background no longer repaints the playing card on every
  timeupdate while the sheet is open (the card progress bar pauses during the sheet and catches up on
  close; the playing card also opts out of `content-visibility: auto`). Fixes the playing track's
  thumbnail flicker behind the big Now Playing card.

# GhostBox 0.4.11

- **Compact `/api/index.json` (v2)**: creator and category strings are interned into a name table and
  each track is a positional array instead of an object. 638 KB raw drops to 435 KB on a 3,691-track
  library (brotli 135 KB to 129 KB); the client expands rows at boot.
- **Small card thumbnails**: `/art?id=...&s=1` returns a 192 px JPEG variant (about 5 to 7 KB instead of
  about 30 KB), generated once with ffmpeg and cached next to the full cover. Grid, rail, queue, samples
  and history thumbs use it; Now Playing and the mini player keep the full-size cover.

# GhostBox 0.4.10

- **Title Shows Track now works on iOS** (Safari, Chrome on iOS, home-screen PWA). iOS WebKit ignores
  plain `document.title` updates, so the title is mirrored into a hidden iframe that it does honour.
  The title also refreshes on `loadedmetadata` and when the tab becomes visible again.

# GhostBox 0.4.9

- Project scaffolding for public release: CI workflow (rustfmt, clippy `-D warnings`, tests on push
  and PR), bug/feature issue templates, SECURITY.md (private reporting + operator hardening list)
  and CONTRIBUTING.md.
- **Docker image**: `docker-publish.yml` builds a multi-arch (amd64 + arm64) image to
  `ghcr.io/blueztv/ghostbox` on every release tag; README shows the `docker run` one-liner.
  Dockerfile base moved to a rolling `rust:1` so newer dependency MSRVs keep building.
- README gains a CI badge.

# GhostBox 0.4.8

- **AGENTS.md**: a guide written for AI agents: install from a release tarball or Docker, environment
  table, sample systemd unit, verification commands to run before reporting success, library layout,
  API cheat sheet, MCP wiring, maintenance tasks and guardrails. Bundled in the release tarballs and
  linked from the README.

# GhostBox 0.4.7

- **MCP server in Rust**: `src/bin/ghostbox-mcp.rs` builds the `ghostbox-mcp` binary (ureq + serde_json,
  no Python). Same stdio MCP tools as before: `library_overview`, `list_creators`, `search`,
  `add_creator`, `add_creator_status`, `rescan`, `list_playlists`, `playlist`, `tag_track`, `fav`.
  Docker image ships it next to `ghostbox`; README config points at the binary.

# GhostBox 0.4.6

- **Agent access (MCP)**: `tools/mcp_server.py`, a zero-dependency MCP stdio server over the HTTP
  API. Tools: `library_overview`, `list_creators`, `search`, `add_creator` (imports a creator from a
  URL and waits for the log), `add_creator_status`, `rescan`, `list_playlists`, `playlist`,
  `tag_track`, `fav`. Configure with `GHOSTBOX_URL` (and optional `GHOSTBOX_TOKEN`); README has a
  ready-made client config.

# GhostBox 0.4.5

- **Extra creator import support**: `tools/add_creator.py` also handles additional profile-style audio
  hosting sites that yt-dlp has no extractor for. It lists the profile, downloads each item, transcodes
  to MP3 with ID3 title/artist/source tags, and files it under `<Creator>/<Category>/`. Re-runs skip
  items already on disk.

# GhostBox 0.4.4

- **Add Creator from YouTube (and other sites)**: bundled `tools/add_creator.py` uses yt-dlp to import
  a YouTube channel, playlist or single video, or any site yt-dlp supports, into
  `<Creator>/<Category>/<Title>.mp3` (metadata + cover art embedded). `GHOSTBOX_ADD_CREATOR_CMD`
  defaults to this script when `tools/add_creator.py` sits next to the install; Docker image now
  ships python3 + yt-dlp.
- Add Creator dialog wording is site-neutral (no site named); it still accepts any supported URL.
- **Tools → Title Shows Track: On/Off**. Per-device toggle for the tab title showing the
  currently playing track (`▶ / ⏸ Track — GhostBox`); default on.
- Destination category follows the source when not set: YouTube / SoundCloud / Bandcamp / General.

# GhostBox 0.4.3

- Repository: `BlueZTV/ghostbox`. The GB monogram placeholder is unchanged.
- The page title shows the now-playing track (`▶ / ⏸ Track — GhostBox`), reverting to the base
  title when nothing is loaded.
- Creator icons for coverless tracks: drop `<Creator>.jpg` in the pfp folder and toggle
  *Creator Icons* in Tools (per-device; the GB monogram placeholder is the default).
- Tag manager (rename / delete / bulk tag selected), smart-vs-random shuffle toggle, and a
  16-week listening heatmap in Stats.
- `/api/index.json` no longer serializes the absolute path or the relative path (smaller payload,
  nothing about the host's filesystem layout leaks).

# GhostBox 0.4.2

Open-source, Docker-ready release.

- Scans a generic library root: `<Creator>/<Category>/.../<Track>.mp3`, `<Creator>/<Track>.mp3`, or tracks placed directly in the root.
- Creator, category, tags, favourites, and playlists are the browse filters.
- `+ Add Creator` stays hidden unless `GHOSTBOX_ADD_CREATOR_CMD` is set.
- Includes the player features from 0.4.2: waveform scrubber, A–B loops, samples, offline playback, tags, EQ and boost, crossfade, listening history, stats, backup/restore, and lock-screen controls.

## Performance and mobile QoL

- `/api/waveform` streams ffmpeg output at 4 kHz and accumulates peak bins without buffering the whole decoded track. Concurrent jobs are capped at 2, and identical in-flight requests share one build. The pure-Rust fallback remains if ffmpeg is missing.
- An idle background pre-warmer builds missing waveforms one track at a time, pausing about 200 ms between tracks, and skips itself if ffmpeg is unavailable. Waveforms stay cached in SQLite by track id and mtime.
- `/api/waveform` returns `ETag` `W/"wf-{id}-{mtime}-{bins}"`, `304 Not Modified` on a matching `If-None-Match`, and `Cache-Control: private, max-age=604800, stale-while-revalidate=86400`.
- Progress saves do not bump the index revision, so timestamp updates do not rebuild or recompress `/api/index.json`.
- Playback position is flushed on `pagehide` and when the page becomes hidden, using `fetch` with `keepalive` and a `sendBeacon` fallback.
- Horizontal swipes on the mini-player skip to the next track (left) or the previous track in the current list (right).
- `#track=<id>&t=<sec>` opens a track at a timestamp. **Copy Timestamp Link** is in Tools, Now Playing, and Ctrl+K.
- **Keep Screen Awake** is an opt-in Tools setting, off by default.
- Service worker shell cache bumped to `ghostbox-shell-v13`. Version stays `0.4.2`.

## 0.4.2 additions (2026-12-28, Pi-agent patches)

- **Play next.** A `Next` chip on every card inserts the track at the front of the queue (after the currently playing one); if nothing is playing it starts playback.
- **Rescan Library.** The Tools menu button → `POST /api/rescan` wakes the incremental scanner immediately (checker polls the flag every second).
- **Automatic SQLite backups.** The server takes a WAL-safe snapshot of `ghostbox.db` at 04:15 local (first one at startup if the newest is stale), keeps `GHOSTBOX_BACKUP_KEEP` (default 14) in `GHOSTBOX_BACKUP_DIR` (default `<data>/backups`).
- `.gitattributes`: the browser client stays out of GitHub's language bar (server is Rust).
