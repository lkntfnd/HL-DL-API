# Security policy

## Reporting a vulnerability

Do not open a public issue. Report it through GitHub private vulnerability reporting:
<https://github.com/lkntfnd/HL-DL-API/security/advisories/new>.

Include the affected version or commit, the steps to reproduce and the impact.

## Supported versions

Only the latest commit on `main` receives fixes.

## Deployment notes

- Bind `hldl-server` to `127.0.0.1` and put a TLS-terminating reverse proxy in front.
- Store API keys as SHA-256 hashes only (`hldl-server keygen`). To rotate a key, remove its hash and restart.
- Keep `HLDL_ALLOW_QUERY_KEY=false`. Keys in URLs end up in proxy and browser logs.
- Set `HLDL_TRUST_PROXY` only when the proxy overwrites `X-Forwarded-For`.
- The container runs as a non-root user on a distroless base image.
