# ERPX Foundation Dev Container

## Contributor quickstart

Use this Linux workspace for Foundation development from the first change. A Git checkout and a running Docker engine with Compose are sufficient for the Rust quickstart. Work from the repository root. Use a trusted checkout because the workspace mounts it read-write. No Muse account, operator database, production credentials or native Rust installation is required.

| Goal | Workspace |
| --- | --- |
| Edit Rust and run focused tests | Foundation workspace below, with live checkout edits |
| Try a fictional Service Count workflow | [Service Count demo](../../docs/start-here.md) with its own source and services |
| Build Web or use specialist tools | Add the relevant shared Linux tool layer first. The Rust image alone does not provide these tools |
| Verify a native Mac window or Apple SDK | Native macOS with its own build output |

### Real Foundation workspace vs isolated legacy demo

The Foundation Linux workspace in this directory is the default for all contributors and agents. The root `.devcontainer/` plus `ops/containers/development-services.compose.yaml` lifecycle is a separate, isolated legacy demo: a cloned source volume at one committed ref on the `erpx-opensource-dev` Colima profile, with its own PostgreSQL, scanner, mailbox and HTTPS sidecar on loopback 3443. It is not the Foundation onboarding path, and neither path promotes uncommitted work in progress to a supported path or to evidence. See [transitional development containers](../../ops/containers/README.md).

- Foundation prerequisites: a Git checkout and a Docker engine with Compose (v2 plugin or `docker-compose` fallback, as in the quickstart helper). Selection is by compose-file set and, for the editor, `devcontainer.json`; the single Compose `profiles:` entry is the opt-in `pgtools` tools service in the Foundation file (see Contents). On WSL 2 run every step inside the distro with the checkout in the WSL filesystem, not under `/mnt/c`; bind-mount performance differs there. On macOS use Docker Desktop or the dedicated Colima profile. Linux volumes are container storage only and are never a native macOS `target/`.
- Reuse: one shared workspace per checkout key. Start it once with `--no-recreate --pull never`, check `foundation_compose ps`, and attach or `exec` into it. Only the workspace owner stops it, after all users finish. Do not create a container per worker.
- Persistence: caches live in keyed named volumes (`erpx-foundation-<ERPX_FOUNDATION_KEY>-rust1.99.1-*`); stopping the workspace preserves them. Never prune other projects' volumes, and remove only your own test key's volumes when no one else is using that key.
- Limits: this variant runs no database, scanner, mailbox or HTTPS sidecar, and full-workspace builds needing libvips stay with the default `.devcontainer/` variant (see Contents below). Starting it provisions, migrates and seeds nothing.

### Start the shared workspace

Use a local Docker engine for the checkout. On Windows run these commands in WSL 2 with Docker integration. On the operator Mac using the existing dedicated Colima profile, run the operator-only `export DOCKER_CONTEXT=colima-erpx-foundation` first. Other contributors should select their own local engine. Check the context before starting. Never redirect another project's Docker daemon.

```sh
docker context show
docker info --format '{{.OSType}}/{{.Architecture}}'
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

Build before `up`, only on a fresh engine: the image is local-only, so `--pull never` cannot fetch it, and the `docker image inspect` guard skips the build when the image already exists, so an existing engine needs no needless rebuild. If the image is stale, coordinate a rebuild and recreation after all writers finish. The metadata probe checks the mount and workspace manifest. Run a focused test for behavioral evidence. The first test may download dependencies.

```sh
foundation_compose exec -T workspace cargo test --locked -p erpx-catalog --test trust
foundation_compose exec -T workspace sh -lc 'pwd && rustup target list --installed'
```

For an interactive shell use `foundation_compose exec workspace sh`. An editor can attach to the running workspace at `/workspace/erpx`. Select the Foundation configuration explicitly. The root Dev Container is for the separate demo. To resume in a new terminal restore the context, key and function above. Check `foundation_compose ps`. Only the workspace owner may run `foundation_compose stop workspace` after all users finish. Keep named volumes.

### Shared workflow for people and agents

The lead starts or reuses one workspace. Give each worker the exact Docker context, Compose file, key, root, resource grant and focused command. Shell functions do not pass automatically into fresh sessions. Repeat the setup or use the equivalent explicit Compose command. Do not create a container per worker. Coordinate shared build output, lockfiles, databases, ports and fixtures. Independent edits, reviews and isolated tests can proceed in parallel.

Run repository commands, dependency installation, code generation, Rust checks, Web/WASM work, documentation tooling and supported tests inside Linux. Use the host only for necessary orchestration, credential-backed Git transport and genuinely native tasks such as the Apple SDK, native Blitz windows and VoiceOver. Keep credentials outside images. Record each host exception and the reason. Missing tools use a reproducible shared layer, a recorded local isolated install, or a documented blocker. Never silently install or run the missing tool on the host. Keep Linux package directories separate from host artifacts.

If Compose cannot find a service, compare context, project key and checkout root with the lead. For missing dependencies check the required layer. Never fix a cache issue by pruning other projects. Public development uses synthetic data in disposable services. No private dump is part of onboarding. See [development operations](../../docs/status/foundation/contracts/operations.md) for the separate operator migration.

### Development edge status (operator-owned)

Cloudflare is operator-only and is not a prerequisite for Foundation work. The shared development connector now runs in Docker on the `colima-erpx-foundation` context (host `com.erpx.tunnel` disabled and unloaded); the five registered development health endpoints returned 200 and the retired staging and `erpx-internal` hostnames returned 404 at last check. Remote DNS deletion is not verified, so do not rely on it. The host development gateway on 3100, private API on 3197, jobs and database remain authoritative until a verified cutover replaces them; this workspace only forwards development traffic and changes none of them. See the [erpx-local tunnel project](../../ops/cloudflare/erpx-local/README.md), the [environment guide](../../docs/development/environment.md), and [local development](../../docs/development.md). The 2026-12-17 database rehearsal snapshot recorded there (10 databases rehearsed into an isolated destination, host still authoritative, final transfer not executed) and the scanner state (none in this variant; legacy-demo scanner private, retirement last at any future cutover) change none of these boundaries. A lead or agent working inside the running workspace can use the explicit form `docker --context colima-erpx-foundation exec -w /workspace/erpx <workspace-container> sh -c '<command>'` from the host, or `foundation_compose exec` from a shell that has the helper.

## Optional trusted edge and development migration (opt-in only)

This Foundation workspace runs no edge, no native API, and no database, and starting it provisions, migrates, and seeds nothing. The optional trusted edge is closed by default: loopback bind and upstreams only, Cloudflare trust off unless strict-parsed on, every client-supplied identity and proof header stripped, and the native gate stripping identity headers until a lead separately provisions one identical 32-byte key to both the edge and native processes through a root-only secret store. No key value or token example belongs in this repository. The full manual, including loopback Cloudflare proxy isolation preconditions and the keyed contributor-container migration opt-in (`dev-container-services.sh`, `dev-container-bootstrap.ts`, `migrate-development.ts`), is in [development operations](../../docs/status/foundation/contracts/operations.md#optional-trusted-edge-identity-closed-by-default). Reading it activates nothing.

## Contents and justification

| File | Role |
| --- | --- |
| `Dockerfile` | Pinned Rust base plus six system packages, rustfmt, Clippy, sccache, the dev-scripts layer (Node.js, Bun, Python 3 with pip), and the web layer (wasm32 target, Dioxus CLI) |
| `compose.yaml` | One `workspace` service, bind-mounted checkout, four segregated cache volumes, plus the opt-in profile-gated `pgtools` service |
| `devcontainer.json` | VS Code Dev Containers entry point referencing `compose.yaml` |
| `measure-cache.sh` | Opt-in read-only cache label, sizes, and `sccache --show-stats` snapshot helper; never builds, downloads, or prunes |

Opt-in PostgreSQL 18.6 client tools: the profile-gated `pgtools` service uses the same digest-pinned `postgres:18.6-trixie@sha256:979bccfd…` image as `ops/containers/development-services.compose.yaml`. The default `foundation_compose up workspace` does not start it and it runs no database server and publishes no port; run `foundation_compose --profile pgtools run --rm pgtools pg_dump --version` (or `psql --version`) for a one-off client-tool invocation.

Base image: `rust:1.99.1-trixie` at digest `sha256:09027f873d45b8ecd1dc86f1fa13b7a62b875c961f017a0e331267b350430137`, reused verbatim from `.devcontainer/Dockerfile` so both variants start from the same tested toolchain image. The build fails unless `rustc` reports 1.99.1 and `cargo`, `rustfmt`, `cargo-clippy`, and `sccache` are executable.

| Package | Why this set requires it |
| --- | --- |
| `build-essential` | C compiler and linker for native build scripts and assembly in workspace dependencies such as `ring` |
| `pkg-config` | System probe used by `openssl-sys` and other `-sys` crates in `workspace.dependencies` |
| `libssl-dev` | System OpenSSL headers and libraries for the `openssl` workspace dependency |
| `ca-certificates` | TLS trust for Cargo registry and Git fetches |
| `git` | Git sources and checkout operations |
| `sccache` | Required by `.cargo/config.toml` (`rustc-wrapper = "sccache"`); without it every Cargo invocation in the workspace fails |
| `python3`, `python3-pip`, `python3-venv` | Python 3.13 for `scripts/docs` tooling; pip plus venv support (the base image's Python has neither) |
| Node.js 26.11.1 (`node` binary, digest-pinned `node:26.11.1-trixie` stage) | Dev scripts; hosted Node range is 26.11.1, and the build asserts `node --version` = v26.11.1 |
| Bun 1.4.3 (`bun`/`bunx`, digest-pinned `oven/bun:1.4.3-debian` stage) | Dev scripts and JS tooling; the build asserts `bun --version` = 1.4.3 |
| `wasm32-unknown-unknown` target (rustup, toolchain 1.99.1) | Web/WASM builds with `dx` |
| Dioxus CLI 0.8.0-alpha.4 (`dx`, checksum-verified upstream release binary per architecture) | Web builds; prints `dioxus 0.8.0-alpha.4 (d1d8839)`, matching the host `dx` |

This variant now provisions Python 3 with pip and venv, Node.js 26.11.1, Bun 1.4.3, the `wasm32-unknown-unknown` target, and the Dioxus CLI. Still excluded: Tesseract, Poppler, libheif, image libraries, the libvips source provisioning under `/opt/erpx-vips`, PostgreSQL, scanner, mailbox, and HTTPS services. The libvips crate (`libvips = "=2.3.0"` in the workspace) is not satisfiable from Debian trixie apt packages: the trixie candidate is `libvips-dev` 8.16.1-1+deb13u2, while `modules/files/server/build.rs` probes pkg-config with `atleast_version("8.18.7")` and the preview runtime gates in `modules/files/server/src/adapters/preview_process.rs` and `modules/files/server/src/adapters/attachments/preview.ts` require the exact version string `8.18.7`. Apt libvips therefore fails the files server build outright; the qualified source provisioning at `/opt/erpx-vips` (8.18.7, as in the default `.devcontainer/` variant) remains the path for that crate, so preview-provider builds stay out of scope for this variant. No project source, cache, or host `target/` is baked into image layers; the only copied files are the `node` and `bun` binaries from their digest-pinned stage images.

## Toolchain source of truth

Do not edit versions here. The workspace owns them and this variant mirrors them:

| Source | Value |
| --- | --- |
| `rust-toolchain.toml` | channel `1.99.1`, profile `minimal`, components `rustfmt`, `clippy`, targets `wasm32-unknown-unknown` |
| `Cargo.toml` `[workspace.package]` | version `0.1.0`, edition `2024`, rust-version `1.99.1`, license `Apache-2.0`, publish `false` |

Member packages inherit these; for example `platform/composition/Cargo.toml` and `modules/pos/server/Cargo.toml` use `version.workspace = true`, `edition.workspace = true`, `rust-version.workspace = true`, `license.workspace = true`, and `publish.workspace = true`. If the workspace toolchain changes, update the base image tag and digest, the `rustup component add` toolchain, every `rust1.99.1` volume suffix, and this table in the same change, then re-measure. The `sccache` package version is the Debian trixie package version at build time; record it with `sccache --version` during measurement instead of pinning an unverified number here.

## Hosts: Linux, macOS, and WSL 2

One Linux container definition serves all three hosts through Docker Engine on Linux, Docker Desktop or Colima on macOS, and Docker Desktop WSL 2 integration on Windows. The checkout is bind-mounted from `../..` relative to this directory (the repository root), and `workspaceFolder` is `/workspace/erpx` on every host. Linux volumes are container storage only; never reuse them as a macOS native `target/` (per `architecture.md`: separate by physical checkout, host OS, CPU, and toolchain). macOS Native verification stays on a Mac with the Mac toolchain, outside this container.

Set the segregation key in the shell that launches the container, before opening it:

```sh
export ERPX_FOUNDATION_KEY="erpx-$(pwd -P | cksum | cut -d' ' -f1)-$(uname -m)"
```

Use the `uname -m` value verbatim (for example `arm64` or `x86_64`); do not translate it by hand. On WSL 2, run the export inside the WSL terminal that starts VS Code. Compose fails fast when the key is unset, so a missing key cannot silently share caches across checkouts or architectures.

## Cache volumes

Registry, Git sources, build output, and sccache output are separate volumes. Build output is never mixed with registry or Git caches, matching the CI rule in `architecture.md`.

| Volume | Mount | Name suffix |
| --- | --- | --- |
| `cargo-target` | `/workspace/erpx/target` | `-rust1.99.1-target` |
| `cargo-registry` | `/usr/local/cargo/registry` | `-rust1.99.1-registry` |
| `cargo-git` | `/usr/local/cargo/git` | `-rust1.99.1-git` |
| `sccache-cache` | `/sccache` | `-rust1.99.1-sccache` |

Every volume name is `erpx-foundation-<ERPX_FOUNDATION_KEY>-rust1.99.1-<kind>`, so caches are segregated by checkout, architecture, and toolchain. `SCCACHE_DIR=/sccache` and `CARGO_INCREMENTAL=0` are set in both the Dockerfile and compose. Treat the incremental setting as a measurement variable: per `architecture.md`, verify sccache together with incremental compilation and the `dx` wrapper, and do not assume link-stage caching or any speedup. No tokens or credentials belong in these volumes, and Enterprise sources must never enter a public cache.

## Measurement protocol (lead runs; ARM64 results recorded 2026-12-16)

Run from a clean copy of the baseline SHA, separately on ARM64 and AMD64, in a separate test checkout with initially empty volumes. Never clear the team `target/`. Record SHA, host OS, `uname -m`, and tool versions with every result set, and report backend-only, web, and service-inclusive sets separately (see `architecture.md`, Smallest-set criteria in P03-DEV).

```sh
export ERPX_FOUNDATION_KEY="erpx-$(pwd -P | cksum | cut -d' ' -f1)-$(uname -m)"
cd .devcontainer/foundation
docker compose build --progress=plain workspace
docker image inspect erpx-foundation-rust1.99.1:local --format '{{.Id}} {{.Size}}'
docker run --rm erpx-foundation-rust1.99.1:local sh -c 'rustc --version; cargo --version; sccache --version; rustfmt --version; cargo clippy --version'
```

Then, inside the running container on the test checkout:

```sh
cargo metadata --no-deps --format-version 1 >/dev/null
cargo tree -p <package>
sccache --show-stats
cargo build --timings -p <package>
sccache --show-stats
cargo build --timings -p <package>
sccache --show-stats
```

Choose `<package>` as one backend crate whose `cargo tree` output avoids the libvips-dependent files server, and record the choice. Repeat the timed build three times on the unchanged SHA and compare the first empty-cache build against the median of the repeats. Keep the Fresh and Compiling lists, timings output, and `sccache --show-stats` before/after output as evidence. Measure space after first and repeat builds with `du -sh target` in the container and `docker system df -v` on the host, reporting volume and cache figures separately from image size. Also verify the no-cache path: remove the volumes for the test key only, rebuild from source and lockfile, and confirm success. Confirm `cargo metadata` and any `dx` log reference `/workspace/erpx` and `/workspace/erpx/target` before drawing conclusions.

| Set | Arch | Image size | Download to ready | First build | Repeat median | Cache + target on disk |
| --- | --- | --- | --- | --- | --- | --- |
| backend-only (this variant) | ARM64 | 580,760,386 B | 556,732,592 B (base image pull; foundation layers not separately measured) | 13.89s (no-cache, 79 crate downloads) | ≈0.115s Fresh (n=2) | target 579M, registry 107M, sccache 106M after cold+warm+test; 623M/121M after Clippy |
| backend-only (this variant) | AMD64 | not measured (base only: 602,016,226 B) | 602,009,422 B (base image pull) | not measured | not measured | base unique disk 2.342 GB; foundation layers not measured |

Recorded 2026-12-16 at SHA `c0d31e4e21` on macOS 27.2.1 (Apple M3 Max), Colima profile `erpx-foundation` (aarch64, Docker 29.10.2) with a clean separate checkout and fresh volumes keyed `erpx-foundation-checkout-aarch64-rust1.99.1-*`. In-container tests passed 39/39 (Catalog, Client, Edge). Strict Clippy failed at that SHA on one `collapsible_if` in `platform/catalog/src/store.rs`; the fix is in the working tree and reverified by the lead's clippy gate. AMD64 figures are base-image pull/inspect only (qemu smoke `uname -m` = x86_64; timings invalid and not taken). Fill only cells actually measured, with the exact commands above.

## Cache measurement helper (opt-in, read-only)

`measure-cache.sh` captures the label, directory sizes, and sccache statistics that the measurement protocol above asks for, so contributors do not retype them differently per machine. It is opt-in: with no mode it prints help and exits `0`. An explicit mode is required for any output beyond help.

| Mode | Output |
| --- | --- |
| `label` | UTC time, `pwd`, host, `uname -m`, `dpkg` architecture when present, git HEAD, branch and dirty count, `rustc`/`cargo`/`cargo clippy`/`sccache`/`rustfmt`/`dx` versions, `SCCACHE_DIR`, `CARGO_TARGET_DIR` |
| `sizes` | The label, then byte (`du -sb`, falling back to `du -sk`) and human (`du -sh`) sizes for target, cargo registry, cargo git, and sccache directories |
| `snapshot` | The label and sizes, then `sccache --show-stats` when `sccache` is present |

Missing directories and tools are reported as `absent`, not errors. Unknown or repeated arguments exit `2`. The helper never builds, downloads, prunes, removes volumes, edits files, or calls Docker, and it never clears the team `target/`. Paths default to `$CARGO_TARGET_DIR` or `./target`, `$CARGO_HOME/registry` and `$CARGO_HOME/git` (else `$HOME/.cargo/...` when `CARGO_HOME` is unset, else `/usr/local/cargo/...`), and `$SCCACHE_DIR` or `/sccache`. Override any of them with `--target=PATH`, `--registry=PATH`, `--git-cache=PATH`, or `--sccache=PATH`, or with `ERPX_MEASURE_TARGET`, `ERPX_MEASURE_REGISTRY`, `ERPX_MEASURE_GIT`, or `ERPX_MEASURE_SCCACHE`.

Restore the Docker context, `ERPX_FOUNDATION_KEY`, and `foundation_compose` function from the quickstart, then run the helper inside the running workspace:

```sh
foundation_compose exec -T workspace sh .devcontainer/foundation/measure-cache.sh snapshot
foundation_compose exec -T workspace sh .devcontainer/foundation/measure-cache.sh sizes --target=/workspace/erpx/target
foundation_compose exec -T workspace sh .devcontainer/foundation/measure-cache.sh --help
```

Use it around the timed builds in the protocol above, at the same SHA and with the same checkout and key: `snapshot` before the first build, `snapshot` after the first build, and `snapshot` after the repeat builds. Keep each output verbatim with its result row; the label supplies the SHA, host, architecture, and tool versions the protocol requires. The helper does not time builds, trigger downloads, or perform the no-cache rebuild check, so it does not replace those protocol steps. Image and host disk figures still come from `docker image inspect erpx-foundation-rust1.99.1:local` and `docker system df -v` on the host; record compressed `.Size`, uncompressed disk use, and in-container directory sizes as separate quantities. Report backend-only, web, and service-inclusive sets separately, the first empty-cache build separately from the median of three unchanged-SHA repeats.

Every platform run below uses a clean separate test checkout at a recorded SHA with initially empty volumes for its own test key. Fill only cells actually measured on that platform; an unavailable platform stays `not measured`.

### Real Linux AMD64

Run on a native `x86_64` Linux host, not under emulation. Confirm both views before starting: host `uname -m` prints `x86_64` and `docker info --format '{{.OSType}}/{{.Architecture}}'` prints `linux/x86_64`. A `linux/amd64` container on an ARM host (for example `--platform linux/amd64` under Colima on macOS, where `uname -m` prints `x86_64` only inside the emulated container) is QEMU emulation: label any such output emulated, and never record its timings as native AMD64 results (see the AMD64 addendum below).

```sh
export ERPX_FOUNDATION_KEY="erpx-$(pwd -P | cksum | cut -d' ' -f1)-$(uname -m)"
foundation_compose up -d --no-recreate --pull never workspace
foundation_compose exec -T workspace sh .devcontainer/foundation/measure-cache.sh snapshot
foundation_compose exec -T workspace sh -c 'cargo build --locked --timings -p erpx-catalog'
foundation_compose exec -T workspace sh .devcontainer/foundation/measure-cache.sh snapshot
```

Repeat the timed `erpx-catalog` build (a backend crate whose `cargo tree` avoids the libvips-dependent files server) three times on the unchanged SHA, then take a final `snapshot`. Remove only your own test-key volumes after recording, when no one else is using that key; the helper never removes them.

### WSL 2

Run every step inside the WSL 2 distro terminal, with Docker Desktop WSL 2 integration or a Docker engine in the distro as in the quickstart. Use PowerShell only to record host facts such as `wsl --version` and the distro list; do not run Compose from PowerShell or `cmd`. Put the test checkout in the WSL filesystem (for example `~/work/erpx`), not under `/mnt/c`, and record the path, because bind-mount performance differs. Inside WSL, export the key with the WSL `uname -m` (expected `x86_64` on an AMD64 Windows host), start the workspace, and run the same `snapshot` / timed-build / `snapshot` sequence as Linux AMD64. Record the distro name and `uname -a` with the label. WSL 2 results cannot be produced from a macOS host.

### Mac fork tests

A Mac fork test uses a separate clean clone or checkout on the Mac, never the team checkout and never a Mac native `target/` shared with the container volumes. Export `DOCKER_CONTEXT=colima-erpx-foundation` for the existing Colima profile (see the quickstart), derive `ERPX_FOUNDATION_KEY` from the fork checkout as above (`uname -m` prints `arm64` on Apple silicon), start the workspace, and run the same `snapshot` / timed-build / `snapshot` sequence. Compare against the recorded ARM64 row only at the same SHA and toolchain, and record the Colima host facts with the label. A passing helper run does not prove editor attach; Dev Containers attach remains a separate unverified check.

## Limits

The Compose build and targeted tests passed on Linux ARM64 under Colima on macOS from a clean separate checkout. See the [P03 record](../../docs/status/foundation/delivery/p03.md) for measurements. VS Code Dev Containers attach remains unverified (the extension is not installed on this host), as do native AMD64 timings and WSL 2. Full-workspace builds that need libvips or the bundled services require the default `.devcontainer/` variant. Reopening with caches disabled must still build from source; if it does not, that failure is the finding to report, not a reason to restore stale output as evidence.

## AMD64 addendum (2026-12-16, QEMU-emulated on an ARM64 host)

Measured 2026-12-16 at HEAD `c0a5b0f86d3515ed43a9ae2eaa616629d5074242` on macOS 27.2.1 (host `uname -m` = `arm64`) against the already-running Colima profile `erpx-foundation` (aarch64, 3 CPU, 5 GiB, 28 GiB disk; Docker client 29.10.2, server 29.5.2; socket `unix:///Users/fluke/.colima/erpx-foundation/docker.sock`). No profile was started, stopped, or modified; no other profile was touched. All AMD64 execution below is QEMU user emulation of `linux/amd64` on that ARM64 host (`docker run --platform linux/amd64 ... uname -m` prints `x86_64`), so build timings are emulation timings, not native AMD64 timings. Native AMD64 timing remains not measured. This host has no `docker buildx` plugin (`docker buildx` reports an unknown command and no `docker-buildx` binary is installed), so builds used the legacy builder. The legacy builder ignored `--platform linux/amd64` for the digest-pinned `FROM rust:...@sha256:09027...` reference: a first Foundation build that way (9.63s) silently produced an `arm64` image of 580,760,183 B (apt fetched arm64 packages), which was deleted. The AMD64 results below therefore built from the already-pulled AMD64 base child image by ID, with the Dockerfile text otherwise unchanged, and any substitution is stated per result. Image byte figures are `docker image inspect` `.Size` values (compressed content size under this daemon's containerd image store); disk figures are `docker system df -v` SIZE / SHARED SIZE / UNIQUE SIZE (uncompressed). Compressed download figures are sums of the per-architecture manifest layer sizes (`size` fields) fetched from `registry-1.docker.io` with a pull-scoped token, plus the stated config and manifest blob sizes where shown.

| Variant | Arch | Compressed layers (manifest) | Image inspect `.Size` | Disk SIZE / UNIQUE (`df -v`) | Build result |
| --- | --- | --- | --- | --- | --- |
| Foundation base `rust:1.99.1-trixie@sha256:09027...` | AMD64 | 601,848,698 B (5 layers; config 4,870 B; manifest 1,934 B) | 602,016,226 B (child `3ddd9771c00e`) | 2.34 GB / 2.342 GB shared base | Pull already present this run ("Image is up to date", 4.39s); inspect figure matches the earlier-recorded base-only figure exactly |
| Foundation (this variant) | AMD64 | base above plus locally built layer: 24,843,795 B `.Size` delta over base | 626,860,021 B (`2a9e95c6a5e3`, 7 layers) | 2.43 GB / 92.17 MB unique | No-cache build 28.31s real under emulation; retained as `erpx-foundation-rust1.99.1:amd64-measure` |
| Default `.devcontainer/` bases: `node:26.11.1-trixie@sha256:32fa9...` | AMD64 | 444,478,583 B (7 layers; config 5,138 B; manifest 2,297 B) | not separately inspectable (list entry only) | 1.8 GB / 1.615 GB unique | Pulled this run in 20.41s ("Downloaded newer image") |
| Default bases: `oven/bun:1.4.3-debian@sha256:923be...` | AMD64 | 94,721,500 B (7 layers; config 4,214 B; manifest 1,620 B) | not separately inspectable (list entry only) | 325 MB / 140.9 MB unique | Pulled this run in 7.19s |
| Default bases combined | AMD64 | 1,091,655,581 B unique layers across rust+node+bun (18 distinct layers after dedupe) | — | — | Sum of the three layer lists counts the shared Debian base layer twice; the deduped figure counts it once |
| Default `.devcontainer/` variant | AMD64 | bases above | final image not measured (build failed, see below); Step 9 intermediate was 729,241,118 B | Step 9 intermediate: 2.78 GB / 441.8 MB unique | Failed at Step 10/12 after 48.04s; intermediate image and failed builder container then deleted to free shared-profile disk |

Foundation AMD64 smoke in the built image (`docker run --platform linux/amd64 --rm erpx-foundation-rust1.99.1:amd64-measure sh -c '...'`, exit 0): `uname -m` = `x86_64`, `dpkg --print-architecture` = `amd64`, `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1`, `sccache 0.10.0`, `rustfmt 1.10.0-stable`, `cargo clippy 0.1.99`. QEMU jemalloc `MADV_DONTNEED` warnings appear on stderr and do not affect results.

Cold/warm protocol on the Foundation AMD64 image (fresh volumes `erpx-foundation-amd64probe-x86_64-rust1.99.1-target|registry|git|sccache`, retained after the run; checkout bind-mounted at `/workspace/erpx` from the working tree at the HEAD above, which had 12 dirty entries when checked; crate `erpx-catalog`, which avoids the libvips-dependent files server): cold `timeout 600 cargo build --locked -p erpx-catalog` exited 0 in 77s elapsed (crates.io index update, 20 crates downloaded, 21 `Compiling` lines including `erpx-catalog` itself); warm repeat of the same command exited 0 in 1s elapsed (cargo `Finished` in 0.65s, Fresh). `sccache --show-stats` after the cold build reported 38 cache misses (22 Rust, 16 C/C++), 0 hits, 1 compilation failure counted by sccache, average compiler time 2.751s; after the warm repeat hits remained 0. Final container `du -sh`: `target` 124M, `/usr/local/cargo/registry` 73M, `/usr/local/cargo/git` 4.0K, `/sccache` 20M. The 600s cap was not reached (cold 77s), and no partial timing had to be recorded for this variant. These are emulated timings on an ARM64 host and must not be read as native AMD64 performance.

Default variant AMD64 build attempt: built with a stdin copy of `.devcontainer/Dockerfile` differing only in the rust base reference (`FROM 3ddd9771c00e`, the AMD64 child of the same pinned digest, because the legacy builder selects the ARM64 child for the digest reference) and a build context containing only the five files the Dockerfile copies (`scripts/testing/provision-native-worker.ts`, `native-worker-toolchain.ts`, `native-worker-link-flags.ts`, `cargo-build-profile.ts`, `fixtures/files/native-toolchain/sources.json` copied to a scratch directory; the repository has no `.dockerignore`). Steps 1-9 succeeded under emulation, including the amd64 apt install and the `node --version` = v26.11.1, `bun --version` = 1.4.3, and `rustc 1.99.1` checks. Step 10/12 (libvips provisioning via `bun scripts/testing/provision-native-worker.ts --prefix=/opt/erpx-vips`) failed after 48.04s total: the AMD64 Bun 1.4.3 binary segfaulted under QEMU user emulation (`CPU lacks AVX support`, features `no_avx2 no_avx`, `panic: Segmentation fault at address 0x0`, exit 139). Final default-variant AMD64 image bytes and unique disk use therefore remain not measured; they are blocked on a native AMD64 host (or an emulation that exposes AVX to Bun), not on the variant definition as far as Steps 1-9 exercised it.

ARM64 re-check (this run, same daemon): the recorded ARM64 Foundation figure of 580,760,386 B still exists on retained dangling image `ae889ba19648`, but the currently tagged `erpx-foundation-rust1.99.1:local` (`66d966f6f63e`, rebuilt later the same day) inspects at 580,760,438 B, 52 B larger. The entries above are consequently not re-recorded as matching. For reference, the ARM64 rust base child currently inspects at 556,578,291 B `.Size`, which is a different quantity from the recorded 556,732,592 B base-pull download figure and is not directly comparable.

Editor attach check (this host, nothing installed): VS Code 1.151.0 does not have the Dev Containers extension (`ms-vscode-remote.remote-containers` is absent from both `code --list-extensions` and `~/.vscode/extensions`; the installed `ms-azuretools.vscode-containers` 2.5.3 is the separate Containers extension). Cursor does have `anysphere.remote-containers` 1.0.39 installed. Attach was not performed in either editor, so Dev Containers attach remains unverified. WSL 2 remains not measurable here because this host is macOS with no Windows/WSL host.

Exact commands used for the principal AMD64 results (with `DOCKER_HOST=unix:///Users/fluke/.colima/erpx-foundation/docker.sock` exported):

```sh
docker pull --platform linux/amd64 rust:1.99.1-trixie@sha256:09027f873d45b8ecd1dc86f1fa13b7a62b875c961f017a0e331267b350430137
docker pull --platform linux/amd64 node:26.11.1-trixie@sha256:32fa97f3363975684b08bf4e8a68a47c7905175cc20275b50b974bbd02aba731
docker pull --platform linux/amd64 oven/bun:1.4.3-debian@sha256:923bedb355f7746666659f71e724998159a5c8c54bd1cb1030e1975a0698415b
docker image inspect 3ddd9771c00e --format 'arch={{.Architecture}} size={{.Size}}'
docker build --platform linux/amd64 --no-cache -t erpx-foundation-rust1.99.1:amd64-measure -f - .devcontainer/foundation <<'EOF'
FROM 3ddd9771c00e
RUN apt-get update && apt-get install -y --no-install-recommends build-essential ca-certificates git libssl-dev pkg-config sccache && rm -rf /var/lib/apt/lists/* && rustup component add --toolchain 1.99.1 rustfmt clippy && rustc --version | grep -q '^rustc 1\.99\.1 ' && test -x "$(command -v sccache)" && test -x "$(command -v cargo)" && test -x "$(command -v rustfmt)" && test -x "$(command -v cargo-clippy)"
ENV SCCACHE_DIR=/sccache CARGO_INCREMENTAL=0
WORKDIR /workspace/erpx
EOF
docker run --platform linux/amd64 --rm -v /Users/fluke/Desktop/Work/erpx:/workspace/erpx -v erpx-foundation-amd64probe-x86_64-rust1.99.1-target:/workspace/erpx/target -v erpx-foundation-amd64probe-x86_64-rust1.99.1-registry:/usr/local/cargo/registry -v erpx-foundation-amd64probe-x86_64-rust1.99.1-git:/usr/local/cargo/git -v erpx-foundation-amd64probe-x86_64-rust1.99.1-sccache:/sccache erpx-foundation-rust1.99.1:amd64-measure sh -c 'timeout 600 cargo build --locked -p erpx-catalog'
docker system df -v
```
