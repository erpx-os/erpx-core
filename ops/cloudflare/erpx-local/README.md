# ERPX erpx-local tunnel in Docker

## Current operator state (verified — read this first)

- The shared development connector is live in Docker on the
  `colima-erpx-foundation` context (project `erpx-local-tunnel`,
  [compose.yaml](compose.yaml)). The host connector `com.erpx.tunnel` is
  disabled and unloaded. Run exactly one `erpx-local` connector at a
  time: never start a second tunnel as a steady-state backup, and never
  load the host connector while the Docker connector is live.
- The five registered development health endpoints return 200:
  `https://acme.jesadakorn.com/api/health`,
  `https://northstar.jesadakorn.com/api/health`,
  `https://admin.jesadakorn.com/api/health`,
  `https://account-dev-erpx.jesadakorn.com/api/health`, and
  `https://console-dev-erpx.jesadakorn.com/api/health`.
- Staging hostnames and `erpx-internal.jesadakorn.com` return the generic
  404 from the proxy. Remote DNS deletion is **not verified**: a 200 or a
  generic 404 proves only what the live connector and proxy answered for a
  name that still resolves. It does not prove that a DNS record, CNAME, or
  remote ingress entry was deleted. Connector status and DNS state are
  separate checks, and any remote DNS change is operator-only (see below).
- Host services remain authoritative until a separate, verified cutover:
  the development gateway on loopback 3100, private-api on 3197, jobs, and
  the database stay on the host. This project only forwards the five
  public development hostnames to `http://host.docker.internal:3100`.
  There is no tunnel route to private production, to 3197, or to any
  host service other than the 3100 gateway. Moving the connector does not
  promote any other work in progress to a supported path.
- Cloudflare is operator-only and is not a prerequisite for contributors.
  The default for every contributor remains the Foundation Linux workspace
  in [the shared workspace manual](../../../.devcontainer/foundation/README.md#contributor-quickstart).
  Follow the manual there. Come to this file only to operate the tunnel.

Historical note: this project moved the remotely managed `erpx-local`
connector from the installed host service into Docker. The tunnel token,
the remote ingress configuration, and all DNS records stayed unchanged.
Staging and `erpx-internal` are retired, and the proxy enforces that
retirement locally (generic 404) instead of by remote configuration
changes. A short completed sequence is recorded below for rollback
context.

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
- Exactly one `erpx-local` connector may serve at a time. The host
  connector (`com.erpx.tunnel`, currently disabled and unloaded) and this
  Docker connector must never both be loaded in steady state.
- Only container-loopback ports 3100 and 3103 exist in the proxy, and no
  port is published to the host. Port 3103 answers the generic 404 only.
  There is no route from the tunnel to the host private-api on 3197 or to
  any private production service.

## Secret placement

- The working token file is `"$HOME/.config/erpx-development/erpx-local.token"`.
  Its parent directory `"$HOME/.config/erpx-development"` is the dedicated
  token directory. That directory must contain no other files. Do not add a
  subdirectory there.
- The file must be a regular file outside the repository. It must not be a
  symlink. File mode is `0600`. Directory mode is `0700`. The operator owns
  both.
- Compose mounts the dedicated directory read-only at
  `/run/secrets/cloudflare`. The connector reads
  `/run/secrets/cloudflare/erpx-local.token` with `--token-file`. The secret
  value never appears in arguments or in environment variables or in the
  image or in logs. A single-file bind did not feed the non-root connector
  in this Colima profile during earlier probes, so the directory mount is
  required here.
- The migration script stats the file and its parent before any start. It
  requires the parent to hold only `erpx-local.token`. It derives the token
  directory from the file path. It derives the token user as the operator
  uid and gid.
- Always pass `--token-file` explicitly with the working path in the script
  commands below. If the token file does not exist yet, create the dedicated
  copy by hand. Stop if the parent directory holds any other file.
- After rotating the token file, recreate the project. Remounting picks up
  the new file. See Restart below.

## Historical cutover (completed)

This cutover already happened. Do not re-run it for a routine restart. The
Docker connector was started first and verified healthy. The five
development health endpoints returned 200 through the new connector. The
host connector was then stopped. The host gateway on `3100` and private-api
on `3197` stayed on the host and were not moved. Use Restart below for a
routine restart. Use Rollback below only to return to the host connector.

## Check the existing tunnel (read-only)

Run host `launchctl` and `curl` checks on the host. Run the Docker check
as the operator with the Foundation context. None of these change state.

```bash
docker --context colima-erpx-foundation ps --filter name=erpx-local
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:3100/api/health
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:3197/api/health
for h in acme.jesadakorn.com northstar.jesadakorn.com admin.jesadakorn.com account-dev-erpx.jesadakorn.com console-dev-erpx.jesadakorn.com
do
  curl -s -o /dev/null -w "$h %{http_code}\n" "https://$h/api/health"
done
curl -s -o /dev/null -w '%{http_code}\n' https://erpx-internal.jesadakorn.com/api/health
launchctl print-disabled system | grep com.erpx.tunnel || true
launchctl print system/com.erpx.tunnel
```

Expected while Docker is live: the tunnel container is running and
healthy, local 3100 and 3197 health return 200, the five public health
endpoints return 200, `erpx-internal.jesadakorn.com` returns 404, the
host label is shown disabled, and `launchctl print system/com.erpx.tunnel`
reports the service not loaded. A staging hostname, if the operator
checks one, is likewise expected to return the generic 404. That still
does not verify remote DNS deletion. See the current state above.

For a full read-only preflight that also renders the Compose project,
validates the dedicated token directory by stat only, and re-checks local
and public health without changing anything. Always pass the working token
file explicitly:

```bash
ops/macos/migrate-dev-tunnel.sh --check --token-file="$HOME/.config/erpx-development/erpx-local.token"
```

## Restart the Docker connector

Restart only this project. Do not restart the host gateway on `3100` as
part of a tunnel restart. Do not restart private-api on `3197` as part of
a tunnel restart. If either local health check fails, stop and hand that
service to its owner.

Run these commands from the repository root in one shell. The exports set
the working token path for that shell only.

```bash
export DOCKER_CONTEXT=colima-erpx-foundation
export ERPX_LOCAL_TUNNEL_TOKEN_DIR="$HOME/.config/erpx-development"
export ERPX_LOCAL_TUNNEL_TOKEN_FILE="$HOME/.config/erpx-development/erpx-local.token"
export ERPX_LOCAL_TUNNEL_USER="$(id -u):$(id -g)"
docker --context colima-erpx-foundation compose -p erpx-local-tunnel -f ops/cloudflare/erpx-local/compose.yaml restart
docker --context colima-erpx-foundation compose -p erpx-local-tunnel -f ops/cloudflare/erpx-local/compose.yaml ps
```

If only standalone `docker-compose` is available, use it with the same
project name and compose file.

After rotating the token file, recreate the project in the same shell so
the new file is mounted.

```bash
docker --context colima-erpx-foundation compose -p erpx-local-tunnel -f ops/cloudflare/erpx-local/compose.yaml up -d --force-recreate
```

Wait until `ps` shows the tunnel as healthy. Then re-run the five public
health checks and the retired hostname check above. Confirm the host
connector is still not loaded. Do not start it as a backup. Run exactly one
connector at a time.

## Rollback to the host connector

The host connector is currently disabled and unloaded. Enable it before
you bootstrap it. Bootstrap alone does not clear a disabled override. Keep
any overlap brief. While both connectors run, the edge may pick either one
for each tunnel connection.

Preferred path. The script bootstraps the host connector when it is not
loaded. It then checks local health and public health. It then removes the
Docker project.

```bash
sudo launchctl enable system/com.erpx.tunnel
sudo ops/macos/migrate-dev-tunnel.sh --rollback --token-file="$HOME/.config/erpx-development/erpx-local.token"
```

The script does not enable the label itself. Always enable the label first
and pass the working token path explicitly. If the script reports that
Docker removal is a manual step, do the down step below only after the
health checks pass.

Actual script order:

1. Enable the label. This step is manual and comes before the script.
2. Bootstrap the host connector if it is not loaded.
3. Check local health on `3100` and `3197`.
4. Wait for the five public health endpoints to return 200 and for
   `erpx-internal.jesadakorn.com` to return 404.
5. Remove the Docker project with Compose down.

Manual equivalent in the same order:

```bash
export DOCKER_CONTEXT=colima-erpx-foundation
export ERPX_LOCAL_TUNNEL_TOKEN_DIR="$HOME/.config/erpx-development"
export ERPX_LOCAL_TUNNEL_TOKEN_FILE="$HOME/.config/erpx-development/erpx-local.token"
export ERPX_LOCAL_TUNNEL_USER="$(id -u):$(id -g)"
sudo launchctl enable system/com.erpx.tunnel
sudo launchctl bootstrap system /Library/LaunchDaemons/com.erpx.tunnel.plist
launchctl print system/com.erpx.tunnel
```

Stop here if bootstrap fails or the service does not print as loaded.
Leave the Docker connector running in that case. Check the five public
health endpoints and the retired hostname. Check local health on `3100`
and `3197`. Only then remove the Docker project.

```bash
docker --context colima-erpx-foundation compose -p erpx-local-tunnel -f ops/cloudflare/erpx-local/compose.yaml down
```

Then verify the Docker project is down. Verify exactly one connector is
loaded and that connector is the host one. Rollback changes no DNS and no
remote configuration. It changes no gateway and no private-api and no jobs
and no database and no staging data.

Returning to the Docker connector afterwards is a new cutover. Start the
Docker project first. Verify it is healthy and verify the five health
endpoints. Then boot out the host connector. Then disable its label and
leave it disabled and unloaded. Do not end with both connectors loaded.
