# Contributing

Thanks for taking a look. Issues and pull requests are welcome.

## Ground rules

- One change per pull request, with a short description of the why.
- Keep the server in Rust (axum + rusqlite, see `src/`) and the client plain HTML/CSS/JS (see `ghostbox-web/`, no framework, no build step).
- Do not add trackers, telemetry, accounts or cloud dependencies.
- Anything user-facing stays site-neutral and free of adult wording.

## Development

```bash
cargo build --release --locked
cargo test --locked
```

Run it against a scratch folder:

```bash
mkdir -p /tmp/gb-lib /tmp/gb-data
GHOSTBOX_LIB_DIR=/tmp/gb-lib GHOSTBOX_DATA_DIR=/tmp/gb-data GHOSTBOX_WEB_DIR=./ghostbox-web GHOSTBOX_BIND=127.0.0.1 GHOSTBOX_PORT=8420 ./target/release/ghostbox
```

Optional tools: `ffprobe` (ffmpeg) for durations and waveforms, `yt-dlp` on PATH for the built-in Add Creator importer (Rust, inside `ghostbox`; also `ghostbox import <url>`), `ghostbox-mcp` for the MCP server.

## Style

- CI runs `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test --locked`.
- Client JS is one `app.js` plus `app.css`; keep helpers small and stay on standard DOM APIs.
- Bump `version` in `Cargo.toml` and add a `CHANGES.md` entry for releases.
- Commit messages: a one-line summary, no noise.

## Security

Never open a public issue for a vulnerability. See [SECURITY.md](SECURITY.md).
