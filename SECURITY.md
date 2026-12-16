# Security policy

## Reporting a vulnerability

Do not open a public issue. Use GitHub private vulnerability reporting on
<https://github.com/lkntfnd/HL-DL-API/security/advisories/new>.
Include the affected version or commit, steps to reproduce and the impact.

## Supported versions

Only the latest commit on `main` receives fixes.

## Deployment notes

- Run `hldl-server` bound to `127.0.0.1` behind a TLS-terminating reverse proxy.
- Store API keys as SHA-256 hashes only (`hldl-server keygen`). Rotate a key by
  removing its hash and restarting.
- Keep `HLDL_ALLOW_QUERY_KEY=false`: keys in URLs end up in proxy and browser logs.
- Enable `HLDL_TRUST_PROXY` only when the proxy overwrites `X-Forwarded-For`.
- The container runs as a non-root user on a distroless base image.
