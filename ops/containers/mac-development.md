# Isolated Mac development services: PostgreSQL 18.6 and MinIO

This stack runs a synthetic PostgreSQL 18.6 database and an official MinIO server on OrbStack (Docker context `orbstack`, selected per command only after verifying the local endpoint `unix://$HOME/.orbstack/run/docker.sock`) for Mac-side development only; it previously ran on the retired Colima profile `erpx-foundation`. It is fully isolated from production, staging, the shared host PostgreSQL on port 5432, and public routes. Nothing here changes Cloudflare, tunnel, or any registered host. OrbStack is the current operator Mac standard for the ERPX containers (owner-authorized switch, no prerequisite tests, benchmarks or rehearsals, no measured improvement claimed); see [OrbStack operator standard and switch](#orbstack-operator-standard-and-switch-owner-authorized) for the completed switch record and retained recovery. Daily operation uses the exact-name `docker --context orbstack` commands below. The `mac-development.sh` wrapper and proof helpers are daily-ready only after their companion retarget has landed and been verified against the live pair; until then treat them as source-helper reference only and do not use them for the live OrbStack stack.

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

Every port is bound to `127.0.0.1` only. Daily start, inspect, and stop use exact container names on the verified `orbstack` context (see Start, inspect, stop). The wrapper is not a daily path for the live stack until its companion retarget has landed and is verified; as source-helper reference it also refuses when the private env file is missing, when a host port is used by a process outside this project, or when the PostgreSQL port is outside the ephemeral range `49152-65535` — that ephemeral range remains required for the live bindings.

## Files

| Path | Role |
| --- | --- |
| `ops/containers/mac-development.compose.yaml` | Compose definition; secrets come from variables, never literals |
| `ops/containers/mac-development-init.sh` | First-init script that creates the least-privilege app role |
| `ops/containers/mac-development-minio.Dockerfile` | Builds the MinIO server from the official source checkout (synced into the checkout by the wrapper) |
| `.scratch/dev/codex-resume/mac-services/src-minio/` | Shallow checkout of official `minio/minio` at the pinned final release (git-ignored build input) |
| `ops/containers/mac-development.sh` | Wrapper (source-helper reference until its companion retarget has landed and is verified; daily commands below do not use it) |
| `ops/containers/mac-development-proof.py` | Host-side proof (stock `psql` + `mc`); writes secret-free evidence (same pending-retarget status as the wrapper) |
| `.scratch/dev/codex-resume/mac-services/secrets.env` | Private secrets (mode 0600, git-ignored). Never commit or copy its values |

## Prerequisites

- OrbStack Docker context `orbstack` present, selected per command only (`docker --context orbstack ...`) after verifying the endpoint is `unix://$HOME/.orbstack/run/docker.sock`. Never `docker context use orbstack`; the global context stays `default`. The former `colima-erpx-foundation` context is absent (VM stopped and retained offline); do not recreate it for daily work.
- The Compose plugin form (`docker --context orbstack compose ...`) only for Compose create/recreate under separate care; daily exact-name start, inspect, and stop below need only `docker`. Do not use the standalone `docker-compose --context ...` form for daily work — its daemon honoring is unproven on this host; the companion wrapper retarget, once landed and verified, likewise uses the plugin form with no standalone fallback.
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

Keep the three ports free on the Mac before starting. To move a port, edit only its `ERPX_MACDEV_*_PORT` line in this private file and recreate only the affected service under separate care after the wrapper retarget has landed and is verified; for the live label-less PostgreSQL container use exact-name start (see Start, inspect, stop), never a blind daily `up -d`.

## MinIO source checkout (once)

Clone the official MinIO server source at its final community release into the ignored scratch directory. The wrapper copies `mac-development-minio.Dockerfile` into this checkout as `Dockerfile.macdev` before every `up` or `build` and refuses to build without it.

```sh
git clone --depth 1 --single-branch --branch "RELEASE.2025-09-07T16-13-09Z" \
  https://github.com/minio/minio.git \
  .scratch/dev/codex-resume/mac-services/src-minio
git -C .scratch/dev/codex-resume/mac-services/src-minio rev-parse HEAD
# expect: 07c3a429bfed433e49018cb0f78a52145d4bedeb
```

The first `up -d` builds image `erpx-macdev-minio:RELEASE.2025-09-07T16-13-09Z` from that source (Go build in the selected engine; a few minutes on first build, cached afterwards). The live MinIO container already runs the transferred image (see the OrbStack table below); rebuild only after the wrapper retarget lands and is verified, never as a blind daily recreate.

## Start, inspect, stop

Daily operation selects the `orbstack` context per command after verifying the local endpoint, and names the live containers exactly. Start by exact name; do not blindly Compose-recreate the stack — the live `erpx-macdev-postgres-1` carries no Compose labels/healthcheck, and init scripts do not re-run on a restored non-empty PGDATA (see the OrbStack table below). The `ps` line is read-only inspect; run `start`/`stop` only in a shell where the endpoint test passes — a failed test skips `start` and must stop the paste.

```sh
unset DOCKER_HOST DOCKER_CONTEXT
docker --context orbstack ps -a --format '{{.Names}} {{.Status}} {{.Ports}}' | grep -E '^(erpx-macdev-postgres-1|erpx-macdev-minio-1) '
test "$(docker --context orbstack context inspect -f '{{.Endpoints.docker.Host}}' orbstack)" = "unix://$HOME/.orbstack/run/docker.sock" && docker --context orbstack start erpx-macdev-postgres-1 erpx-macdev-minio-1
docker --context orbstack logs -f erpx-macdev-postgres-1   # or erpx-macdev-minio-1
docker --context orbstack stop erpx-macdev-postgres-1 erpx-macdev-minio-1   # volumes and data persist
```

The `ops/containers/mac-development.sh up/ps/logs/down` forms are source-helper reference until the companion wrapper retarget has landed and is verified; they are not daily commands for the live stack. After that retarget, wrapper `down` is exact-name stop only — start by exact name afterwards (see above) — and wrapper `up` refuses when either container already exists.

PostgreSQL reports healthy via `pg_isready`. MinIO readiness is checked from the Mac (`http://127.0.0.1:29000/minio/health/live`); the Compose file deliberately defines no MinIO healthcheck, and the proof polls this endpoint from the Mac instead.

Resetting to an empty database or bucket is destructive and removes only this project's volumes:

```sh
unset DOCKER_HOST DOCKER_CONTEXT
test "$(docker --context orbstack context inspect -f '{{.Endpoints.docker.Host}}' orbstack)" = "unix://$HOME/.orbstack/run/docker.sock" && docker --context orbstack stop erpx-macdev-postgres-1 erpx-macdev-minio-1 && docker --context orbstack volume rm erpx-macdev-pgdata erpx-macdev-minio-data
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

The wrapper/proof helpers are not daily-ready until their companion retarget has landed and been verified, so `ops/containers/mac-development.sh proof` is not a daily-ready command yet. Daily liveness is the exact-name `ps` above plus `pg_isready` on `127.0.0.1:49152` and MinIO at `http://127.0.0.1:29000/minio/health/live`. Once the retarget lands and is verified, the proof form is:

```sh
ops/containers/mac-development.sh proof
```

The proof runs entirely from the Mac over loopback: it verifies a wrong PostgreSQL password is rejected, writes and reads a row in a temporary table as `erpx_local_macdev_app` (no persistent table is created or dropped), confirms the server reports PostgreSQL 18.6, checks MinIO liveness, creates the bucket, writes and reads an object with `mc`, verifies a wrong MinIO password is rejected, and confirms every published binding is `127.0.0.1`. Passwords reach `psql` through its environment and `mc` through stdin, never as process arguments, and never appear in evidence. It writes secret-free evidence to `.scratch/dev/codex-resume/mac-services/evidence.md`.

## OrbStack operator standard and switch (owner-authorized)

OrbStack is the current operator Mac standard for the ERPX containers. The owner has authorized the switch now, without prerequisite tests, benchmarks or rehearsals, and no measured improvement is claimed; vendor-documented dynamic allocation ([efficiency](https://docs.orbstack.dev/efficiency)) is the selection basis only. Licensing is operator-held (paid per-user license for freelance/business/commercial use; 30-day Pro trial then Free personal-only, [licensing](https://docs.orbstack.dev/licensing)); purchase/sign-in are owner-only. Use OrbStack only as `docker --context orbstack ...` after verifying the endpoint is `unix://~/.orbstack/run/docker.sock`; never `docker context use orbstack`, never the global/default context. Keep `docker.set_context=false` and `docker.expose_ports_to_lan=false` / `machines.expose_ports_to_lan=false` so OrbStack neither switches the global context nor publishes ports to the LAN, and restore `default` if the global context is switched anyway. The global context stays `default`; the former `colima-erpx-foundation` context is absent since retirement and is not recreated for daily work.

The former `colima-erpx-foundation` VM is stopped and retained complete offline (disk about 73.4 GiB actual, including all source volumes and the unattributed anonymous volume); unrelated `epsx-dev-postgres-1` and `open-webui` were reported on the mixed VM before retirement; that inventory discrepancy is unresolved and moot while the disk is retained offline — never start or prune the retained disk for daily work and never start that profile for ERPX daily work. Stop ERPX containers only by exact name on an explicit context. Do not use `ops/containers/mac-development.sh` for the live OrbStack stack until its companion retarget has landed and is verified; before that point tracked source requires the absent Colima context (global-context check, project-filtered lookup) and misses the label-less `erpx-macdev-postgres-1`.

| Container | Loopback ports | Notes |
| --- | --- | --- |
| `erpx-macdev-postgres-1` | `127.0.0.1:49152` -> 5432 | Volume `erpx-macdev-pgdata`, owner 70:70, `PGDATA=/var/lib/postgresql/18/docker`; no Compose labels/healthcheck on the live container, so project-filtered `ps`/`down` miss it — recreate from the live identity, not blindly from Compose (init scripts do not re-run on a restored non-empty PGDATA) |
| `erpx-macdev-minio-1` | `127.0.0.1:29000` -> 9000, `29001` -> 9001 | Volume `erpx-macdev-minio-data`, owner `root:root`; transfer the built image by ID `sha256:4ada506effa69902f1f69197c2aaa0da0a3d86292797c8af50d0abba369972db` (rebuild needs the pinned source checkout) |
| `erpx-local-proxy`, `erpx-local-tunnel` | none published | Tunnel shares the proxy network namespace (`network_mode: service:proxy`); proxy config bind and tunnel token directory are read-only (dir 0700/file 0600 — mount the token directory explicitly on the target); tmpfs only for proxy/tunnel `/tmp` (64 MiB each), never for database/bucket data |

Projects `erpx-macdev` and `erpx-local-tunnel`, images, Compose files and networking are unchanged by the switch; only the selected context/socket changes. PostgreSQL/nginx/cloudflared digests stay pinned in the Compose files.

### Switch (completed — historical record; do not re-run for daily operation)

1. On the explicit source context (`docker --context colima-erpx-foundation ...`), stop the ERPX writers by exact name (`erpx-macdev-postgres-1`, `erpx-macdev-minio-1`) and verify `49152`/`29000`/`29001` are free. Stop `erpx-local-tunnel` and `erpx-local-proxy` by exact name before the target tunnel starts. Never touch `epsx-dev-postgres-1` or `open-webui`. (Completed: the four ERPX containers now run on OrbStack and the Colima originals are stopped; the source context no longer exists.)
2. Cold copies only, with the writers stopped: a PostgreSQL logical dump plus a stopped volume copy preserving 70:70 and the `18/docker` layout (no WAL archiving/PITR — the recovery point is the last dump/copy), and a quiesced MinIO `/data` copy. A live volume copy is not a backup.
3. Start the target only via `docker --context orbstack ...` (verified local endpoint): exactly one writer per volume and exactly one tunnel connector at any time — the target tunnel starts only after the source tunnel stops.
4. Confirm from the Mac that every published binding is still `127.0.0.1` only, PostgreSQL answers `pg_isready`, MinIO is live at `http://127.0.0.1:29000/minio/health/live`, and the tunnel is `healthy`.

Rollback from OrbStack is the cold return by exact name to the preserved Colima copies. Recovery first requires reinstalling `colima` under a separate grant (the binary and context are absent; the complete VM disk is retained offline), then starting the preserved copies by exact name. Writers live on OrbStack and the Colima copies are a stale pre-move snapshot — never run both sides, and keep both sides' data until the recovered side passes loopback checks. No measurement gates the switch; measuring idle/loaded allocation and reclaim later is optional (see [GOAL.md](../../GOAL.md#four-service-policy)).

## Safety boundaries

- Synthetic data only. Never point this stack at production or staging credentials, databases, or buckets.
- Never reuse host ports 5432, 3100, 3101, or 3103 for this stack; the PostgreSQL loopback port stays in the ephemeral range `49152-65535` for Local API compatibility, while the MinIO ports stay in the private file. Moving the PostgreSQL port means choosing another free ephemeral port, updating only `ERPX_MACDEV_PG_PORT`, and recreating only the `postgres` service under separate care (the live container is label-less; see the OrbStack table).
- Do not edit the database, volumes, or containers retained offline in the former Colima VM disk, or of other projects, from this stack.
- Treat the private env file as a credential: it stays mode 0600 under git-ignored `.scratch/`, and its values never appear in documentation, logs, or evidence.
