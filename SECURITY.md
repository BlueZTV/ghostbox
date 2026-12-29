# Security

## Reporting a vulnerability

Use GitHub's private vulnerability reporting on this repository: **Security -> Report a vulnerability** (or https://github.com/BlueZTV/ghostbox/security/advisories/new). Please do not open a public issue for anything exploitable. Include the version, how you run GhostBox (bare binary, Docker, behind a tunnel/proxy) and steps to reproduce. Expect a reply within a few days.

## Scope

GhostBox deliberately has **no built-in authentication**: it is designed to run on your own machine or LAN, behind something else that authenticates users. Issues out of scope are anything that requires the attacker to already reach the server as a trusted user (for example, the download endpoint authenticating nobody), since that is the documented deployment model.

In scope examples: path traversal outside the library folder, SSRF or command injection through the fetch/add-creator hooks, stored XSS in track metadata, malformed HTTP handling, denial of service from a single unauthenticated request.

## Hardening checklist for operators

- Bind to `127.0.0.1` (compose default) and put Cloudflare Tunnel + Access, Tailscale, or an authenticating reverse proxy in front.
- Never expose the port directly to the internet. There is no rate limit and no login.
- Mount the library read-only.
- Keep backups of `GHOSTBOX_DATA_DIR`; the SQLite file is the only state.
