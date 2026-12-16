# Deploying HL-DL-API

HL-DL-API by [lkntfnd](https://github.com/lkntfnd) is a self-hosted Hyperliquid data layer. This guide puts it on a VPS in Germany with automatic HTTPS. It covers two ways to run it:

| Option | What runs | Pick it when |
|---|---|---|
| A (recommended) | Static binaries under systemd, Caddy from the Caddy apt repository | You want the smallest moving parts and systemd sandboxing |
| B | Docker Compose: `hldl-server`, `hldl-monitor`, Caddy | You already run Docker and want one command to update |

Settings are documented in [API.md](API.md) ("Running the server", "Authentication", "Rate limits") and [.env.example](../.env.example). Where this guide and the code disagree, the code wins; please file an issue.

## Contents

1. [Overview and requirements](#1-overview-and-requirements)
2. [Provision the VPS and check upstream reachability](#2-provision-the-vps-and-check-upstream-reachability)
3. [Base hardening](#3-base-hardening)
4. [Option A: native binaries and systemd](#4-option-a-native-binaries-and-systemd)
5. [Caddy (HTTPS)](#5-caddy-https)
6. [Option B: Docker Compose](#6-option-b-docker-compose)
7. [Monitoring](#7-monitoring)
8. [Operations](#8-operations)
9. [Security checklist](#9-security-checklist)

## 1. Overview and requirements

```
client ──HTTPS :443──► Caddy ──HTTP──► hldl-server 127.0.0.1:8080 ──► upstreams
                       (TLS, Let's     (auth, rate limits,            Hyperliquid REST/WS,
                        Encrypt)        cache, SSE)                   Binance, Bybit, OKX,
                                                                      Polymarket
hldl-monitor ──► hldl-server (checks every endpoint) ──► Telegram on failure and recovery
```

Requirements:

| Item | Value |
|---|---|
| Host | VPS in Germany, Ubuntu 24.04 LTS, x86_64 or aarch64 |
| Size | 2 vCPU and 4 GB RAM or more is comfortable. The server keeps bounded data in memory, roughly a few hundred MB under load |
| Domain | A DNS name you control, for example `api.example.com` |
| Ports | 22 (SSH), 80 and 443 (Caddy, including the ACME challenge) |
| Outbound | HTTPS and WSS to the upstreams. OKX's WebSocket uses port 8443 |

Why Germany: the Binance, Bybit and OKX public market data must be reachable from the server, and some networks block them. Check this before you install anything (section 2).

Notes that apply to both options:

- The server must never be exposed directly. It binds `127.0.0.1:8080` (native) or a private Docker network (compose). Only Caddy faces the internet.
- Behind Caddy set `HLDL_TRUST_PROXY=true` and `HLDL_TRUSTED_PROXIES` to the proxy address only. Without it every client shares Caddy's IP in the per-IP rate limits.
- Data is held in memory. A restart starts from empty history (liquidations 7 days, whale trades and order flow 24 hours are rebuilt as data arrives). Persistence is planned; the native unit already declares `StateDirectory=hldl` (`/var/lib/hldl`) so it is ready, but nothing is written there today.

## 2. Provision the VPS and check upstream reachability

1. Create a server at a German provider (for example Hetzner Cloud in Falkenstein or Nuremberg) with Ubuntu 24.04 LTS.
2. Add your SSH public key in the provider's console at creation time. Do not use a root password.
3. Point your domain at the server now so DNS has time to propagate: an `A` record to the IPv4 address and, if the server has one, an `AAAA` record to the IPv6 address.
4. Log in as root once.

```bash
ssh root@SERVER_IP
```

Check that each upstream answers. Each command prints an HTTP status; `200` is the expected result.

```bash
curl -sS -m 10 -o /dev/null -w 'binance %{http_code}\n' https://fapi.binance.com/fapi/v1/ping
```

```bash
curl -sS -m 10 -o /dev/null -w 'bybit %{http_code}\n' https://api.bybit.com/v5/market/time
```

```bash
curl -sS -m 10 -o /dev/null -w 'okx %{http_code}\n' https://www.okx.com/api/v5/public/time
```

```bash
curl -sS -m 10 -o /dev/null -w 'hyperliquid %{http_code}\n' -X POST -H 'Content-Type: application/json' -d '{"type":"meta"}' https://api.hyperliquid.xyz/info
```

If one fails (timeout, `403`, `451` or a TLS error):

| Failing | What to do |
|---|---|
| Hyperliquid | The server is useless without it. Rebuild the server in another region or at another provider |
| Binance, Bybit or OKX | Rebuild in another region or at another provider, or run without that source: set `HLDL_BINANCE=false`, `HLDL_BYBIT=false` or `HLDL_OKX=false` in the env file (section 4). The liquidation feed then lacks that venue |
| Polymarket (checked later, via `/health`) | Set `HLDL_POLYMARKET=false` |

These REST checks are a proxy for the WebSocket hosts the server also uses (`fstream.binance.com`, `stream.bybit.com`, `ws.okx.com:8443`, `api.hyperliquid.xyz/ws`). Section 4 confirms them: after the first start, `/health` must show every feed connected.

## 3. Base hardening

Run these as root on a fresh Ubuntu 24.04 server.

Create an admin user. `adduser` asks for a password; it is only used for `sudo`.

```bash
adduser --gecos "" ops
```

```bash
usermod -aG sudo ops
```

Copy your SSH key to the new user.

```bash
install -d -m 0700 -o ops -g ops /home/ops/.ssh
```

```bash
install -m 0600 -o ops -g ops /root/.ssh/authorized_keys /home/ops/.ssh/authorized_keys
```

Open a second terminal and confirm you can log in as `ops` with your key and run `sudo true`. Keep the root session open until that works.

```bash
ssh ops@SERVER_IP
```

Disable root and password login. The file name sorts first, because sshd uses the first value it reads and cloud images may ship `50-cloud-init.conf` with `PasswordAuthentication yes`.

```bash
cat > /etc/ssh/sshd_config.d/00-hardening.conf <<'EOF'
PermitRootLogin no
PasswordAuthentication no
KbdInteractiveAuthentication no
EOF
```

```bash
sshd -t && systemctl reload ssh
```

Confirm the effective values, then test a new login as `ops` before closing the root session.

```bash
sshd -T | grep -E '^(permitrootlogin|passwordauthentication|kbdinteractiveauthentication) '
```

Firewall. `ufw allow 443` opens TCP and UDP (HTTP/3).

```bash
ufw default deny incoming
```

```bash
ufw default allow outgoing
```

```bash
ufw allow 22/tcp
```

```bash
ufw allow 80/tcp
```

```bash
ufw allow 443
```

```bash
ufw enable
```

```bash
ufw status verbose
```

Automatic security updates. The default Ubuntu configuration installs security updates only.

```bash
apt-get update && apt-get install -y unattended-upgrades
```

```bash
printf 'APT::Periodic::Update-Package-Lists "1";\nAPT::Periodic::Unattended-Upgrade "1";\n' > /etc/apt/apt.conf.d/20auto-upgrades
```

```bash
systemctl status unattended-upgrades --no-pager
```

Time sync. Ubuntu 24.04 ships `systemd-timesyncd`. Rate limits and TLS both depend on a correct clock.

```bash
timedatectl set-ntp true
```

```bash
timedatectl
```

`System clock synchronized: yes` must appear. Finally, apply pending updates and reboot if asked.

```bash
apt-get upgrade -y
```

From here on, work as `ops` and prefix commands with `sudo`.

## 4. Option A: native binaries and systemd

### 4.1 Get the binaries

Choose one of the two ways.

**From a GitHub release (recommended).** Releases are built by `.github/workflows/release.yml` for `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu` on Ubuntu 22.04, so they run on Ubuntu 22.04 or newer and Debian 12 or newer. Each tarball is named `hldl-<version>-<target>.tar.gz`, where `<version>` is the tag, for example `v0.1.0`.

Do the download and the provenance check on your workstation. `gh attestation verify` needs GitHub CLI 2.49 or newer; the `gh` in Ubuntu 24.04's own repository is older, so install a current one from [cli.github.com](https://cli.github.com) if you want to run it on the server.

```bash
VERSION=v0.1.0
```

```bash
TARGET=x86_64-unknown-linux-gnu
```

```bash
mkdir -p hldl-release && cd hldl-release
```

```bash
curl -fLO "https://github.com/lkntfnd/HL-DL-API/releases/download/${VERSION}/hldl-${VERSION}-${TARGET}.tar.gz"
```

```bash
curl -fLO "https://github.com/lkntfnd/HL-DL-API/releases/download/${VERSION}/SHA256SUMS"
```

```bash
gh attestation verify "hldl-${VERSION}-${TARGET}.tar.gz" --repo lkntfnd/HL-DL-API
```

The command must report a successful verification. If it fails, stop: do not install the file. Copy both files to the server.

```bash
scp "hldl-${VERSION}-${TARGET}.tar.gz" SHA256SUMS ops@SERVER_IP:~/
```

On the server, check the checksum, unpack and install. Use the same `VERSION` and `TARGET` values (`uname -m` on the server tells you which target: `x86_64` or `aarch64`).

```bash
VERSION=v0.1.0 TARGET=x86_64-unknown-linux-gnu
```

```bash
sha256sum --ignore-missing -c SHA256SUMS
```

```bash
tar -xzf "hldl-${VERSION}-${TARGET}.tar.gz"
```

```bash
sudo install -m 0755 -o root -g root "hldl-${VERSION}-${TARGET}/hldl-server" "hldl-${VERSION}-${TARGET}/hldl-monitor" /usr/local/bin/
```

**Build from source.** Needs Rust 1.85 or newer. A release build uses fat LTO and one codegen unit, so it takes several minutes and a lot of memory; if the build is killed, add swap.

```bash
sudo apt-get install -y build-essential pkg-config git curl
```

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
```

```bash
. "$HOME/.cargo/env"
```

```bash
git clone --branch v0.1.0 https://github.com/lkntfnd/HL-DL-API.git && cd HL-DL-API
```

```bash
cargo build --release --locked -p hldl-server -p hldl-monitor
```

```bash
sudo install -m 0755 -o root -g root target/release/hldl-server target/release/hldl-monitor /usr/local/bin/
```

Check the install.

```bash
hldl-server --version && hldl-monitor --version
```

### 4.2 Create API keys

Create one key for your clients and one for the monitor. Each run prints the key (line 1) and its SHA-256 hash (line 2). The key is shown once and not stored. Only hashes go into the server's env file.

```bash
hldl-server keygen
```

```bash
hldl-server keygen
```

Keep the two keys in your password manager. Keep the two hashes for the next step.

### 4.3 Create the env file

`/etc/hldl/hldl.env` is owned by root with mode 0600. systemd reads it as root, so the service user does not need access.

```bash
sudo install -d -m 0755 /etc/hldl
```

```bash
sudo install -m 0600 -o root -g root /dev/null /etc/hldl/hldl.env
```

```bash
sudoedit /etc/hldl/hldl.env
```

Content (no quotes, one `NAME=value` per line). Replace the two placeholders with the hashes from 4.2, joined by a comma.

```ini
HLDL_BIND=127.0.0.1:8080
HLDL_API_KEY_HASHES=<hash-of-client-key>,<hash-of-monitor-key>

# Caddy runs on this host and connects from 127.0.0.1.
HLDL_TRUST_PROXY=true
HLDL_TRUSTED_PROXIES=127.0.0.1/32

HLDL_LOG_FORMAT=json
RUST_LOG=info

# Uncomment to disable a source your network cannot reach (section 2).
# HLDL_BINANCE=false
# HLDL_BYBIT=false
# HLDL_OKX=false
# HLDL_POLYMARKET=false

# Wallets that are always tracked.
# HLDL_WATCHLIST=0x...,0x...
```

All other settings keep their defaults; see section 8 for the ones worth tuning. An invalid value stops the server at startup with a message naming the variable.

Set the monitor's file now too (details in section 7).

```bash
sudo install -m 0600 -o root -g root /dev/null /etc/hldl/monitor.env
```

```bash
sudoedit /etc/hldl/monitor.env
```

```ini
HLDL_MONITOR_BASE_URL=http://127.0.0.1:8080
HLDL_MONITOR_API_KEY=<monitor-key>
HLDL_MONITOR_INTERVAL_SECS=300
TELEGRAM_BOT_TOKEN=<bot-token>
TELEGRAM_CHAT_ID=<chat-id>
```

### 4.4 Install the units

The units are in `deploy/systemd/` of the repository. With a binary install you have no clone; fetch them from the same tag.

```bash
BASE="https://raw.githubusercontent.com/lkntfnd/HL-DL-API/${VERSION}/deploy"
```

```bash
sudo curl -fsSL -o /etc/systemd/system/hldl-server.service "$BASE/systemd/hldl-server.service"
```

```bash
sudo curl -fsSL -o /etc/systemd/system/hldl-monitor.service "$BASE/systemd/hldl-monitor.service"
```

If you built from source, copy them from the clone instead: `sudo install -m 0644 deploy/systemd/hldl-*.service /etc/systemd/system/`.

The units use `DynamicUser=yes`: systemd creates a transient, unprivileged user for each service at start and removes it at stop, so there is no account to create or manage. The state directory `/var/lib/hldl` is created and owned for that user automatically. The units also apply the sandbox options listed in the files (no capabilities, read-only system, private `/tmp` and `/dev`, a syscall filter, no writable-executable memory).

Start the server.

```bash
sudo systemctl daemon-reload
```

```bash
sudo systemctl enable --now hldl-server
```

```bash
systemctl status hldl-server --no-pager
```

```bash
journalctl -u hldl-server -n 50 --no-pager
```

Check the public health endpoint locally. `status` is `degraded` until every feed has connected and sent data; wait up to about a minute.

```bash
curl -s http://127.0.0.1:8080/health
```

Check an authenticated endpoint with a client key. Reading the key with `read -rs` keeps it out of shell history, and `-H @file` keeps it out of the process list.

```bash
read -rs HLDL_KEY
```

```bash
curl -s -H @<(printf 'X-API-Key: %s' "$HLDL_KEY") http://127.0.0.1:8080/api/status.json
```

Every feed must show `"connected": true`. If one does not, read its `last_error` and go back to section 2.

Review the sandbox score. The target is `OK` or better; the output lists what is still exposed.

```bash
systemd-analyze security hldl-server.service --no-pager
```

## 5. Caddy (HTTPS)

Caddy terminates TLS, gets and renews the certificate from Let's Encrypt, and proxies to the server. DNS for your domain must already point at this host, and ports 80 and 443 must be open.

```bash
getent ahostsv4 api.example.com
```

```bash
getent ahostsv6 api.example.com
```

Install Caddy from the official apt repository (see [caddyserver.com/docs/install](https://caddyserver.com/docs/install)).

```bash
sudo apt-get install -y debian-keyring debian-archive-keyring apt-transport-https curl
```

```bash
curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/gpg.key' | sudo gpg --dearmor -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
```

```bash
curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt' | sudo tee /etc/apt/sources.list.d/caddy-stable.list
```

```bash
sudo chmod o+r /usr/share/keyrings/caddy-stable-archive-keyring.gpg /etc/apt/sources.list.d/caddy-stable.list
```

```bash
sudo apt-get update && sudo apt-get install -y caddy
```

Install `deploy/Caddyfile` (fetched from the same tag, or copied from your clone).

```bash
sudo curl -fsSL -o /etc/caddy/Caddyfile "$BASE/Caddyfile"
```

The Caddyfile uses `{$HLDL_DOMAIN}` for the site address and `{$HLDL_UPSTREAM}` for the backend (default `127.0.0.1:8080`, so no change is needed). Give the `caddy` service the domain with a systemd drop-in. Replace `api.example.com` with your domain.

```bash
sudo mkdir -p /etc/systemd/system/caddy.service.d
```

```bash
printf '[Service]\nEnvironment=HLDL_DOMAIN=api.example.com\n' | sudo tee /etc/systemd/system/caddy.service.d/hldl.conf
```

Validate, then restart Caddy once so it picks up the drop-in.

```bash
sudo env HLDL_DOMAIN=api.example.com caddy validate --adapter caddyfile --config /etc/caddy/Caddyfile
```

```bash
sudo systemctl daemon-reload && sudo systemctl restart caddy
```

```bash
journalctl -u caddy -n 50 --no-pager
```

The log shows the certificate being obtained. Later Caddyfile edits need only `sudo systemctl reload caddy`.

Test from your workstation.

```bash
curl -s https://api.example.com/health
```

Test the live stream through the proxy. Events arrive as they happen, and a comment line arrives every 15 seconds.

```bash
read -rs HLDL_KEY
```

```bash
curl -N -H @<(printf 'X-API-Key: %s' "$HLDL_KEY") "https://api.example.com/api/stream?topics=liquidations,whales"
```

Server-sent events (SSE) need no extra Caddy setting. In the Caddy documentation for `reverse_proxy`, `flush_interval` is ignored and responses are flushed immediately when the response `Content-Type` is `text/event-stream`, and the upstream and stream timeouts have no limit by default. The provided Caddyfile therefore sets neither, and compresses only `application/json` responses so the stream is never buffered for compression. It has no `log` block on purpose: an access log records the request URI, and a client may pass its key in the query string.

If a second proxy or a CDN sits in front of Caddy, it must not buffer `text/event-stream` either, and Caddy must then be told to trust it (`trusted_proxies` in Caddy, and its address in `HLDL_TRUSTED_PROXIES`). The standard setup in this guide has no such layer.

## 6. Option B: Docker Compose

`deploy/docker-compose.yml` runs three services on one bridge network with fixed addresses:

| Service | Image | Address | Publishes |
|---|---|---|---|
| `caddy` | `caddy:2` | 172.28.0.2 | 80, 443 (TCP), 443 (UDP) |
| `hldl-server` | built from the repository `Dockerfile` | 172.28.0.3 | nothing |
| `hldl-monitor` | same image, entrypoint `/usr/local/bin/hldl-monitor` | 172.28.0.4 | nothing |

The server's `HLDL_TRUSTED_PROXIES` is set in the compose file to Caddy's address `172.28.0.2/32`. If that range collides with a network on your host, change the subnet and all three addresses together.

All containers have a read-only root file system, `no-new-privileges` and no capabilities (Caddy keeps only `NET_BIND_SERVICE`).

Docker publishes ports through its own firewall rules, which bypass `ufw`. This setup publishes only 80 and 443, which are meant to be public, and never publishes the server.

Install Docker Engine and the compose plugin from Docker's official apt repository by following [docs.docker.com/engine/install/ubuntu](https://docs.docker.com/engine/install/ubuntu/). Then add your user to the `docker` group only if you accept that it is root-equivalent; otherwise use `sudo docker`.

Get the code at a release tag.

```bash
git clone --branch v0.1.0 https://github.com/lkntfnd/HL-DL-API.git && cd HL-DL-API/deploy
```

Create the three files next to the compose file. They hold secrets and must not be committed, so create them with mode 0600 (the `umask` does that).

```bash
(umask 077 && touch .env hldl.env monitor.env)
```

`.env` is read by compose for variable substitution:

```ini
HLDL_DOMAIN=api.example.com
```

`hldl.env` is the server's settings. Generate two keys with the image once it is built (`docker compose build hldl-server`, then run the command below twice). The key is line 1 of the output and its hash is line 2; see 4.2.

```bash
docker run --rm hl-dl-api:local keygen
```

```ini
HLDL_API_KEY_HASHES=<hash-of-client-key>,<hash-of-monitor-key>
# HLDL_BINANCE=false
# HLDL_BYBIT=false
# HLDL_OKX=false
# HLDL_POLYMARKET=false
# HLDL_WATCHLIST=0x...
```

Do not set `HLDL_BIND`, `HLDL_TRUST_PROXY` or `HLDL_TRUSTED_PROXIES` there; the compose file sets them (and `HLDL_LOG_FORMAT=json`) and overrides the file.

`monitor.env` is the monitor's settings (section 7). `HLDL_MONITOR_BASE_URL` is set by the compose file.

```ini
HLDL_MONITOR_API_KEY=<monitor-key>
HLDL_MONITOR_INTERVAL_SECS=300
TELEGRAM_BOT_TOKEN=<bot-token>
TELEGRAM_CHAT_ID=<chat-id>
```

Check the resolved configuration, then build and start. The first build compiles with fat LTO and takes several minutes.

```bash
docker compose config --quiet
```

```bash
docker compose up -d --build
```

```bash
docker compose ps
```

```bash
docker compose logs --tail 50 hldl-server
```

The server container has no shell or `curl`, and its port is not published, so test through Caddy once DNS points at the host.

```bash
curl -s https://api.example.com/health
```

Operations in compose: logs `docker compose logs -f hldl-server`; restart `docker compose restart hldl-server`; stop `docker compose down` (the Caddy certificate lives in the `caddy_data` volume and survives this).

## 7. Monitoring

`hldl-monitor` checks every endpoint of the server on an interval and sends a Telegram message when a check fails and when it recovers. It also sends a one-time summary at every start.

Settings:

| Variable | Default | Meaning |
|---|---|---|
| `HLDL_MONITOR_BASE_URL` | `http://127.0.0.1:8080` | Server to check (`http` or `https`) |
| `HLDL_MONITOR_API_KEY` | none | Key sent as `X-API-Key`. Without it the authenticated checks fail |
| `HLDL_MONITOR_INTERVAL_SECS` | `300` | Seconds between passes (minimum 10) |
| `HLDL_MONITOR_TEST_WALLET` | none | A wallet address; enables the per-wallet endpoint checks |
| `TELEGRAM_BOT_TOKEN`, `TELEGRAM_CHAT_ID` | none | Alert destination. Without both, alerts are only logged |

Rules:

- Give the monitor its own API key (section 4.2). Each key has its own share of the upstream budget, and a pass spends part of it. Checking more often than every few minutes with a shared key can trip `429 key_upstream_quota` on the wallet endpoints.
- The monitor's key hash must be in the server's `HLDL_API_KEY_HASHES`.
- The Telegram token lives only in the monitor's env file, so the server never sees it.
- To check the whole path including Caddy and the certificate, set `HLDL_MONITOR_BASE_URL=https://api.example.com`. The default checks the server on loopback only.

Telegram setup: create a bot with `@BotFather` and copy its token. Send any message to the bot from the chat that should receive alerts. Open `https://api.telegram.org/bot<TOKEN>/getUpdates` in a browser (not in a shell, so the token stays out of history) and read `chat.id` from the result.

Native: start the monitor.

```bash
sudo systemctl enable --now hldl-monitor
```

```bash
journalctl -u hldl-monitor -n 30 --no-pager
```

Test an alert:

1. Restart the monitor. The first pass sends a summary message to Telegram with the number of checks passed. If it arrives, the bot token and chat id are right.

```bash
sudo systemctl restart hldl-monitor
```

2. Stop the server. At the next pass (up to `HLDL_MONITOR_INTERVAL_SECS` later) a `FAILED` alert arrives for each endpoint.

```bash
sudo systemctl stop hldl-server
```

3. Start the server again. A recovery alert follows at the next pass.

```bash
sudo systemctl start hldl-server
```

Compose equivalent: `docker compose restart hldl-monitor`, then `docker compose stop hldl-server` and `docker compose start hldl-server`.

After a server restart the feeds need up to a minute to connect; a pass in that window can report `/health` as degraded and recover on the next pass.

For a one-off check from cron or CI, `hldl-monitor --once` runs one pass and exits 0 if every check passed and 1 otherwise.

## 8. Operations

### Logs

Native:

```bash
journalctl -u hldl-server -f
```

```bash
journalctl -u caddy -f
```

The server logs JSON (`HLDL_LOG_FORMAT=json`). Request logs carry the matched route, not the query string, and credentials are redacted. Raise detail with `RUST_LOG=debug` in the env file, then restart. journald rotates by size; check `journalctl --disk-usage`.

### Update

Updates restart the server and clear in-memory history. Pick a quiet moment.

1. Read the release notes of the new tag.
2. On your workstation, download the new tarball and `SHA256SUMS`, run `gh attestation verify` (4.1), and copy them to the server.
3. On the server, verify the checksum and unpack (4.1), then keep the old binaries for rollback.

```bash
sudo cp -p /usr/local/bin/hldl-server /usr/local/bin/hldl-server.prev
```

```bash
sudo cp -p /usr/local/bin/hldl-monitor /usr/local/bin/hldl-monitor.prev
```

4. Replace the binaries and restart.

```bash
sudo install -m 0755 -o root -g root "hldl-${VERSION}-${TARGET}/hldl-server" "hldl-${VERSION}-${TARGET}/hldl-monitor" /usr/local/bin/
```

```bash
sudo systemctl restart hldl-server hldl-monitor
```

5. Confirm.

```bash
journalctl -u hldl-server -n 30 --no-pager
```

```bash
curl -s https://api.example.com/health
```

If the update fails, roll back:

```bash
sudo install -m 0755 /usr/local/bin/hldl-server.prev /usr/local/bin/hldl-server
```

```bash
sudo install -m 0755 /usr/local/bin/hldl-monitor.prev /usr/local/bin/hldl-monitor
```

```bash
sudo systemctl restart hldl-server hldl-monitor
```

If the new release changed the units or the Caddyfile, fetch them from the new tag, then `sudo systemctl daemon-reload` and `sudo systemctl reload caddy`.

Compose update: `git fetch --tags && git checkout <new-tag>` in the clone, then `docker compose up -d --build`. To roll back, check out the previous tag and run the same command. Pull a newer Caddy image with `docker compose pull caddy && docker compose up -d caddy`. For a reproducible deployment, pin `caddy:2` to a digest in the compose file.

### Keys

Keys are read at startup only; adding or removing one needs a restart.

Add a client key:

1. `hldl-server keygen`; give the key to the client.
2. Append the hash to `HLDL_API_KEY_HASHES` (comma-separated) with `sudoedit /etc/hldl/hldl.env`.
3. `sudo systemctl restart hldl-server`.

Rotate a key: add the new hash, restart, move the client to the new key, then remove the old hash and restart again. Give each client its own key: rate limits, stream caps and the upstream budget share are all per key, so one client cannot spend another's.

Revoke a key: remove its hash and restart. `HLDL_API_KEYS_FILE` (one hash per line, `#` comments) is an alternative to the inline list.

To check which hash a key has:

```bash
printf '%s' "$HLDL_KEY" | hldl-server hash-key
```

### Tuning

| Setting | Default | Notes |
|---|---|---|
| `HLDL_HL_WEIGHT_PER_MIN` | 800 | Hyperliquid REST weight this server may spend per minute (1 to 1200; Hyperliquid allows 1200 per IP). It is split into whale polling (`HLDL_WHALE_POLL_SHARE`, default 25%), market contexts (25%) and the proxy budget (the rest). Raise it for more whale coverage and more wallet lookups, but leave room if anything else on the same IP calls Hyperliquid. Also resolves `422 fills_window_too_large` for wallets with more than 2,000 fills |
| `HLDL_UPSTREAM_SHARE_PER_KEY` | 0.5 | Share of the proxy budget one key may spend per minute (greater than 0, at most 1) |
| `HLDL_RATE_PER_MIN`, `HLDL_RATE_BURST` | 3600, 120 | Per key |
| `HLDL_API_IP_RATE_PER_MIN`, `HLDL_API_IP_RATE_BURST` | 12000, 1000 | Per client IP on authenticated routes |
| `HLDL_MAX_CONNECTIONS` | 4096 | Open TCP connections. Keep `LimitNOFILE` (65536 in the unit) well above it |
| `HLDL_MAX_CONCURRENCY` | 1024 | Requests in flight before `503 overloaded` |
| `HLDL_MAX_STREAMS`, `HLDL_MAX_STREAMS_PER_KEY` | 512, 4 | Concurrent SSE streams. Each stream holds a connection |
| `HLDL_WHALE_USD`, `HLDL_LARGE_TRADE_USD` | 25000, 100000 | Trade thresholds |

Change a value in the env file and restart the service.

### Troubleshooting

| Symptom | Cause and fix |
|---|---|
| Service fails to start, journal says "invalid configuration" or "no API keys configured" | The message names the variable. Set `HLDL_API_KEY_HASHES` to 64-character hex hashes, never plaintext keys |
| `/health` is `degraded` | A feed is disconnected or silent for 60 s. Read `last_error` per feed in `/api/status.json`. Re-run the section 2 checks. If the venue is blocked from this network, disable it with `HLDL_BINANCE=false` and so on, or move the server |
| `401 invalid_api_key` | The hash in the env file does not match the key. Compare with `hldl-server hash-key` (above), and confirm you restarted after editing |
| `429 auth_rate_limited` for everyone | Behind the proxy, all clients look like one IP. Check `HLDL_TRUST_PROXY=true` and that `HLDL_TRUSTED_PROXIES` contains the address the server sees Caddy connect from (127.0.0.1/32 native, 172.28.0.2/32 compose) |
| `429 key_upstream_quota` | One key has used its share of the Hyperliquid budget. Use separate keys per client (the monitor especially), cache on the client, poll less often, or raise `HLDL_UPSTREAM_SHARE_PER_KEY` or `HLDL_HL_WEIGHT_PER_MIN`. Wait for `Retry-After` |
| `503 upstream_busy` | The shared Hyperliquid budget is spent. Reduce load or raise `HLDL_HL_WEIGHT_PER_MIN` |
| `429 too_many_streams` | A key has 4 open streams (or 512 in total). Close old streams or raise the caps |
| `502 Bad Gateway` from Caddy | The server is down or restarting. `systemctl status hldl-server` (compose: `docker compose ps`) |
| Certificate not issued | DNS does not point at this host yet, or ports 80 and 443 are blocked at `ufw` or the provider firewall. Read `journalctl -u caddy`. Avoid repeated restarts: Let's Encrypt rate-limits failures |
| Stream delivers nothing, then everything at once | Something between client and server buffers the stream. With Caddy alone this does not happen; look for a CDN or another proxy |
| History is empty after a restart | Expected. Data is in memory only |
| Monitor reports `FAILED` on authenticated endpoints | Monitor key missing, or its hash is not in `HLDL_API_KEY_HASHES` |
| Compose: `caddy` exits with "set HLDL_DOMAIN" | `deploy/.env` is missing or empty |

## 9. Security checklist

- [ ] SSH: keys only, root login off, password login off.
- [ ] `ufw` is active and allows 22, 80 and 443 only. Provider firewall matches.
- [ ] `unattended-upgrades` is enabled; the clock is synchronized.
- [ ] `hldl-server` listens on `127.0.0.1:8080` (native) or publishes no port (compose). From outside, `curl http://SERVER_IP:8080` fails.
- [ ] `/etc/hldl/hldl.env` and `monitor.env` (or the compose `.env`, `hldl.env`, `monitor.env`) are mode 0600, owned by root, and not in git.
- [ ] Only key hashes are in the server's configuration. Every client, and the monitor, has its own key.
- [ ] `HLDL_ALLOW_NO_AUTH` is unset or `false`; `HLDL_ALLOW_QUERY_KEY` is unset or `false`.
- [ ] `HLDL_TRUST_PROXY=true` and `HLDL_TRUSTED_PROXIES` lists only the Caddy address.
- [ ] `HLDL_CORS_ORIGINS` is empty or lists the exact origins that need it, not `*`.
- [ ] Caddy has no access log, or one that drops the query string and the key headers.
- [ ] Binaries were verified: checksum and `gh attestation verify` for release builds.
- [ ] The monitor sends a test alert to Telegram (section 7).
- [ ] `systemd-analyze security hldl-server.service` was reviewed (native).
- [ ] You know the update and rollback procedure (section 8) and keep the previous binaries.
- [ ] Report vulnerabilities as described in [SECURITY.md](../SECURITY.md).
