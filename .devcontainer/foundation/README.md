# ERPX Foundation Dev Container (Rust-first)

Status: files only. Nothing in this directory was built or run by the author. No image size, download volume, build time, or speedup is claimed here. The lead builds, measures, and integrates. Baseline: branch `codex/erpx-dioxus-foundation` at `c69acf59bba1fdef26bd2f84e1f844eaebac67a5`. Contracts: `docs/status/foundation/architecture.md` (Small Dev Container, Cache and build rules, Cache acceptance criteria in P03) and `docs/status/foundation/contracts/operations.md` (Smallest shared Dev Container, Machine matrix, Cache and build measurement). The default container in `.devcontainer/` is unchanged and remains the full operational variant (Node, Bun, native file tools, PostgreSQL, scanner, mailbox, HTTPS). This variant is the separate backend-only set for P03-DEV comparison. It publishes no ports, so ports 3000, 3001, and 8080 are not used. Staging is out of scope.

## Contents and justification

| File | Role |
| --- | --- |
| `Dockerfile` | Pinned Rust base plus six system packages, rustfmt, Clippy, and sccache |
| `compose.yaml` | One `workspace` service, bind-mounted checkout, four segregated cache volumes |
| `devcontainer.json` | VS Code Dev Containers entry point referencing `compose.yaml` |

Base image: `rust:1.99.1-trixie` at digest `sha256:09027f873d45b8ecd1dc86f1fa13b7a62b875c961f017a0e331267b350430137`, reused verbatim from `.devcontainer/Dockerfile` so both variants start from the same tested toolchain image. The build fails unless `rustc` reports 1.99.1 and `cargo`, `rustfmt`, `cargo-clippy`, and `sccache` are executable.

| Package | Why this set requires it |
| --- | --- |
| `build-essential` | C compiler and linker for native build scripts and assembly in workspace dependencies such as `ring` |
| `pkg-config` | System probe used by `openssl-sys` and other `-sys` crates in `workspace.dependencies` |
| `libssl-dev` | System OpenSSL headers and libraries for the `openssl` workspace dependency |
| `ca-certificates` | TLS trust for Cargo registry and Git fetches |
| `git` | Git sources and checkout operations |
| `sccache` | Required by `.cargo/config.toml` (`rustc-wrapper = "sccache"`); without it every Cargo invocation in the workspace fails |

Excluded against the default container: Node.js, Bun, Python tooling, Tesseract, Poppler, libheif, image libraries, and the libvips source provisioning under `/opt/erpx-vips`. Also excluded: WASM target, Dioxus CLI, PostgreSQL, scanner, mailbox, and HTTPS services. Per `architecture.md`, the web layer (WASM target, Dioxus CLI) and database services are separate sets enabled per job, not part of the Rust base. Consequence: crates that probe the provisioned libvips 8.18.7, notably the files server through the `libvips` workspace dependency, do not build in this variant. Scope builds accordingly (see Measurement) or use the default container for full-workspace file work. No project source, cache, or host `target/` is baked into image layers; the Dockerfile copies nothing.

## Toolchain source of truth

Do not edit versions here. The workspace owns them and this variant mirrors them:

| Source | Value |
| --- | --- |
| `rust-toolchain.toml` | channel `1.99.1`, profile `minimal`, components `rustfmt`, `clippy` |
| `Cargo.toml` `[workspace.package]` | version `0.1.0`, edition `2024`, rust-version `1.99.1`, license `Apache-2.0`, publish `false` |

Member packages inherit these; for example `platform/composition/Cargo.toml` and `modules/pos/server/Cargo.toml` use `version.workspace = true`, `edition.workspace = true`, `rust-version.workspace = true`, `license.workspace = true`, and `publish.workspace = true`. If the workspace toolchain changes, update the base image tag and digest, the `rustup component add` toolchain, every `rust1.99.1` volume suffix, and this table in the same change, then re-measure. The `sccache` package version is the Debian trixie package version at build time; record it with `sccache --version` during measurement instead of pinning an unverified number here.

## Hosts: Linux, macOS, and WSL 2

One Linux container definition serves all three hosts through Docker Engine on Linux, Docker Desktop or Colima on macOS, and Docker Desktop WSL 2 integration on Windows. The checkout is bind-mounted from `../..` relative to this directory (the repository root), and `workspaceFolder` is `/workspace/erpx` on every host. Linux volumes are container storage only; never reuse them as a macOS native `target/` (per `architecture.md`: separate by physical checkout, host OS, CPU, and toolchain). macOS Native verification stays on a Mac with the Mac toolchain, outside this container.

Set the segregation key in the shell that launches the container, before opening it:

```sh
export ERPX_FOUNDATION_KEY="$(basename "$PWD")-$(uname -m)"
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
export ERPX_FOUNDATION_KEY="$(basename "$PWD")-$(uname -m)"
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

## Limits

The Compose build and targeted tests passed on Linux ARM64 under Colima on macOS from a clean separate checkout. See the [P03 record](../../docs/status/foundation/delivery/p03.md) for measurements. VS Code Dev Containers attach remains unverified (the extension is not installed on this host), as do native AMD64 timings and WSL 2. Full-workspace builds that need libvips, Node/Bun, or the bundled services require the default `.devcontainer/` variant. Reopening with caches disabled must still build from source; if it does not, that failure is the finding to report, not a reason to restore stale output as evidence.
