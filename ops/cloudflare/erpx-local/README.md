# ERPX erpx-local tunnel in Docker

This project moves the existing remotely managed `erpx-local` tunnel
connector from the installed host service `com.erpx.tunnel` into the
Foundation Docker context. The tunnel token, the remote ingress
configuration, and all DNS records stay unchanged. The owner has retired
staging and the `erpx-internal` hostname, so this project enforces that
retirement at the local origin instead of by remote configuration changes.

## Shape

- One isolated bridge network and one shared network namespace. The tunnel
  container joins the proxy container namespace with
  `network_mode: service:proxy`, so its loopback origin ports are the proxy.
- The proxy sidecar is pinned `nginx:1.29-alpine` by digest. It listens only
  on container loopback `127.0.0.1:3100` and `127.0.0.1:3103` (plus `[::1]`
  equivalents). No port is published to the host.
- On port 3100, only the five registered development hostnames are forwarded to
  `http://host.docker.internal:3100`: `acme.jesadakorn.com` (h001),
  `northstar.jesadakorn.com` (h002), `admin.jesadakorn.com` (h003, explicitly
  registered in `ops/macos/holding-development.md`),
  `account-dev-erpx.jesadakorn.com`, and
  `console-dev-erpx.jesadakorn.com`. The incoming Host is preserved, and
  every other header, Upgrade, and WebSocket traffic passes through
  unchanged (HTTP/1.1 upstream, `proxy_buffering off`, one-hour read and
  send timeouts, no client body size limit, matching gateway behavior).
- Every other Host on port 3100, including `erpx-internal.jesadakorn.com`
  and any staging hostname, gets the generic 404 from the default server.
- Port 3103 always returns the generic 404. The remote staging ingress
  still points at loopback 3103, so staging hostnames terminate at the
  proxy and never reach any staging origin.
- The tunnel container is pinned `cloudflare/cloudflared:2026.12.0` by
  digest, runs as the operator uid/gid from `ERPX_LOCAL_TUNNEL_USER`
  (never root), and fails closed when any of
  `ERPX_LOCAL_TUNNEL_TOKEN_FILE`, `ERPX_LOCAL_TUNNEL_TOKEN_DIR`, or
  `ERPX_LOCAL_TUNNEL_USER` is unset.

## Secret placement

- A single-file bind cannot feed the non-root connector in this Colima
  profile (cfLive41 probes: it presents root-owned mode `0600`, unreadable
  as the container user), so Compose mounts the dedicated token directory
  (`ERPX_LOCAL_TUNNEL_TOKEN_DIR`) read-only at `/run/secrets/cloudflare`
  and `--token-file` names `erpx-local.token` inside it; the secret never
  appears in arguments, environment, image, or logs. The mounted directory
  must contain only `erpx-local.token` (mode `0600`, directory mode
  `0700`, both owned by the operator): never mount a home directory, a
  shared configuration directory, or any directory holding other
  credentials. `ops/macos/migrate-dev-tunnel.sh` enforces this before any
  start and derives `ERPX_LOCAL_TUNNEL_TOKEN_DIR` and
  `ERPX_LOCAL_TUNNEL_USER` from the validated file. Create the dedicated
  copy manually (the script never copies a secret), for example
  `install -d -m 0700 ~/.config/erpx-development/erpx-local-secrets` then
  `install -m 0600 <existing erpx-local token file> ~/.config/erpx-development/erpx-local-secrets/erpx-local.token`.
- The connector runs as the operator uid/gid, never as root.
  Directory-mounted in the Foundation Colima profile, the mode `0600`
  file presents owned by the container user and reads successfully
  (cfLive41 probes); do not assume the same on a native Linux Docker
  host. After rotating the token file, recreate the project
  (`up -d --force-recreate`) so the new file is mounted.

## Run and cutover

Run only with the Foundation context. Do not start this project while the
host connector still serves production-bound traffic you care about until
step 3, and keep the overlap in step 2 brief: while both connectors run,
the edge may pick either one per tunnel connection, so a retired hostname
can briefly answer from the host connector until it is stopped.

```bash
export DOCKER_CONTEXT=colima-erpx-foundation
export ERPX_LOCAL_TUNNEL_TOKEN_FILE="<dedicated directory>/erpx-local.token"
export ERPX_LOCAL_TUNNEL_TOKEN_DIR="<dedicated directory containing only erpx-local.token, mode 0700>"
export ERPX_LOCAL_TUNNEL_USER="<operator uid:gid owning the dedicated directory>"
docker-compose -p erpx-local-tunnel -f ops/cloudflare/erpx-local/compose.yaml up -d
docker-compose -p erpx-local-tunnel -f ops/cloudflare/erpx-local/compose.yaml ps
docker-compose -p erpx-local-tunnel -f ops/cloudflare/erpx-local/compose.yaml logs --tail=50 tunnel
```

1. Start the project and confirm `ps` shows the tunnel `(healthy)`; the
   healthcheck calls the metrics `/ready` endpoint on container loopback.
2. Confirm public development health through the new connector:
   `https://acme.jesadakorn.com/api/health`,
   `https://northstar.jesadakorn.com/api/health`,
   `https://admin.jesadakorn.com/api/health`,
   `https://account-dev-erpx.jesadakorn.com/api/health`, and
   `https://console-dev-erpx.jesadakorn.com/api/health` return 200.
3. Stop the host connector (`com.erpx.tunnel` launchd service), then
   confirm the five development health endpoints still return 200 and the
   retired hostnames (`erpx-internal.jesadakorn.com` and the staging
   hostnames) return the generic 404.
4. Leave the host gateway on loopback 3100 and private-api on 3197
   untouched; this project only forwards to them.

## Rollback

- Before the host connector is stopped: stop the Docker project and the
  host connector keeps serving everything unchanged.

```bash
export DOCKER_CONTEXT=colima-erpx-foundation
docker-compose -p erpx-local-tunnel -f ops/cloudflare/erpx-local/compose.yaml down
```

- After the host connector is stopped: run the same `down` command, then
  restore the host connector with the exact reverse of the cutover bootout,
  `sudo launchctl bootstrap system /Library/LaunchDaemons/com.erpx.tunnel.plist`
  (bootout leaves the plist in place, so bootstrap reloads the definition).
  Prefer
  `sudo ops/macos/migrate-dev-tunnel.sh --rollback`, which bootstraps,
  verifies development health, and then removes the Docker replica. No
  DNS, remote configuration, gateway, or staging data was changed by this
  project, so rollback restores the previous path completely.
