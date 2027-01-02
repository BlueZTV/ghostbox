# GhostBox

[![CI](https://github.com/BlueZTV/ghostbox/actions/workflows/ci.yml/badge.svg)](https://github.com/BlueZTV/ghostbox/actions/workflows/ci.yml)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/BlueZTV/ghostbox?color=a06bff&label=release)](https://github.com/BlueZTV/ghostbox/releases)
[![Docker](https://img.shields.io/badge/Docker-compose%20ready-2496ED?logo=docker&logoColor=white)](docker-compose.yml)
[![PWA](https://img.shields.io/badge/PWA-installable-5A0FC8)](ghostbox-web/manifest.webmanifest)

**Self-hosted audio library and PWA player in one Rust binary, reading a folder of MP3s.**

Point it at a library folder and open it in a browser. You get a dark, purple-accented media player with playlists, tags, waveforms, offline playback and a lock-screen remote. No accounts, no cloud, no JS build step. The server is Rust (axum + SQLite) compiled to a ~5 MB binary, and the client is a PWA that installs from the same origin.

GhostBox is built around creator libraries. A folder tree of `<Creator>/<Category>/<Track>.mp3` works for podcast archives, YouTube channels, ASMR, music collections, or anything you can sort by creator.

`+ Add Creator` takes a link. Paste a YouTube channel, playlist or single video, or a URL from any site [yt-dlp](https://github.com/yt-dlp/yt-dlp) handles, and the built-in Rust importer (part of the `ghostbox` binary) lands each item as an MP3 with metadata and cover art under `<Creator>/<Category>/`. The same import runs from a shell with `ghostbox import <url> [--category NAME]`.

Running this with an AI agent? [AGENTS.md](AGENTS.md) has a step-by-step install, verify and manage guide written for agents.

## Screenshots

<img src="docs/screenshots/library.png" alt="Library grid" width="860">

<img src="docs/screenshots/now-playing.png" alt="Now Playing" width="860">

| Listening stats | Tag manager |
|---|---|
| <img src="docs/screenshots/stats.png" alt="Listening stats with heatmap" width="420"> | <img src="docs/screenshots/tag-manager.png" alt="Tag manager" width="420"> |

<p><img src="docs/screenshots/mobile-library.png" alt="Mobile library" width="240"> &nbsp; <img src="docs/screenshots/mobile-now-playing.png" alt="Mobile Now Playing" width="240"></p>

## Features

### Library and browsing
- **Folder scan.** Reads `<Creator>/<Category>/.../<Track>.mp3`, `<Creator>/<Track>.mp3` or loose tracks in the root. A `-Library` suffix is stripped from creator names. Rescans run every 15 s, check mtime and size only, and never rebuild the whole index.
- **Filters and search.** Creator, category, custom tags, favourites, unplayed and offline, plus live search over titles, creators, categories and tags.
- **Playlists.** Manual playlists and rule-based smart playlists (creator, category, duration, favourites, never played, limit). Drag to reorder the queue, `+ Queue` and `+ Playlist` on every card, multi-select batch actions.
- **Continue Listening rail, Recently Played, listening stats, Most Played, play counts.**
- **Roulette.** Play a random track from everything or from the current filter.
- **Thumbs up / thumbs down.** Rate any track from Now Playing; dislikes are excluded from DJ picks.
- **DJ mode.** A server-side model, rebuilt from local playback events every six hours, scores every track (completion rate, skips, favourites, thumbs, how long since you last played it) plus a per-creator affinity, and shuffle picks weight by that score. It all stays local.
- **Smart downloads.** Set a track count or a size cap and the app auto-saves its top DJ picks offline in the background until the limit is reached. A downloads manager shows every offline copy with its real size and removes them one by one.
- **Playlists in and out.** Export or import playlists and smart-playlist rules as JSON.
- **PWA share target.** Share a link from your phone and the importer picks it up in the background - no button, no prompt.
- **Keyboard and mobile.** Ctrl+K command palette, `/` for search, space for play/pause, n and p for next and previous, f for favourite. Phones get a compact layout with numbered filter groups and a Tools menu.

### Playback
- **HTTP Range streaming** with instant seeking and `?dl=1` downloads.
- **Waveform scrubber.** 100 bins per track, cached in SQLite, with A-B loop highlighting and jumpable bookmark and loop chips.
- **A-B loops and bookmarks** saved server-side.
- **Sample bank.** Save any clip from Now Playing, play it in one tap, chain or loop samples, export it as MP3 with a stream copy.
- **Sleep timer** (minutes, end of track, 10 s fade), shuffle, repeat (none, all, one) and playback speed from 0.75x to 2x.
- **Sound shaping.** Volume boost from 0 to +18 dB with a soft limiter, 3-band EQ with presets, ReplayGain 2.0 auto-levelling, live spectrum bars and optional crossfade (off, 2, 4 or 6 s).
- **Fullscreen visual mode**: Artwork / Spirals / GIF tabs with configurable gradient spiral, spinning speed, editable overlay words and audio-reactive pulse, plus in-overlay transport controls.
- **Auto playlists**: live mixes from your own telemetry (Replay, On Repeat (7 d), Discover, Favourites, Fresh) with an AUTO badge and 25/50/75/100 sizing.
- **Accent colour** picker (full-spectrum input, RGB sliders, presets) and a **replay heatmap** drawn on the waveform from local listen telemetry.
- **Loop GIF (optional, bring your own).** Drop a GIF named `loop.gif` in the data directory (or the web directory) and a **Loop GIF** switch appears in Audio FX: it plays over the album art in Now Playing, with the spectrum overlay drawn above it. Nothing is bundled; without the file the switch stays hidden.
- **Lock-screen and headset controls** through MediaSession: artwork, play/pause, next/prev, seek.
- **Deep links.** `#track=<id>&t=<sec>` opens straight at a timestamp, and Copy Timestamp Link builds them for you.
- **Touch extras.** Swipe the mini-player to skip or go back, Keep Screen Awake, next-track preload for near-gapless playback.

### State, sync and offline
- **SQLite store in WAL mode** for files, favourites, plays, history, playlists, smart playlists, tags, bookmarks, loops and samples, with JSON backup and restore.
- **Sync Code.** Per-device playback progress under a shared code, so you can resume on another device without an account.
- **Installable PWA.** Service-worker shell cache and offline track saving. Saved tracks keep HTTP 206 Range support so they still seek, and an offline filter chip lists them.
- **Add Creator from a URL.** YouTube channels, playlists and videos plus other supported sites, through the built-in Rust importer (it shells out to `yt-dlp` on PATH; no Python in this repo). Set `GHOSTBOX_ADD_CREATOR_CMD` to use a different importer, or `GHOSTBOX_FETCH_CMD` for a fetch hook.
- **Creator icons for coverless tracks.** Put `<Creator>.jpg` in the pfp folder and the Tools / Creator Icons toggle swaps the GB placeholder for that picture.
- **Tag manager.** Tools / Tag Manager lists each tag with its count, renames or deletes across the library, and applies or removes a tag on the current selection.
- **Smart shuffle.** Shuffle weights picks toward unplayed tracks, with a per-device toggle back to plain random.
- **Listening heatmap.** A 16-week calendar of minutes played, counted from real playback time.
- **Housekeeping.** Tools / Rescan Library wakes the scanner. The server writes a nightly SQLite backup at 04:15 and keeps the last 14.

## Performance

It is built to be stupid fast. Measured on a Raspberry Pi 4B with 3,691 tracks (1,600+ minute-long MP3s, 40+ GB):

| What | Number |
|---|---|
| Server start to ready (SQLite open, scan, precompress, cache) | 0.27 s |
| Full library rescan (3,691 files, incremental check) | ~40 ms |
| `/api/index.json`, 3,691 items, 435 KB raw | pre-built and pre-compressed in memory: 129 KB brotli, served in 1 to 3 ms |
| Repeat index request | 0 bytes, `ETag` then `304 Not Modified` |
| Audio Range request, first 128 KB | ~1.2 ms, `206` with `Accept-Ranges`, `If-Range`, `TCP_NODELAY` |
| Cover art | RAM cache plus ETag/304, under 1 ms |
| Waveform, 100 bins | first build ~4 s (streamed 4 kHz ffmpeg downmix, bounded concurrency, in-flight dedupe), then 1 ms from the SQLite cache with ETag/304 and 7-day `stale-while-revalidate` |
| Idle footprint | ~20-40 MB RSS, one ~5 MB binary |

The index is serialized once and cached as compressed bytes, so no request rebuilds JSON. It comes from memory with ETag and 304 handling. Hot routes use a typed serializer and skip the intermediate value tree. The browser shell is precompressed with brotli and RAM-cached. SQLite runs in WAL mode with incremental scans and a `kv` table for user state. Playback progress never bumps the index revision, so timestamps do not trigger a recompress. Waveforms stream, cache and revalidate instead of being recomputed, and a background worker pre-warms missing ones between idle moments. No ORM, no browser framework, no build step: one binary, a folder of MP3s and one SQLite file.

## Quick start

```bash
mkdir -p library
# put audio under library/ using the layout below
docker compose up -d
```

Open http://127.0.0.1:8420. The compose file publishes the port on localhost only.

Or run the published multi-arch image:

```bash
docker run -d --name ghostbox -p 127.0.0.1:8420:8420 \
  -v /srv/media:/library:ro -v ghostbox_data:/data \
  ghcr.io/blueztv/ghostbox:latest
```

## Library layout

Point `GHOSTBOX_LIB_DIR` at the library root.

```text
library/
  Synthwave/
    Albums/
      Night Drive.mp3
      Deluxe/
        Bonus.mp3
    Single.mp3
  Podcasts/
    Tech/
      Episode 1.mp3
  loose-track.mp3
```

| Path | Creator | Category |
|---|---|---|
| `<Creator>/<Category>/<Track>.mp3` | Creator | Category |
| `<Creator>/<Category>/<Subfolder>/<Track>.mp3` | Creator | Category |
| `<Creator>/<Track>.mp3` | Creator | General |
| `<Track>.mp3` | Library | General |

If a top-level folder ends in `-Library`, that suffix is stripped from the displayed creator name. Otherwise the folder name is used as is.

Categories are not a fixed list: the folder name under each creator is the category, defaulting to `General`. Name them whatever fits your library (for example `Podcasts`, `ASMR`, `Audiobooks`, `Music`, `Ambient`). The import tool writes new items to `General` unless you pass `--category`, and the demo library in the screenshots uses `Ambient`, `Sleep`, `Focus` and `Synth`.

## Environment variables

| Variable | Default | Meaning |
|---|---|---|
| `GHOSTBOX_LIB_DIR` | `./library` (`/library` in Docker) | Library root |
| `GHOSTBOX_DATA_DIR` | `./data` (`/data` in Docker) | SQLite database and thumbnail cache |
| `GHOSTBOX_WEB_DIR` | `ghostbox-web` (`/app/ghostbox-web` in Docker) | Frontend files |
| `GHOSTBOX_BIND` | `0.0.0.0` | Listen address |
| `GHOSTBOX_PORT` | `8420` | Listen port |
| `GHOSTBOX_DB_PATH` | `<data>/ghostbox.db` | SQLite path |
| `GHOSTBOX_ADD_CREATOR_CMD` | unset (built-in importer) | External command run for `+ Add Creator` instead of the built-in Rust importer, with the submitted URL as `$1`. |
| `GHOSTBOX_FETCH_CMD` | unset | Optional fetch hook, URL as `$1`. |
| `GHOSTBOX_SCAN_INTERVAL_SECS` | `15` | Background rescan interval |
| `GHOSTBOX_FFPROBE` | `ffprobe` | ffprobe binary |
| `GHOSTBOX_BACKUP_DIR` | `<data>/backups` | Nightly SQLite backup folder (04:15 local, plus one at startup if stale) |
| `GHOSTBOX_BACKUP_KEEP` | `14` | How many nightly DB backups to keep |
| `GHOSTBOX_PFP_DIR` | `<data>/pfps` | Per-creator images (`<Creator>.jpg`) for the creator icons cover fallback |

## Run without Docker

Needs Rust 1.85+ and, optionally, ffmpeg/ffprobe for durations, waveforms and clip export.

```bash
cargo build --release --locked
GHOSTBOX_LIB_DIR=./library GHOSTBOX_DATA_DIR=./data GHOSTBOX_BIND=127.0.0.1 ./target/release/ghostbox
```

## Agent access (MCP)

`ghostbox-mcp` is a Model Context Protocol server over stdio, built into the release next to `ghostbox`. It speaks to the GhostBox HTTP API, so an AI agent can do things like "add this creator" or "find that track and put it in a playlist". One Rust binary, nothing else to install: the MCP transport is newline-delimited JSON-RPC on stdin/stdout.

| Tool | What it does |
|---|---|
| `library_overview` | Library stats: tracks, creators, categories, runtime, favourites, playlists |
| `list_creators` | Every creator with track count and total runtime |
| `search` | Search by text, creator or category, returns track ids |
| `add_creator` | Import a creator from a URL (waits for the import and returns its log) |
| `add_creator_status` | Current status and log of the import task |
| `rescan` | Ask the server to rescan the library folder now |
| `list_playlists` | Playlists and smart playlists with counts |
| `playlist` | Create or delete a playlist, add or remove a track |
| `tag_track` | Add or remove a tag on one track |
| `fav` | Favourite or unfavourite a track |

Register it in any MCP client (Claude Desktop, Hermes, opencode, ...), pointing `command` at the `ghostbox-mcp` binary from the release or at `target/release/ghostbox-mcp` after `cargo build`:

```json
{
  "mcpServers": {
    "ghostbox": {
      "command": "/path/to/ghostbox-mcp",
      "env": { "GHOSTBOX_URL": "http://127.0.0.1:8420" }
    }
  }
}
```

Environment: `GHOSTBOX_URL` is the server base URL (default `http://127.0.0.1:8420`). `GHOSTBOX_TOKEN` is sent as a Bearer token when the server sits behind an authenticating proxy or Cloudflare Access service token.

Try: *"How big is my library? Add this creator: https://www.youtube.com/@channel"* or *"Search for episode 12 and add it to the Podcasts playlist."* Point `GHOSTBOX_URL` at any running GhostBox server.

## Captions (optional)

Search inside what was said, and read along in Now Playing. GhostBox does **not** bundle any speech model: captions stay off until you download [tinyasr](https://github.com/dkaraush/tinyasr) and its models yourself.

1. Download the tinyasr model files (`models/en-es-it-pt.tzf.gz`, `models/tinypar.tpar.gz`, `models/silero_vad.onnx.gz` from that repository) and `gunzip` them into one folder, for example `~/.config/ghostbox/models/`.
2. Build the helper in this repo: `cargo build --release --manifest-path tools/tinyasr-helper/Cargo.toml` (Cargo fetches the tinyasr crate from GitHub).
3. The helper needs `ffmpeg` on PATH (or set `CAPTIONS_FFMPEG=/path/to/ffmpeg`, or drop `ffmpeg`/`ffmpeg.exe` next to the helper).
4. Start GhostBox with `GHOSTBOX_CAPTIONS_CMD=/path/to/tinyasr-helper` and `CAPTIONS_MODELS_DIR=/path/to/models`. Optional: `CAPTIONS_THREADS` (default 3), `CAPTIONS_BEAM` (default 4).

The server then transcribes one file at a time in the background at low priority: newest files first, files over an hour last. On a Raspberry Pi 4 that is roughly 3 to 5 times realtime, so a 1200-hour library is a slow overnight/weekend job; a desktop is far faster. Turn the viewer on with **Captions: On** in Now Playing; transcript matches appear under the search bar as "In captions" and jump to the matching timestamp. Everything runs locally; no audio leaves your machine.

### Bulk-transcribe on a faster computer (e.g. Windows)

The server queues the backlog and accepts captions produced elsewhere, so a laptop can push through the whole library much quicker than the Pi:

- `GET /api/captions/pending?limit=N` lists files still needing captions (id, mtime, title, creator, series).
- `POST /api/captions` with `{"id","mtime","segments":[{"s","e","t"}]}` stores the result (the mtime must still match the file; stale results are refused).

Two ready-made runners are in `tools/`: `captions-bulk.ps1` for Windows 11 PowerShell and `captions-bulk.py` for macOS/Linux. On Windows, grab `tinyasr-helper.exe` from the GitHub release (or build `tools/tinyasr-helper`), put the gunzipped models in a `models` folder next to it, then:

```powershell
.\tools\captions-bulk.ps1 -Server http://192.168.1.140:10112 -Helper .\tinyasr-helper.exe -Models .\models
```

It pulls a batch, downloads each file over LAN, transcribes locally and posts the segments back; run it from anywhere that can reach the server (LAN works without a browser login; remote access through Cloudflare Access would need a browser session). The Pi's own worker can stay on or off: set `GHOSTBOX_CAPTIONS_CMD` only when you want the Pi to keep going overnight. On a modern laptop expect 30-150x realtime, so the whole 1,600-hour library is an evening's job.

## Privacy

GhostBox is built to keep everything on your own machine:

- **No telemetry leaves the server.** Play counts, listening history, playback events, progress, favourites and ratings are stored only in the local SQLite database. There is no analytics, no crash reporting, no third-party request of any kind from the app or the server.
- **No accounts, no tracking.** No cookies, no identifiers, no fingerprinting. The app is a static page plus your own audio files.
- **Transport encryption** comes from whatever you put in front of it (Cloudflare Tunnel with Access, Tailscale, or an authenticating reverse proxy). Responses carry `Referrer-Policy: no-referrer`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY` and a locked-down Content-Security-Policy.
- **State at rest**: the SQLite database and the library directory are regular files on your disk; the server keeps the database file owner-only (0600). For full at-rest protection use your OS's disk or home-directory encryption.
- **Encrypted backups (optional)**: the Backup/Restore dialog can encrypt the export with AES-256-GCM using a passphrase you choose (PBKDF2-SHA256, 210k iterations). The passphrase never leaves your device.
- **Offline mode stays local**: offline copies are cached in your browser only, and offline changes queue on-device until the server is reachable again.

## Security

GhostBox has no login of its own, so never publish port 8420 straight to the internet. Keep it behind one of these:

- Compose mapping stays at `127.0.0.1:8420:8420` for local-only use.
- Cloudflare Tunnel with Cloudflare Access: run `cloudflared` on the same host, point the tunnel at `http://127.0.0.1:8420`, and require an Access login (email code, passkey or identity provider) before traffic reaches GhostBox.
- Tailscale: keep GhostBox on localhost or the tailnet and reach it over Tailscale instead of opening a router port.
- A reverse proxy such as Caddy: terminate HTTPS there, add authentication, and proxy to `127.0.0.1:8420`.

The library volume is mounted read-only. Application state lives in the `ghostbox_data` volume.

## License

MIT. See [LICENSE](LICENSE). Contributions welcome, read [CONTRIBUTING.md](CONTRIBUTING.md); security reports go through [SECURITY.md](SECURITY.md).
