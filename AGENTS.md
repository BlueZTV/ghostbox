# AGENTS.md

Instructions for an AI agent installing, running or maintaining GhostBox. If you are an agent asked to "set up GhostBox", "add creators to GhostBox" or "manage the GhostBox server", work through this file top to bottom, run the verification steps, and only then report success.

GhostBox is a self-hosted audio library: one Rust binary (`ghostbox`) that scans a folder of MP3s and serves a PWA media player plus a JSON API. A second binary (`ghostbox-mcp`) exposes the same API as MCP tools over stdio. State is a single SQLite file in `GHOSTBOX_DATA_DIR`. There is no Node build, no database server and no cloud account.

## 1. Install

Dependencies: `ffprobe`/`ffmpeg` from the ffmpeg package for durations, waveforms, cover art and clip export, and `yt-dlp` on PATH only if the user wants `+ Add Creator` from video sites (the importer is built into the `ghostbox` binary; no Python code ships in this repo).

### From a release tarball (recommended)

Pick the asset that matches the machine (`aarch64` for Raspberry Pi 4/5, `x86_64` for most servers):

```bash
curl -fsSL https://api.github.com/repos/BlueZTV/ghostbox/releases/latest \
  | grep -Eo '"browser_download_url": "[^"]+(aarch64-unknown-linux-gnu|x86_64-unknown-linux-musl)[^"]+"' \
  | cut -d'"' -f4 | head -1 | xargs curl -fLO
tar xzf ghostbox-*.tar.gz
cd ghostbox-*/
sudo install -m 755 ghostbox ghostbox-mcp /usr/local/bin/
sudo mkdir -p /opt/ghostbox
sudo cp -r ghostbox-web tools /opt/ghostbox/
```

No extra directories are needed for `+ Add Creator`: the importer is built into `ghostbox` (also runnable as `ghostbox import <url> [--category NAME] [--lib DIR]`).

### With Docker

```bash
git clone https://github.com/BlueZTV/ghostbox.git && cd ghostbox
docker compose up -d --build
```

Compose binds `127.0.0.1:8420:8420` and mounts `./library` read-only at `/library`.

### From source

```bash
cargo build --release --locked
```

This produces `target/release/ghostbox` and `target/release/ghostbox-mcp`.

## 2. Configure and run

All settings are environment variables. The defaults are chosen for a local install.

| Variable | Default | Notes |
|---|---|---|
| `GHOSTBOX_LIB_DIR` | `./library` | Library root. Must exist or be creatable. |
| `GHOSTBOX_DATA_DIR` | `./data` | SQLite `ghostbox.db`, thumbnails, nightly backups, creator pictures. |
| `GHOSTBOX_WEB_DIR` | `ghostbox-web` | Folder with `index.html`, `app.js`, `app.css`. |
| `GHOSTBOX_BIND` | `0.0.0.0` | Use `127.0.0.1` unless a reverse proxy fronts the app. |
| `GHOSTBOX_PORT` | `8420` | One `ghostbox` per port. Check with `ss -ltn` before starting. |
| `GHOSTBOX_FFPROBE` | `ffprobe` | Full path if ffprobe is not on the service PATH. |
| `GHOSTBOX_ADD_CREATOR_CMD` | unset (built-in importer) | External command replacing the built-in importer for `+ Add Creator`, URL passed as `$1`. |
| `GHOSTBOX_FETCH_CMD` | unset | Optional fetch hook. |
| `GHOSTBOX_SCAN_INTERVAL_SECS` | `15` | Background rescan interval. |
| `GHOSTBOX_BACKUP_DIR` / `GHOSTBOX_BACKUP_KEEP` | `<data>/backups` / `14` | Nightly SQLite snapshot at 04:15 local. |
| `GHOSTBOX_PFP_DIR` | `<data>/pfps` | `<Creator>.jpg` images for the creator icons cover fallback. |

Minimal start command:

```bash
GHOSTBOX_LIB_DIR=/srv/media GHOSTBOX_DATA_DIR=/var/lib/ghostbox \
GHOSTBOX_WEB_DIR=/opt/ghostbox/ghostbox-web \
GHOSTBOX_BIND=127.0.0.1 GHOSTBOX_PORT=8420 ghostbox
```

### systemd unit

```ini
[Unit]
Description=GhostBox audio library
After=network.target

[Service]
ExecStart=/usr/local/bin/ghostbox
Environment=GHOSTBOX_LIB_DIR=/srv/media
Environment=GHOSTBOX_DATA_DIR=/var/lib/ghostbox
Environment=GHOSTBOX_WEB_DIR=/opt/ghostbox/ghostbox-web
Environment=GHOSTBOX_BIND=127.0.0.1
Environment=GHOSTBOX_PORT=8420
Restart=on-failure
RestartSec=15

[Install]
WantedBy=multi-user.target
```

`systemctl daemon-reload && systemctl enable --now ghostbox`.

## 3. Verify before reporting success

Run all four and show the output:

```bash
curl -fsS http://127.0.0.1:8420/healthz
curl -fsS http://127.0.0.1:8420/ | grep -o '<title>[^<]*</title>'
curl -fsS 'http://127.0.0.1:8420/api/search?q=&limit=3'
curl -fsS http://127.0.0.1:8420/api/index.json | head -c 300
```

`/healthz` must return `{"ok":true,"tracks":N,...}`. If `tracks` is 0 the library folder is empty or wrong: check `GHOSTBOX_LIB_DIR` and the layout below. If ffprobe was missing, durations stay empty until it is installed and the server rescans.

## 4. Library layout

```text
<lib>/<Creator>/<Category>/<Track>.mp3      -> creator, category
<lib>/<Creator>/<Category>/<Sub>/<Track>.mp3
<lib>/<Creator>/<Track>.mp3                 -> creator, "General"
<lib>/<Track>.mp3                           -> "Library", "General"
```

Only `.mp3` files are indexed. A trailing `-Library` on a top-level folder is stripped from the creator name. After adding files out of band, call `POST /api/rescan` or wait for the 15 s scanner.

## 5. API cheat sheet

Base URL `http://127.0.0.1:8420`.

| Call | Purpose |
|---|---|
| `GET /healthz` | Liveness, track count, cache stats |
| `GET /api/index.json` | All tracks plus user state (favs, playlists, tags, plays) |
| `GET /api/search?q=&creator=&cat=&limit=` | Filter tracks, returns ids |
| `POST /api/addcreator` `{"url":"..."}` | Start a creator import |
| `GET /api/addcreator/status` | Import state and log (`add.status`, `add.log`) |
| `POST /api/rescan` | Wake the scanner now |
| `GET /api/fav?id=<id>&on=1\|0` | Favourite toggle |
| `POST /api/tags` | `{"action":"add\|remove","id":"<id>","tag":"x"}` or `{"action":"rename\|delete","from":"x","to":"y"}` |
| `POST /api/playlist` | `{"action":"create\|delete\|add\|remove","name":"Mix","id":"<id>"}` |
| `GET /api/backup` | Download all user state as JSON; `POST` restores it |
| `GET /api/settings`, `POST {"cover_fallback":"gb\|creator"}` | Cover fallback mode |
| `GET /api/listen`, `POST {"secs":N}` | Per-day listening seconds for the heatmap |
| `GET /audio?id=<id>` (and `&dl=1`), `GET /art?id=<id>` | Stream audio, download, cover |

Example: add a creator and wait for the log.

```bash
curl -fsS -X POST http://127.0.0.1:8420/api/addcreator \
  -H 'Content-Type: application/json' -d '{"url":"https://www.youtube.com/@somechannel"}'
# poll until add.status is done or error
curl -fsS http://127.0.0.1:8420/api/addcreator/status
```

The importer (Rust, in `ghostbox`; driven by yt-dlp for video sites) takes YouTube channels, playlists and single videos, plus other sites supported by yt-dlp and its own profile scrapers. Downloading a large channel can take many minutes; poll the status endpoint rather than blocking a shell.

## 6. MCP server

`ghostbox-mcp` (same directory as `ghostbox`) speaks MCP over stdio and calls the HTTP API, so an agent can handle natural-language tasks like "add this creator" or "put this track in the Podcasts playlist".

```json
{
  "mcpServers": {
    "ghostbox": {
      "command": "/usr/local/bin/ghostbox-mcp",
      "env": { "GHOSTBOX_URL": "http://127.0.0.1:8420" }
    }
  }
}
```

Environment: `GHOSTBOX_URL` (default `http://127.0.0.1:8420`), optional `GHOSTBOX_TOKEN` (sent as `Authorization: Bearer ...` when a proxy sits in front of GhostBox).

Tools: `library_overview`, `list_creators`, `search`, `add_creator` (url, wait=true by default; polls up to 20 minutes), `add_creator_status`, `rescan`, `list_playlists`, `playlist`, `tag_track`, `fav`.

## 7. Common maintenance tasks

- **Upgrade**: stop the service, replace `ghostbox` and `ghostbox-mcp`, copy the new `ghostbox-web/`, start it, run the section 3 checks. State in `GHOSTBOX_DATA_DIR` survives upgrades.
- **Backup**: `curl -fsS http://127.0.0.1:8420/api/backup > ghostbox-backup.json` exports favourites, playlists, tags, bookmarks, loops, samples and play counts. The server also writes a SQLite snapshot nightly into `GHOSTBOX_BACKUP_DIR`.
- **Lost admin state**: restore via `POST /api/backup` with the JSON file body (`{"state":{...}}`).
- **Port already in use**: pick another `GHOSTBOX_PORT`, update the systemd unit, proxy and any bookmarks, and keep `GHOSTBOX_URL` in sync with the MCP clients.
- **Add Creator button hidden**: `GET /api/index.json` has `has_add_creator`; the built-in importer means it is always true. If an import errors, check `yt-dlp` is on PATH (`ghostbox import <url>` in a shell shows the same log).

## 8. Guardrails

- GhostBox has no authentication. Bind it to `127.0.0.1` or put it behind an authenticating proxy (Cloudflare Tunnel plus Access, Tailscale, Caddy with auth). Never open the port directly to the internet.
- Do not edit `ghostbox.db` directly while the server runs; use the API or `/api/backup` restore.
- Do not delete or rewrite files in the library folder unless the user asks. The scanner only reads them.
- Do not change the default port or bind address without telling the user.
- Report real command output for the section 3 checks; do not claim the install works without them.

License MIT. Repository: https://github.com/BlueZTV/ghostbox
