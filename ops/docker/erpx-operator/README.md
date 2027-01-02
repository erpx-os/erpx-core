# ERPX isolated operator runtime

Fresh, self-contained Docker runtime definition for the operator checkout key
`erpx-3595247530-arm64-operator` at task base `4b624a3164`. It reuses the
`ops/docker/erpx-local` compose and `run.sh` patterns without sharing any of
that stack's project, network, volumes, secrets, or database roles.

## Isolation contract

- Compose project name is exactly the granted operator key. `run.sh` refuses
  any other `ERPX_OPERATOR_KEY` and refuses to run while a leased-workspace
  environment variable is present.
- Every volume name is prefixed with the operator key and created fresh by
  Compose. No volume or network is external.
- PostgreSQL is `postgres:18.6-trixie` pinned by digest, internal to the
  workspace network namespace only. It publishes no host port.
- The PostgreSQL superuser and database are `postgres` and `postgres`,
  hardcoded in the Compose file and asserted on every rendered config, so a
  fresh cluster holds only system databases and is a valid final-transfer
  target. The password comes from a mode `0600` file of at least 32 bytes
  outside the repository; `prepare` and `up` seed it into the project secrets
  volume as `/run/erpx-secrets/postgres` and refuse unless that file checks
  out. An already-seeded secret is never overwritten.
- `prepare` and `up` refuse a populated PostgreSQL volume (any `PG_VERSION`
  under the data volume). A started operator PostgreSQL therefore cannot be
  restarted over the same volume by these scripts.
- The rendered config is asserted to contain no leased-destination, local-stack
  project, tunnel, or host-gateway references, and no published port other
  than the two loopback relay ports below. Ports 3000, 3001, and 8080 are
  never used, and no staging or production endpoint is named.

## Services and ports

| Service | Profile | Reachability |
| --- | --- | --- |
| workspace | default | Operator bridge network only |
| postgres | default | `127.0.0.1:5432` inside the workspace namespace, unpublished |
| scanner | default | ClamAV socket volume only |
| gateway | full | Placeholder, `127.0.0.1:13300` inside the namespace |
| private-api | full | Placeholder, `127.0.0.1:13397` inside the namespace |
| jobs | full | Placeholder, no listen port |
| relay-in | full | Namespace-local `13400` and `13497` forwarders |
| relay | full | Publishes only `127.0.0.1:13400` and `127.0.0.1:13497` |

Gateway, private-api, and jobs run `placeholder.sh`, which validates its
loopback listen value and then exits `1` with `state=not-verified`. No real
upstream, manifest, or binary is wired until a lead verifies one for the fresh
operator roles; the existing native launcher targets the leased destination
and is deliberately not reused here.

## Tunnel preservation

This definition has no tunnel or proxy service, uses its own bridge network,
and publishes no port used by the running tunnel. `check`, `prepare`, and
`up` first assert that the existing `erpx-local-tunnel` and `erpx-local-proxy`
containers are running and refuse otherwise. Nothing in this directory stops,
recreates, or reconfigures them.

## Commands

Run from the repository root on the host, where the Docker client controls
the `colima-erpx-foundation` engine. Repository file work itself stays in the
Foundation workspace container at `/workspace/erpx`.

```sh
export ERPX_OPERATOR_KEY=erpx-3595247530-arm64-operator
sh ops/docker/erpx-operator/run.sh config
sh ops/docker/erpx-operator/run.sh build
sh ops/docker/erpx-operator/run.sh check
ERPX_OPERATOR_PG_PASSWORD_FILE=/path/outside/the/repository/postgres-password \
ERPX_OPERATOR_CONFIRM_LAUNCH=internal-only \
  sh ops/docker/erpx-operator/run.sh prepare
```

`config` renders and asserts the Compose shape without starting services.
Deferred until lead review: building the runtime image, `prepare` starting
workspace/postgres/scanner, provisioning operator roles beyond the bootstrap
superuser, and replacing any placeholder with a verified binary.
