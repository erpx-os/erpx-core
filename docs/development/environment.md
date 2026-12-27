# ERPX development environment

The Foundation Linux workspace is available for contributors. Contributors do not need Cloudflare credentials.

On the operator Mac, follow the [four-service policy](../../GOAL.md#four-service-policy). The [database and object store](../../ops/containers/mac-development.md) run in Docker alongside [Nginx and Cloudflare Tunnel](../../ops/cloudflare/erpx-local/README.md). Keep the tunnel and Nginx together. The ERPX gateway, API, jobs, development tools, workers, builds and tests run directly on macOS. Skip the contributor container setup on this Mac.

Status boundaries:

- The Foundation workspace runs no edge, native API, or database. Starting it provisions, migrates, and seeds nothing. Public work uses synthetic fixtures only.
- Host dev gateway `3100`, private API `3197`, jobs, and the database remain authoritative until a verified cutover. Preserve them: reuse a healthy running process, never start a duplicate, and never stop or replace them as part of Foundation setup.
- The shared dev connector is live on the operator Docker context `colima-erpx-foundation`; the host `com.erpx.tunnel` is disabled and unloaded. Five registered dev health endpoints returned `200`; staging and `erpx-internal` return `404`. Remote DNS deletion is not verified, so do not claim the old DNS records are gone.
- Unverified work in progress is never a supported path. A tool or command not listed here may still be used locally when it is pinned, recorded in the task evidence, and kept out of shared images, caches, and services; changes to shared layers are coordinated with other users because they affect everyone, not gated on tool choice.

## Prerequisites by OS

A Git checkout and a running Docker engine with Compose are sufficient for the Rust quickstart. No native Rust installation, Muse account, operator database, or production credential is required. Work from the repository root in a trusted checkout, because the workspace bind-mounts it read-write.

| Host | Requirement |
| --- | --- |
| Linux | Docker Engine with Compose plugin (or `docker-compose`). Use the native architecture; do not translate `uname -m` by hand. |
| macOS | Docker Desktop, or Colima with your own profile. On this operator host the existing profile is `colima-erpx-foundation`; other contributors select their own local engine. Never redirect another project's daemon. Native Apple SDK, macOS build, window, or VoiceOver work stays on the Mac with separate build output. |
| Windows | WSL 2 distro with Docker Desktop WSL 2 integration or a Docker engine in the distro. Run every command inside WSL 2, never in PowerShell or `cmd`. Put the checkout in the WSL filesystem (for example `~/work/erpx`), not under `/mnt/c`. |

The image supplies the pinned toolchain: Rust `1.99.1` with `rustfmt` and `clippy`, Node.js `26.11.1`, Bun `1.4.3`, Python 3 with pip and venv, `wasm32-unknown-unknown`, Dioxus CLI `0.8.0-alpha.4`, `sccache`, and Git. Versions are owned by `rust-toolchain.toml` and the root manifests; do not edit versions in this guide. Specialist tools not in the image (for example libvips preview provisioning, PostgreSQL services, browser, OCR, or PDF tooling) run in a pinned shared layer, a separate documented service, or a local isolated install recorded in the task evidence; never silently install them on the host or bake them into the shared image without coordinating the rollout with other workspace users.

## First run

Run on the host shell that owns Docker. On the operator host, select the existing Colima profile with the operator-only export below; elsewhere use your own local engine context. Never point commands at another project's daemon.

```sh
docker context show
docker info --format "{{.OSType}}/{{.Architecture}}"
# Operator host only; other contributors keep their own local engine context:
# export DOCKER_CONTEXT=colima-erpx-foundation
export ERPX_FOUNDATION_KEY="erpx-$(pwd -P | cksum | cut -d' ' -f1)-$(uname -m)"
foundation_compose() {
  if docker compose version >/dev/null 2>&1; then
    docker compose -f .devcontainer/foundation/compose.yaml "$@"
  else
    docker-compose -f .devcontainer/foundation/compose.yaml "$@"
  fi
}
foundation_compose config --quiet
docker image inspect erpx-foundation-rust1.99.1:local >/dev/null 2>&1 || foundation_compose build workspace
foundation_compose up -d --no-recreate --pull never workspace
foundation_compose exec -T workspace sh -ec 'test "$PWD" = /workspace/erpx && test -f Cargo.toml && rustc -V && sccache --version && cargo metadata --locked --offline --no-deps --format-version 1 >/dev/null'
```

Build before `up`, only on a fresh engine: the image is local-only, so `--pull never` cannot fetch it, and the `docker image inspect` guard skips the build when the image already exists, so an existing engine needs no needless rebuild. If Compose cannot find the service, compare the Docker context, `ERPX_FOUNDATION_KEY`, and checkout root with the lead before creating anything new. The key fails fast when unset, so a missing key cannot silently share caches across checkouts or architectures.

For an interactive shell use `foundation_compose exec workspace sh`. An editor may attach to the running workspace at `/workspace/erpx` using the Foundation Dev Container configuration in [.devcontainer/foundation/devcontainer.json](../../.devcontainer/foundation/devcontainer.json); select it explicitly. The root Dev Container is for the separate demo. Editor attach is not verified on every host; container `exec` always works.

## Focused check

Run only the focused check for the crate you changed. Defer broad suites, TypeScript parity, end-to-end tests, comprehensive database sweeps, and CI to the final gate unless cutover safety, security, or data integrity requires earlier proof. Record deferred verification explicitly; never mark unverified scope passed.

```sh
foundation_compose exec -T workspace cargo test --locked -p erpx-catalog --test trust
foundation_compose exec -T workspace sh -lc 'pwd && rustup target list --installed'
```

Optional read-only cache snapshot around a timed build:

```sh
foundation_compose exec -T workspace sh .devcontainer/foundation/measure-cache.sh snapshot
```

The helper never builds, downloads, prunes, or calls Docker. Full measurement steps are in [.devcontainer/foundation/README.md](../../.devcontainer/foundation/README.md#cache-measurement-helper-opt-in-read-only).

## Stop and resume

Shell functions do not pass into fresh terminals. To resume, restore the Docker context, `ERPX_FOUNDATION_KEY`, and `foundation_compose` function from [First run](#first-run), then check state:

```sh
foundation_compose ps
foundation_compose exec -T workspace sh -lc 'pwd && rustc -V'
```

Only the workspace owner may stop the shared workspace, and only after all users finish:

```sh
foundation_compose stop workspace
```

Keep the named cache volumes. Never prune volumes, images, or caches belonging to other projects or checkouts to fix a local problem. If the image is stale, coordinate a rebuild and recreation with the lead after all writers finish; a single contributor does not recreate the shared workspace.

Host services are separate from this workspace lifecycle. Stopping or restarting the Foundation workspace does not stop gateway `3100`, private API `3197`, jobs, or the database, and none of those is started by `foundation_compose up`.

## Docker context and mounts

One shared workspace serves the lead and all workers. Do not create a container per worker. Give each worker the exact context, Compose file, key, root, and focused command.

| Item | Value |
| --- | --- |
| Compose file | `.devcontainer/foundation/compose.yaml` |
| Service | `workspace` (single service; no published ports) |
| Image | `erpx-foundation-rust1.99.1:local` |
| Working directory | `/workspace/erpx` on every host |
| Checkout mount | Repository root bind-mounted read-write at `/workspace/erpx` |
| Target volume | `erpx-foundation-<key>-rust1.99.1-target` at `/workspace/erpx/target` |
| Registry volume | `erpx-foundation-<key>-rust1.99.1-registry` at `/usr/local/cargo/registry` |
| Git volume | `erpx-foundation-<key>-rust1.99.1-git` at `/usr/local/cargo/git` |
| sccache volume | `erpx-foundation-<key>-rust1.99.1-sccache` at `/sccache` |

Every volume name embeds `<key>` (`erpx-<checkout-hash>-<arch>`), so caches stay segregated by physical checkout, architecture, and toolchain. Never reuse a Linux volume as a macOS native `target/`, and never share a cache across architectures or toolchains without a compatibility check. The operator context `colima-erpx-foundation` hosts the shared connector and this workspace on the operator host; contributors on other machines use their own engine and must not point commands at the operator daemon.

## Responsibilities

| Role | Owns | Never does |
| --- | --- | --- |
| Contributor | Work inside the Foundation workspace; focused checks; host orchestration only for Docker and genuinely native tasks, recorded with the reason | Start host services, change shared contracts, commit credentials, or promote unverified work to a supported path |
| Lead | Shared workspace, shared contracts and composition, claims and write scopes, review, Git, and milestone pushes | Delegate Git or shared-contract ownership to a worker |
| Operator | Host gateway `3100` and private API `3197`, jobs, database, tunnel and Cloudflare routes, secret provisioning, and any development infrastructure migration | Change staging or production without explicit instruction; expose a database port; bulk-copy data |
| Worker (bounded grant) | Only the granted paths, resources, and focused checks | Edit coordination files, spawn nested workers, commit or push, or expand the grant |

Host exceptions are limited to launching the agent, controlling the local container engine, necessary credential-backed Git transport, and native Apple platform work. Record each exception. Missing tools become a documented blocker or a minimal shared Linux layer, never a silent host installation.

## Secrets

- `.env` and `.env.local` are ignored; `.env.example` lists variable names only. Keep `.env`, `node_modules`, `.next`, `out`, Cargo build output, and `.scratch/` out of Git. Never commit credentials or raw agent logs.
- Development browser credentials, where the operator has stored them, live only in the ignored local credentials file under `.scratch/dev/credentials/` with mode `0600`. Use the normal sign-in flow. Never print, commit, copy to another environment, or bypass authentication.
- No token, password, private key, or key value belongs in this guide, an image, a Compose file, a volume, a shell argument, or a log. The trusted-edge identity key (`ERPX_EDGE_IDENTITY_KEY_HEX`) is operator-provisioned through a root-only secret store and injected identically into both processes; see [Safe key provisioning](../status/foundation/contracts/operations.md#safe-key-provisioning). The Foundation workspace itself needs no edge key.
- Enterprise sources must never enter a public cache, and cache volumes hold no credentials.

## Native Service proof download

The native Service visit download saves a verified original proof file to a local directory chosen at launch. Set the destination before launch. The app never creates the directory, and a bad explicit value refuses without falling back.

| Host | Configuration |
| --- | --- |
| macOS | Leave `ERPX_DOWNLOAD_DIR` unset to use `$HOME/Downloads`, or set it to an absolute existing directory such as `/Users/<name>/Downloads`. |
| Windows | Set `ERPX_DOWNLOAD_DIR` to an absolute existing directory such as `C:\Users\<name>\Downloads`. `HOME` is normally unset on Windows, so the fallback cannot resolve there. |

```sh
export ERPX_DOWNLOAD_DIR="/Users/<name>/Downloads"
```

```powershell
$env:ERPX_DOWNLOAD_DIR = "C:\Users\<name>\Downloads"
```

- Destination rules: a non-empty `ERPX_DOWNLOAD_DIR` must be absolute and name an existing directory. An empty value counts as unset and uses the `$HOME/Downloads` fallback, which likewise needs an absolute existing directory. Create the folder before launch; relative, missing, or file paths leave downloads unavailable.
- Availability fails closed: the Download button stays hidden unless the visit context is present, the transport is unblocked, the file is ready, and the destination resolves. Upload stays available. A failed download shows `Download unavailable. Refresh the visit and try again.`
- Verification before save: the file must be 1 to 10485760 bytes (10 MiB), the response length must equal the recorded size, and the SHA-256 digest must equal the body hash. Anything else refuses and saves nothing.
- Name and no-overwrite: the saved name is `visit-<link-id>.<ext>` with ext `pdf`, `jpg`, `png`, `webp`, `heic`, or `heif`; the remote filename is never used. Saving uses exclusive creation, so an existing file is never overwritten, a partial file is removed on error, and the file is never opened automatically.
- Web builds ignore these variables and use the browser download path. This section documents configuration only; it makes no activation claim, and normal server authorization still applies to every download.

## Host services (preserve, do not duplicate)

The Foundation workspace publishes no ports. Reserved ports `3000`, `3001`, and `8080` belong to other projects: never start ERPX on them and never stop their processes. Before starting any host service, inspect the intended port and process working directory, and reuse a healthy ERPX process when one is already running. If `3100` is occupied by an unrelated process, report the blocker; do not terminate it, take another service's port, or silently change the public origin.

| Service | Port | Rule |
| --- | --- | --- |
| Dev gateway | `3100` | Authoritative during migration. Reuse if running; apps may use owned ports `3200`–`3299` only. |
| Private API | `3197` | Authoritative during migration. Preserve as-is; do not replace in a Foundation cutover without verified evidence. |
| Development database | `5432` (private) | Shared PostgreSQL `18.6`; development databases use the `erpx_dev_` prefix. Keep the listener private; never expose it to clients. Retired clusters on `5433` and `5435` stay stopped during normal work. |
| Jobs | Database-backed | Single active runner only. Coordinate before any switch so work is not processed twice. |
| Private production | Loopback only | Outside this guide. Do not deploy, restart, or repurpose it for development. |
| Staging | `3103` | Do not touch unless the user explicitly instructs staging work. This includes visits, health checks, builds, migrations, configuration, and start or stop. |

Registered development Holding hosts and routing are defined in [ops/macos/holding-development.md](../../ops/macos/holding-development.md) and [ADR-051](../adr/ADR-051-holding-addresses-and-workspace-paths.md). Former app hosts and `erpx-internal` return generic `404`; they are tombstones, not aliases.

### Dated snapshot — 2026-12-17 (rehearsal, not a cutover)

An isolated rehearsal copied the ten development databases into a network-isolated destination with no published ports; gateway `3100`, private API `3197`, jobs, and the host database remain unchanged, healthy, and authoritative. The healthy Docker scanner runs in the isolated ERPX local runtime preparation project, separate from the Service Count demo and the Foundation workspace. No live cutover has happened, no consumer points at the rehearsal destination, and remote DNS deletion remains unverified.

## Troubleshooting

| Symptom | Action |
| --- | --- |
| Compose: service not found or missing key | Restore context, `ERPX_FOUNDATION_KEY`, and the `foundation_compose` function in this shell; confirm the repository root. Compare with the lead before creating a second workspace. |
| `cargo metadata` or mount probe fails | Confirm `pwd` is `/workspace/erpx` and `Cargo.toml` is present inside the container. Do not clear the team `target/` to test. |
| Missing dependency or tool in container | Use a pinned shared layer or a recorded local isolated install for the task; report a blocker when neither fits. Do not install on the host or prune other projects' caches. |
| Files preview build fails on libvips | Expected in the Foundation variant: preview provisioning stays in the default `.devcontainer/` variant. Keep preview-provider builds out of scope here. |
| Stale image or toolchain mismatch | Coordinate a rebuild and recreation with the lead after writers finish. Record SHA, host OS, `uname -m`, and tool versions with any measurement. |
| Port already in use on the host | Identify the process and working directory first. Reuse a healthy ERPX process; never terminate an unrelated process and never use reserved ports. |
| Connector or public route unhealthy | This is operator scope. Verify local loopback health first, then report; do not edit Cloudflare routes or DNS as a contributor. Remote DNS deletion remains unverified. |
| Editor attach unavailable | Use `foundation_compose exec workspace sh`. Attach support varies by editor and host and is not a prerequisite for focused checks. |

## Operator boundaries

- Cloudflare, tunnel configuration, and DNS are operator-only. Contributors never need them for Foundation work and never change them without an operator grant. Operator procedure: [erpx-local tunnel in Docker](../../ops/cloudflare/erpx-local/README.md). Start and verify any authorized environment locally before changing routes, and preserve other tunnel routes and services.
- Development infrastructure migration is a lead-run, operator-only procedure with a single writer for database transfer and cutover: [ERPX development infrastructure migration](../status/foundation/contracts/operations.md#erpx-development-infrastructure-migration). Minimum evidenced data only, no wildcard or cluster exports, no staging or production access, and rollback retained until verified. Reading the procedure activates nothing.
- The optional trusted edge is closed by default (loopback only, identity headers stripped, Cloudflare trust off). Opt-in requires a lead decision, the preconditions, and key provisioning in [operations.md](../status/foundation/contracts/operations.md#optional-trusted-edge-identity-closed-by-default).
- Never commit credentials, raw dumps, tenant data, or agent logs. Sanitized evidence only, under ignored `.scratch/dev/` for local logs and leases.

## Runbooks and references

- [Foundation workspace manual](../../.devcontainer/foundation/README.md#contributor-quickstart) — first run, cache volumes, measurement protocol, host matrix.
- [GOAL.md](../../GOAL.md) — current goal, working changes, operator services, worker boundaries and final CI policy.
- [AGENTS.md](../../AGENTS.md) — port safety, staging boundary, secrets, and end-of-work availability rules.
- [Local development](../development.md) — existing host gateway installation during migration; do not start duplicates.
- [Holding development routing](../../ops/macos/holding-development.md) — registered hosts, gateway behavior, tombstone hosts.
- [erpx-local tunnel in Docker](../../ops/cloudflare/erpx-local/README.md) — operator-only shared dev connector, current state, restart and rollback. Not a contributor prerequisite.
- [Development operations contract](../status/foundation/contracts/operations.md) — infrastructure migration, trusted edge, recovery, cache measurement.
- [Service Count demo](../start-here.md) — self-contained fictional demo with its own source and services; separate from the Foundation workspace.
- [Contributing](../../CONTRIBUTING.md) and [verification commands](../testing/README.md) — focused change and check selection.
