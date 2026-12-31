# Isolated Mac development services: PostgreSQL 18.6 and MinIO

This stack runs a synthetic PostgreSQL 18.6 database and an official MinIO server on the local Colima profile `erpx-foundation` (Docker context `colima-erpx-foundation`) for Mac-side development only. It is fully isolated from production, staging, the shared host PostgreSQL on port 5432, existing Colima projects, and public routes. Nothing here changes Cloudflare, tunnel, or any registered host. OrbStack is the current operator Mac standard for the ERPX containers (owner-authorized switch, no prerequisite tests, benchmarks or rehearsals, no measured improvement claimed); see [OrbStack operator standard and switch](#orbstack-operator-standard-and-switch-owner-authorized) for the exact-name switch runbook. The Colima wrapper/profile workflow below is source-helper reference only: do not use `mac-development.sh` for the live OrbStack stack.

## What runs

| Item | Value |
| --- | --- |
| Compose project | `erpx-macdev` (containers `erpx-macdev-postgres-1`, `erpx-macdev-minio-1`) |
| PostgreSQL | Official `postgres:18.6-alpine`, pinned by digest in the Compose file |
| MinIO | Real MinIO server (S3-compatible API, never a fake) built from the official `minio/minio` source at `RELEASE.2025-09-07T16-13-09Z` (commit `07c3a429bfed433e49018cb0f78a52145d4bedeb`). MinIO deleted its Docker Hub images in September 2026, Quay rejects anonymous pulls, and `dl.min.io` returns 410, so no anonymous official registry image exists to pull; this stack builds the official server from source instead (see below) |
| Database | `erpx_local_macdev`, owner `erpx_local_owner`, app user `erpx_local_macdev_app` |
| MinIO bucket (created by proof) | `erpx-local-macdev` |
| Volumes | `erpx-macdev-pgdata`, `erpx-macdev-minio-data` (persistent, project-owned) |
| Host ports (loopback only) | `127.0.0.1:49152` -> PostgreSQL 5432, `127.0.0.1:29000` -> MinIO API 9000, `127.0.0.1:29001` -> MinIO console 9001 |

Every port is bound to `127.0.0.1` only. The Colima-only wrapper fails closed if the Docker context is not `colima-erpx-foundation` (do not use it for the OrbStack stack), if the private env file is missing, if a host port is already used by a process outside this project, or if the PostgreSQL port is outside the ephemeral range `49152-65535`.

## Files

| Path | Role |
| --- | --- |
| `ops/containers/mac-development.compose.yaml` | Compose definition; secrets come from variables, never literals |
| `ops/containers/mac-development-init.sh` | First-init script that creates the least-privilege app role |
| `ops/containers/mac-development-minio.Dockerfile` | Builds the MinIO server from the official source checkout (synced into the checkout by the wrapper) |
| `.scratch/dev/codex-resume/mac-services/src-minio/` | Shallow checkout of official `minio/minio` at the pinned final release (git-ignored build input) |
| `ops/containers/mac-development.sh` | Wrapper: context/port preflight, then `docker-compose` with the private env file |
| `ops/containers/mac-development-proof.py` | Host-side proof (stock `psql` + `mc`); writes secret-free evidence |
| `.scratch/dev/codex-resume/mac-services/secrets.env` | Private secrets (mode 0600, git-ignored). Never commit or copy its values |

## Prerequisites

- Colima profile `erpx-foundation` (source helper only, not the OrbStack standard): `docker context use colima-erpx-foundation`.
- The standalone `docker-compose` binary (this Mac has no `docker compose` plugin; the wrapper calls `docker-compose`).
- An existing PostgreSQL 18 client (`/opt/homebrew/opt/postgresql@18/bin/psql`) and MinIO client (`mc`) on PATH or in the Homebrew keg. This setup installs nothing.

## First-time secrets (once)

Generate random passwords into the ignored private file. Run from the repository root:

```sh
umask 077
mkdir -p .scratch/dev/codex-resume/mac-services
{
  echo "POSTGRES_USER=erpx_local_owner"
  echo "POSTGRES_DB=erpx_local_macdev"
  echo "POSTGRES_PASSWORD=$(openssl rand -hex 32)"
  echo "ERPX_LOCAL_APP_USER=erpx_local_macdev_app"
  echo "ERPX_LOCAL_APP_PASSWORD=$(openssl rand -hex 32)"
  echo "MINIO_ROOT_USER=erpxlocalroot"
  echo "MINIO_ROOT_PASSWORD=$(openssl rand -hex 32)"
  echo "MINIO_BUCKET=erpx-local-macdev"
  echo "ERPX_MACDEV_PG_PORT=49152"
  echo "ERPX_MACDEV_MINIO_PORT=29000"
  echo "ERPX_MACDEV_MINIO_CONSOLE_PORT=29001"
} > .scratch/dev/codex-resume/mac-services/secrets.env
chmod 600 .scratch/dev/codex-resume/mac-services/secrets.env
```

Keep the three ports free on the Mac before starting. To move a port, edit only its `ERPX_MACDEV_*_PORT` line in this private file and restart with `up -d`.

## MinIO source checkout (once)

Clone the official MinIO server source at its final community release into the ignored scratch directory. The wrapper copies `mac-development-minio.Dockerfile` into this checkout as `Dockerfile.macdev` before every `up` or `build` and refuses to build without it.

```sh
git clone --depth 1 --single-branch --branch "RELEASE.2025-09-07T16-13-09Z" \
  https://github.com/minio/minio.git \
  .scratch/dev/codex-resume/mac-services/src-minio
git -C .scratch/dev/codex-resume/mac-services/src-minio rev-parse HEAD
# expect: 07c3a429bfed433e49018cb0f78a52145d4bedeb
```

The first `up -d` builds image `erpx-macdev-minio:RELEASE.2025-09-07T16-13-09Z` from that source (Go build inside the Colima VM; a few minutes on first build, cached afterwards). Rebuild explicitly with `ops/containers/mac-development.sh build minio` after changing the Dockerfile.

## Start, inspect, stop

```sh
ops/containers/mac-development.sh up -d
ops/containers/mac-development.sh ps
ops/containers/mac-development.sh logs -f postgres   # or minio
ops/containers/mac-development.sh down               # stop; volumes and data persist
```

PostgreSQL reports healthy via `pg_isready`. MinIO readiness is checked from the Mac (`http://127.0.0.1:29000/minio/health/live`); the Compose file deliberately defines no MinIO healthcheck, and the proof polls this endpoint from the Mac instead.

Resetting to an empty database or bucket is destructive and removes only this project's volumes:

```sh
ops/containers/mac-development.sh down
docker volume rm erpx-macdev-pgdata erpx-macdev-minio-data
```

## Connect from the Mac

Load the private file into your shell without printing it, then connect as the app user:

```sh
set -a; . .scratch/dev/codex-resume/mac-services/secrets.env; set +a
export PGPASSWORD="$ERPX_LOCAL_APP_PASSWORD"
/opt/homebrew/opt/postgresql@18/bin/psql -h 127.0.0.1 -p "$ERPX_MACDEV_PG_PORT" -U "$ERPX_LOCAL_APP_USER" -d "$POSTGRES_DB"
```

For MinIO, keep client config inside the ignored scratch directory:

```sh
export MC_CONFIG_DIR="$PWD/.scratch/dev/codex-resume/mac-services/mc-config"
printf '%s\n%s\n' "$MINIO_ROOT_USER" "$MINIO_ROOT_PASSWORD" | mc alias set macdev "http://127.0.0.1:$ERPX_MACDEV_MINIO_PORT"
mc ls macdev/
```

The console is at `http://127.0.0.1:29001` (loopback only) with the same root credentials from the private file.

### Local API compatible database values

The Local API validator (`local_database` in `platform/composition/src/private_development_api.rs`) accepts only loopback URLs whose database is `erpx_local_*` and whose user is `<database>_app`, on the configured database port. This stack's compatible values are:

- Host and port: `127.0.0.1:49152` (`databasePort: 49152`; an explicitly configured database port outside `49152-65535` is rejected, so the PostgreSQL host port must stay ephemeral)
- Database: `erpx_local_macdev`; app user: `erpx_local_macdev_app`; owner: `erpx_local_owner`
- URL shape (the password comes from `ERPX_LOCAL_APP_PASSWORD` in the private file and is never printed or committed): `postgres://erpx_local_macdev_app:<password>@127.0.0.1:49152/erpx_local_macdev`

## Proof

```sh
ops/containers/mac-development.sh proof
```

The proof runs entirely from the Mac over loopback: it verifies a wrong PostgreSQL password is rejected, writes and reads a row in a temporary table as `erpx_local_macdev_app` (no persistent table is created or dropped), confirms the server reports PostgreSQL 18.6, checks MinIO liveness, creates the bucket, writes and reads an object with `mc`, verifies a wrong MinIO password is rejected, and confirms every published binding is `127.0.0.1`. Passwords reach `psql` through its environment and `mc` through stdin, never as process arguments, and never appear in evidence. It writes secret-free evidence to `.scratch/dev/codex-resume/mac-services/evidence.md`.

## OrbStack operator standard and switch (owner-authorized)

OrbStack is the current operator Mac standard for the ERPX containers. The owner has authorized the switch now, without prerequisite tests, benchmarks or rehearsals, and no measured improvement is claimed; vendor-documented dynamic allocation ([efficiency](https://docs.orbstack.dev/efficiency)) is the selection basis only. Licensing is operator-held (paid per-user license for freelance/business/commercial use; 30-day Pro trial then Free personal-only, [licensing](https://docs.orbstack.dev/licensing)); purchase/sign-in are owner-only. Use OrbStack only as `docker --context orbstack ...` after verifying the endpoint is `unix://~/.orbstack/run/docker.sock`; never `docker context use orbstack`, never the global/default context. Keep `docker.set_context=false` and `docker.expose_ports_to_lan=false` / `machines.expose_ports_to_lan=false` so OrbStack neither switches the global context nor publishes ports to the LAN, and restore `default` if the global context is switched anyway. Preserve the `default` and `colima-erpx-foundation` contexts.

The `colima-erpx-foundation` VM is mixed: unrelated `epsx-dev-postgres-1` and `open-webui` remain on it and stay untouched. Never run `colima stop`, restart that profile, or prune its volumes/networks. Stop ERPX containers only by exact name on an explicit context. Do not use `ops/containers/mac-development.sh` for the live OrbStack stack or for switch stops: it is Colima-only (global-context check, project-filtered lookup) and misses the label-less `erpx-macdev-postgres-1`.

| Container | Loopback ports | Notes |
| --- | --- | --- |
| `erpx-macdev-postgres-1` | `127.0.0.1:49152` -> 5432 | Volume `erpx-macdev-pgdata`, owner 70:70, `PGDATA=/var/lib/postgresql/18/docker`; no Compose labels/healthcheck on the live container, so project-filtered `ps`/`down` miss it — recreate from the live identity, not blindly from Compose (init scripts do not re-run on a restored non-empty PGDATA) |
| `erpx-macdev-minio-1` | `127.0.0.1:29000` -> 9000, `29001` -> 9001 | Volume `erpx-macdev-minio-data`, owner `root:root`; transfer the built image by ID `sha256:4ada506effa69902f1f69197c2aaa0da0a3d86292797c8af50d0abba369972db` (rebuild needs the pinned source checkout) |
| `erpx-local-proxy`, `erpx-local-tunnel` | none published | Tunnel shares the proxy network namespace (`network_mode: service:proxy`); proxy config bind and tunnel token directory are read-only (dir 0700/file 0600 — mount the token directory explicitly on the target); tmpfs only for proxy/tunnel `/tmp` (64 MiB each), never for database/bucket data |

Projects `erpx-macdev` and `erpx-local-tunnel`, images, Compose files and networking are unchanged by the switch; only the selected context/socket changes. PostgreSQL/nginx/cloudflared digests stay pinned in the Compose files.

### Switch

1. On the explicit source context (`docker --context colima-erpx-foundation ...`), stop the ERPX writers by exact name (`erpx-macdev-postgres-1`, `erpx-macdev-minio-1`) and verify `49152`/`29000`/`29001` are free. Stop `erpx-local-tunnel` and `erpx-local-proxy` by exact name before the target tunnel starts. Never touch `epsx-dev-postgres-1` or `open-webui`.
2. Cold copies only, with the writers stopped: a PostgreSQL logical dump plus a stopped volume copy preserving 70:70 and the `18/docker` layout (no WAL archiving/PITR — the recovery point is the last dump/copy), and a quiesced MinIO `/data` copy. A live volume copy is not a backup.
3. Start the target only via `docker --context orbstack ...` (verified local endpoint): exactly one writer per volume and exactly one tunnel connector at any time — the target tunnel starts only after the source tunnel stops.
4. Confirm from the Mac that every published binding is still `127.0.0.1` only, PostgreSQL answers `pg_isready`, MinIO is live at `http://127.0.0.1:29000/minio/health/live`, and the tunnel is `healthy`.

Rollback is the cold return by exact name to the preserved Colima copies under `colima-erpx-foundation`; keep both sides' data until the OrbStack loopback checks pass. No measurement gates the switch; measuring idle/loaded allocation and reclaim later is optional (see [GOAL.md](../../GOAL.md#four-service-policy)).

## Safety boundaries

- Synthetic data only. Never point this stack at production or staging credentials, databases, or buckets.
- Never reuse host ports 5432, 3100, 3101, or 3103 for this stack; the PostgreSQL loopback port stays in the ephemeral range `49152-65535` for Local API compatibility (the wrapper refuses `up` outside it), while the MinIO ports stay in the private file. Moving the PostgreSQL port means choosing another free ephemeral port, updating only `ERPX_MACDEV_PG_PORT`, and recreating only the `postgres` service.
- Do not edit the database, volumes, or containers of other Colima projects from this stack.
- Treat the private env file as a credential: it stays mode 0600 under git-ignored `.scratch/`, and its values never appear in documentation, logs, or evidence.
