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

