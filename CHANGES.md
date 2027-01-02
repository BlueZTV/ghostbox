# GhostBox 0.13.3

- **Fixed background/lock-screen playback going silent on mobile**: the spiral FX toggle was forcing the WebAudio graph on every play (`needsGraph` included `fxState.spiral`), routing all audio through an AudioContext; mobile browsers suspend that context when the screen locks or the app backgrounds, so the track kept playing with no sound. Spiral/GIF artwork no longer requires the graph (audio stays on the media element path). Only EQ/boost, ReplayGain or live spectrum use WebAudio now.
- **Graph auto-resume**: when the graph is in use, the AudioContext is resumed on `statechange`, `visibilitychange`, `pageshow`, `focus`, `playing` and any pointer/key gesture (plus staggered retries), so a suspended context recovers as soon as the browser allows it.
- Service worker v82.

# GhostBox 0.13.2

- **Fullscreen mode polish**: artwork (or monogram placeholder / creator icon) now fills the whole screen (`object-fit: cover`); the GIF visual fills too. The Artwork/Spirals/GIF/settings tabs fade out and in together with the bottom transport bar.
- **Words detached from spirals**: centre-word overlay now works over Artwork, Spirals and GIF alike (with a Show centre words toggle), and fades in and out smoothly (0.45 s opacity + scale transition) instead of snapping.
- **Scatter words**: new optional layer of small one-word phrases popping up at random screen positions and drifting/fading — separate list, every (s), shows (s), transparency, size and colour, toggle on/off.
- Service worker v81.

# GhostBox 0.13.1

- **Spiral renderer rewritten**: single prerendered offscreen bitmap (supersampled to device pixel ratio, capped 2600 px) spun inside one canvas loop with delta-time angle accumulation — no CSS keyframe restart, no seam/jump, no huge-layer jitter; audio pulse folded into the same transform. Vignette added for depth.
- **Fullscreen visual fills the whole viewport**; Artwork/Spirals/GIF tabs and transport float over it. **Progress bar + controls now auto-hide** and appear on mouse move or tap (fade after ~2.6 s idle).
- **Live settings**: every field in the ⚙ panel applies as you drag/type (spiral rebuild debounced ~70 ms), no need to close the panel.
- Service worker v80.

# GhostBox 0.13.0

- **Fullscreen visual mode** (⛶ in the Now Playing header): full-screen overlay with **Artwork / Spirals / GIF** tabs (GIF tab appears when a `loop.gif` is served), playback controls (repeat, -10 s, play/pause, +30 s, volume), a scrub bar with elapsed/total time, and a fullscreen button.
- **Spiral visualiser**: prerendered gradient spiral (`twists`, `curve`, `arm width`, `opacity`, inner/outer colours) rotated by a CSS animation (`spin` seconds, clockwise or counter-clockwise), with an editable **overlay words** cycler (one word/phrase per line, interval, duration, size, opacity, colour, random or ordered) — settings persist per device (`gbfsset`) and are editable in the ⚙ panel.
- **Pulse**: when enabled, the active visual (spiral, artwork or GIF) gently pulses with the audio envelope.
- Service worker v77.

# GhostBox 0.12.3

- **Data Saver toggle in Offline Downloads**: when on, saving tracks offline (single, playlist/chip, select-batch, auto-favourites, smart downloads) is refused while the browser reports a cellular connection, with a toast; a long batch pauses midway if the connection switches to mobile data. Uses `navigator.connection.type === "cellular"` (Android Chrome; iOS Safari doesn't expose it).
- Service worker v75.

# GhostBox 0.12.2

- **Playlist offline button moved inside the playlist chip**: the separate ↓ chip is gone; each manual/smart/auto chip shows a small ↓ at the end of its name, which turns into ✓ once every track in that playlist is saved offline. Clicking the icon saves; clicking the name opens the playlist.
- **Accent colour now applies to every drawn element**: waveform played bars, loop highlight, spectrum bars, spiral, EQ curve and the monogram placeholder art all read the live accent tokens (canvas helpers `accRgb`/`accHex`/`accHiHex`), and the current placeholder art redraws immediately when you pick a new accent.
- Service worker v74.

# GhostBox 0.12.1

- **Collapsible playlists row**: "Playlists (N) ▾" toggle hides/shows all playlist chips and the + buttons; remembered per device (`gbplcollapse`). The count shows manual + smart/auto playlists.
- **"＋ Add All to Playlist"** button next to Play All Shown adds everything currently shown to a playlist in one request (new server action `addmany`); hidden automatically while a playlist or smart playlist view is open.
- Service worker v72.

# GhostBox 0.12.0

- **Plays and telemetry now reconcile**: the telemetry `start` event is emitted on the audio element's `play` event (the same moment a play is counted) instead of on the `play()` call, so blocked/failed starts no longer create ghost sessions and On Repeat/heatmap/self-check see only real plays.
- **Windows bulk helper now does the loudness pass too**: `captions-bulk.ps1` runs a ReplayGain pass with the bundled ffmpeg (`ebur128`) before the captions pass, posting gains to the new `POST /api/rgbatch` (pending list at `GET /api/rg/pending`); new `run-loudness.cmd` for loudness only. Much faster than the Pi.
- Service worker v69.

# GhostBox 0.11.0

- **Auto playlists** (`+ Auto` button): YouTube-Music-style mixes computed live from your listening — **Replay Mix** (most played overall), **On Repeat** (most played in the last 7 days, from new `plays7d` state), **Discover Mix** (unplayed picks from the DJ model), **Favourites Mix** and **Fresh Mix** (added in the last 30 days). Chips carry an **AUTO** badge; tick/untick in the + Auto dialog to enable or remove; size selectable in 25-track steps up to 100; each has the usual ↓ offline button.
- **Loudness scan is now a background thing**: runs automatically while files are unmeasured (no Tools button); status and Pause/Resume live in Tools → Library Cleanup. `GET /api/rgscan` reports progress.
- **Mobile Tools menu scrolls with the page**: on ≤768 px it renders in page flow instead of fixed positioning, so long menus can be scrolled.
- Service worker v68.

# GhostBox 0.10.1

- **Fixed the accent theme defaults**: the accent-token refactor left self-referencing CSS variables (`--acc: var(--acc)`) in all three `:root` blocks, which made custom properties resolve to nothing. Restored `--acc: #a875ff` and `--acc-hi: #c49dff`, so the default purple accent (buttons, brand "oo" letters, star, scrollbar) and the cool/purple highlights are back. Service worker v66.

# GhostBox 0.10.0

- **Accent colour picker** (Tools > Accent Colour): full-spectrum colour input plus RGB sliders and presets; applies live and is remembered per device; Reset returns to the default theme.
- **Replay heatmap on the waveform**: the 10-second listen buckets from playback telemetry are fetched per track (`GET /api/heatmap?id=`) and drawn as a soft pink glow behind the bars where you tend to re-listen. Cached per session.
- **Triage inbox**: new Inbox chip lists unplayed tracks not yet handled, with Keep (dismiss from inbox) and Hide (excluded from lists, shuffle and DJ until Tools > Show Hidden is on). Server-side marks `GET /api/mark?kind=kept|hidden&id=&on=`.
- **Loudness scan** (Tools > Loudness Scan — click again to stop): background worker measures integrated loudness with ffmpeg `ebur128` for files without a stored gain and writes `rg_gain` (new `rg_scanned` column), so the ReplayGain toggle evens out the whole library. Opt-in, low-priority, resumable; status at `GET /api/rgscan`.
- **Smarter smart playlists**: new rules for tag, thumbs up/down, min plays, added-within days, and a **DJ Mix** rule that ranks candidates by the live DJ model; one-click `+ DJ Mix` button creates a dynamic 25-track mix.
- **Library cleanup (Tools > Library Cleanup)**: buried dialog with optional creator and title-contains scope; finds duplicate clusters by normalised title + duration within ~1 s, and lists files missing art; duplicates can be moved to `<data_dir>/trash/` (POST `/api/deletefile`), the DB row is dropped and the index reloaded.
- **Captions export**: ↓ SRT and ↓ VTT buttons in the Now Playing Captions pane for the current track's segments.
- Service worker v62.

# GhostBox 0.9.0

- **DJ model v2 — smarter suggestions, still off by default**:
  - a small pairwise logistic model trained locally on completed-vs-skipped plays over creator, category, series, tags, duration, time-of-day and transcript-keyword features (cold-start tracks get scored from those features);
  - blended with the per-track heuristic (favourites, thumbs, came count, completion/skip rates, novelty, play fatigue);
  - per 6-hour-bucket scores, so late-night picks differ from daytime ones;
  - a next-track Markov table learned from session order ("what usually follows this track"), followed about half the time in DJ mode;
  - 8% exploration of unheard tracks so new uploads surface and feed back;
  - new `GET /api/dj/stats`: 7-day self-check comparing DJ-picked vs manually chosen tracks (completion rate, skip rate, average listened fraction) plus favourites/thumbs/came counts and start sources.
- Model rebuilds lazily every 6 h (~0.3 s on the Pi). Service worker v61.

# GhostBox 0.8.3

- **Click the Now Playing art to toggle fill / fit**: default still fills the square (crop); clicking the art switches to showing the whole image inside the same square with a smooth 0.24 s scale transition, and back. Remembered per device (`gbartfit`).
- **Click the time readout to toggle remaining / total**: the right-hand time now switches between `-m:ss` remaining and `/ m:ss` total length on click, like YouTube. Remembered per device (`gbtotal`).
- Service worker v60.

# GhostBox 0.8.2

- Mobile Now Playing layout: the cover art is now a large centred square (min(210px, 62vw)) above a centred title/subtitle, like the desktop sheet, instead of a 68px thumbnail beside the text. Service worker v59.

# GhostBox 0.8.1

- **Loop GIF now shows over the monogram placeholder artwork**: tracks without cover art were hiding the GIF because the no-art CSS rule hid every image in the art box. The GIF renders above the initials placeholder (and the spectrum still renders above the GIF).
- **Consistent creator monogram placeholders**: every no-art slot (cards, Now Playing, mini-player, queue rows, history) now uses the same initials rule (Jean Blue → JB, blank creator → GB). The mini-player, queue and history used to show the generic server placeholder or the first two letters instead.
- Service worker v58.

# GhostBox 0.8.0

- **Loop GIF is now a generic, optional feature**: place a GIF named `loop.gif` in the data directory (or the web directory) and a "Loop GIF" switch appears in Audio FX; GET /loop.gif serves it (404 when absent, and the switch stays hidden). No GIF is bundled.
- **Spectrum overlay now sits above the GIF/art effects layer** (z-index 4 vs 3), so the spectrum bars draw on top of a Loop GIF.
- Service worker v55.

# GhostBox 0.7.8

- **Seeking to the end no longer skips the track**: dragging the scrubber into the last 1.5 s used to fire "ended" and jump to the next track; it now parks just before the end on the current track (play from there restarts the track). Play/pause buttons share a togglePlay helper.
- **Keyboard shortcuts no longer steal letters from text fields**: typing "l" (or "n") in a bookmark/sample/tag/search label used to trigger the A-B loop shortcut while Now Playing was open. Inputs now swallow shortcuts; Escape leaves the field without closing the sheet.
- **Richer local playback telemetry** (still batched, offline-queued, never leaves the server): listened-seconds heatmap per 10 s bucket on each play, seek direction (from/to/dir), how a track started (`via`: manual/next/auto/back/playall/roulette/captions), previous track id, session id/index/gap, visibility, DJ flag, position at thumbs/came time, and search queries. Storage stays in `playback_events` meta JSON.
- Service worker v54.

# GhostBox 0.7.7

- Back/previous in the Now Playing sheet now uses the same rule as the mini-player: past 5 seconds it restarts the current track, within the first 5 seconds it goes to the previous track in session history. (It was still hard-wired to restart.) Media Session previous, swipe-right and the 5 s rule unchanged. Service worker v53.

# GhostBox 0.7.6

- Captions tab has no separate on/off toggle: opening the Captions tab in More Controls is the signal (captions load and show immediately), leaving the tab or closing Now Playing turns them off. Service worker v51.

# GhostBox 0.7.5

- Captions moved into the More Controls drawer as a fourth tab (Clips & Loops · Audio FX · Track · Captions) instead of sitting above it: the Captions: Off/On toggle and the previous/current/next line box live there now. Service worker v50.

# GhostBox (next)

- CI + Release now run `scripts/check_branding.sh`: a hard guard that fails the build if the public tree references the private personal build (code, docs, scripts, workflows, file paths). Run it by hand before tagging.

# GhostBox 0.7.3

- Branding clean-up: removed leftover references to the private personal build from the captions code and tools (captions helper only reads `GHOSTBOX_CAPTIONS_CMD` now; script comments/temp folder renamed), and refreshed the shell cache / asset version query for the GhostBox web app.

# GhostBox 0.7.2

- tinyasr-helper now locates ffmpeg reliably on Windows: `CAPTIONS_FFMPEG` env override, then an `ffmpeg.exe`/`ffmpeg` sitting next to the helper, then PATH. Fixes "ffmpeg spawn: program not found" when the helper is run outside a terminal that has ffmpeg on PATH. README notes the requirement.

# GhostBox 0.7.1

- **Bulk transcription from a faster machine** (e.g. Windows 11): new `GET /api/captions/pending?limit=N` and `POST /api/captions` (stored only if the file mtime still matches). Ships `tools/captions-bulk.ps1` (Windows PowerShell) and `tools/captions-bulk.py` (macOS/Linux) runners, plus a prebuilt `tinyasr-helper.exe` attached to the release; README explains the workflow. The Pi worker can stay on or off.
- Helper release profile now uses `panic = "abort"` (smaller/faster binary).

# GhostBox 0.7.0

- **Captions (optional, bring your own tinyasr)**: the server runs an external transcription helper one file at a time in the background (newest first, files over an hour last, low CPU priority) and stores sentence segments in SQLite. New endpoints: `GET /api/captions?id=` (segments + ready flag) and `GET /api/capsearch?q=` (transcript search). Player: a Captions toggle in Now Playing shows the current line with prev/next (click to seek); typing in the search box shows "In captions" hits that jump straight to the moment. Off by default: set `GHOSTBOX_CAPTIONS_CMD` (plus `CAPTIONS_MODELS_DIR`) to the bundled `tools/tinyasr-helper` crate you build yourself after downloading the tinyasr models, per the README. Nothing is transcribed or sent anywhere without that.
- Service worker v48.

# GhostBox 0.6.3

- One-click clear: a small × sits inside the right end of the search bar whenever there is text; clicking it empties the search and restores the list (the "/" shortcut hint hides while typing). Service worker v47.

# GhostBox 0.6.2

- DJ mode is now one click to play: turning DJ on also switches shuffle on (DJ is a shuffle policy) and, if nothing is playing, starts a DJ-weighted pick straight away. Service worker v46.

# GhostBox 0.6.1

- DJ model: favourites now weigh as much as an explicit thumbs-up, and a creator whose tracks you favourite often gets a small affinity boost. Client DJ weighting also lifts favourited picks slightly.
- Now Playing utility row reworked to a single even row that fits favourites, thumbs up/down, speed, A-B, queue (and the extra counter in builds that have one); "Came ×N" label kept to one line.
- Cache-busting asset query strings (`app.js?v=44`, `app.css?v=45`) so phones pick up new builds on the first reload; service worker v45.

# GhostBox 0.6.0

- **Thumbs up / thumbs down** per track (`/api/rate`), stored in state and used by DJ picks; dislikes excluded.
- **DJ mode** (Tools): server-side scoring model over local playback events (`/api/dj`), rebuilt lazily every 6 h: completion rate, skip rate, favourites, thumbs, recency, play-count fatigue and per-creator affinity. Shuffle weights by that score when enabled.
- **Downloads manager** (Tools → Offline Downloads): every offline track with real cached size, per-track remove, totals, Clear All; plus **Smart Downloads** — keep-at-most N tracks or an MB cap, auto-saving top DJ picks offline in the background.
- **PWA share target** (`/share`, background, no button): sharing a link from the phone sends it to the importer.
- **Playlist portability**: export/import playlists and smart playlists as JSON.
- **Privacy + encryption**: optional AES-256-GCM passphrase encryption for Backup/Restore exports (PBKDF2-SHA256, 210k iterations); security headers on every response (CSP, nosniff, no-referrer, DENY framing, permissions policy); SQLite file kept owner-only (0600); README Privacy section and SECURITY hardening notes.
- Service worker v43.

# GhostBox 0.5.2

- Playlists: every playlist chip (and smart playlist chip) now has a small ↓ button that saves the whole playlist offline without opening it; smart playlists also get a "↓ Offline All" button in their header, like normal playlists. Service worker v42.
- New Tools setting **Auto-Offline Favourites**: when on, any track you favourite is saved offline automatically (and turning it on immediately saves your existing favourites). Per device (`gbautofav`).

# GhostBox 0.5.1

- Offline notice fix: the "Offline — changes will sync when reconnected" toast now appears once per disconnect instead of on every queued request, and re-arms only after a real reconnect flushes the outbox. Service worker v41.

# GhostBox 0.5.0

- **Offline mode**: when the server is unreachable (or via Tools → Offline Mode toggle) the app boots from a cached library snapshot and shows only tracks saved offline, exactly as before otherwise. Mutating actions made offline (progress, play counts, history, favourites, listen time, playlists/tags changes) are kept in an outbox (localStorage) and replayed automatically when the server comes back; the app re-checks `/healthz` every 20s and while offline keeps the current cached audio playable via the service worker.
- **Playback telemetry**: the player records structured playback events (start / stop with listened seconds, position, completed/skipped, ended, seek, skip-next, favourite — plus the browse context at start: search query, filters, shuffle/repeat/rate, playlist) and batches them to a new `playback_events` SQLite table via `POST /api/telemetry` (`GET /api/telemetry?limit=&id=` to read back). Intended for offline-aware recommendations by an agent later.
- **Artwork flicker fix**: switching tracks now clears the old cover instantly and swaps in the new one once decoded (Now Playing big card + player-bar preview) instead of showing the previous track's icon until the new image loads.
- Dialog/popup backdrop close, single download menu and other 0.4.x polish included.

