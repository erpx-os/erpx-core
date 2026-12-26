# P03-DEV evidence — Dev Container claim verification

Worker-only evidence lane `P03-DEV`. This file verifies the Dev Container
claims in `.devcontainer/foundation/` and
[delivery/p03.md](p03.md) (P03-DEV and Container-first rollout) against the
files at HEAD and against live probes in the prescribed workspace. It edits
no code, no queue, and no shared manifest, and it closes nothing: the queue
entry `P03-DEV` in [queue.json](../queue.json) stays `in_progress`, which is
correct on the evidence below.

- Verified 2026-12-18 (snapshot label `2026-12-18T01:34:29Z`).
- Tested HEAD `6777bc0fd500ca4a67e1f903b378ca71992503be` on
  `codex/erpx-dioxus-foundation`, working tree dirty (160 porcelain entries
  at probe time, other lanes' WIP). Live probes therefore prove toolchain,
  mount, image, and volume facts; they do not reproduce the clean-fork
  timings, which were recorded at `c0d31e4e21` in a separate clean checkout.
- Grant invocation for every Cargo command (no Cargo on the host):

  ```sh
  export DOCKER_CONTEXT=colima-erpx-foundation
  export ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1
  docker-compose -f .devcontainer/foundation/compose.yaml exec -T \
    -e ERPX_BUN_BIN=/usr/local/bin/bun -e CARGO_BUILD_JOBS=1 \
    workspace sh -ec '… in /workspace/erpx …'
  ```

  The first sandboxed Docker probe was refused at the Colima socket; the
  live probes were re-run unsandboxed for host orchestration only (reaching
  the container engine). All Cargo ran inside the container.

## Live verification (2026-12-18, this lane)

| Fact | Observed |
| --- | --- |
| Host | macOS 27.2.1, `Darwin arm64` |
| Docker context | `colima-erpx-foundation`; `docker info` = `linux/aarch64`, server 29.5.2; Colima profile `erpx-foundation` Running aarch64, 3 CPU / 10 GiB / 150 GiB |
| Compose | `config --quiet` OK; service `workspace` Up 5 hours, image `erpx-foundation-rust1.99.1:local`, command `sleep infinity`, no published ports |
| Image | `arch=arm64 size=755595587 layers=12`, created 2026-12-17 — the layers image, not the 580 MB base-only image (see Discrepancies) |
| Mount | `pwd` = `/workspace/erpx`, `Cargo.toml` present, `git rev-parse HEAD` matches the host HEAD |
| Toolchain in container | rustc 1.99.1, cargo 1.99.1, clippy 0.1.99, rustfmt 1.10.0-stable, sccache 0.10.0, node v26.11.1, bun 1.4.3, `dioxus 0.8.0-alpha.4 (d1d8839)`, Python 3.13.5 |
| Targets installed | `aarch64-unknown-linux-gnu`, `wasm32-unknown-unknown` |
| Cargo metadata | `cargo metadata --locked --offline --no-deps` OK (pre-existing warning: profiles for non-root package `modules/ai-platform/server` ignored) |
| Volumes for this key | all four present: `erpx-foundation-checkout-arch-rust1.99.1-rust1.99.1-{target,registry,git,sccache}` |
| libvips | `/opt/erpx-vips` absent in this variant (probe exit 2), matching the documented exclusion |
| Editor extensions on host | VS Code: `ms-azuretools.vscode-containers` present, `ms-vscode-remote.remote-containers` absent (`code --list-extensions` and `~/.vscode/extensions`); Cursor: `anysphere.remote-containers-1.0.39` present, also `ms-azuretools.vscode-containers-2.4.1-universal` |
| Shared cache snapshot (`measure-cache.sh snapshot`, shared team volumes — not a clean-fork protocol run) | target 26,171,424,347 B (25G), registry 592,774,539 B (665M), git cache 0 B, sccache 10,734,816,617 B (11G), cache at its 10 GiB max; 281 hits / 925 misses |

Worker gotcha found live: `compose.yaml` passes only
`ERPX_FOUNDATION_KEY`, `SCCACHE_DIR`, and `CARGO_INCREMENTAL` into the
service environment. `ERPX_BUN_BIN` and `CARGO_BUILD_JOBS` set on the host
shell do not propagate; without `exec -e` they read `unset` inside the
container. With `-e ERPX_BUN_BIN=/usr/local/bin/bun`, bun reports 1.4.3 and
offline metadata passes.

## Claim verdicts

### macOS ARM64 — measured, as a historical clean-fork record

Supported. [p03.md](p03.md) P03-DEV and the
[Dev Container guide](../../../../.devcontainer/foundation/README.md)
measurement table agree on the `c0d31e4e21` (2026-12-16) clean-fork run on
macOS 27.2.1 / Apple M3 Max / Colima aarch64: fresh volumes, no-cache first
build 13.89s with 79 crate downloads, warm repeats Fresh at ≈0.115s (n=2),
in-container tests 39/39, strict Clippy failed at that SHA on one Catalog
`collapsible_if` with the fix claimed lead-verified. The earlier
21-tests-and-strict-Clippy tick in p03.md is time-scoped to the run before
that regression; neither this lane nor the README re-runs the test or
Clippy suites, so current-tree Clippy status is unverified here.

Two small doc discrepancies, neither hidden:

- Image size is recorded three ways for the same base-only ARM64 variant:
  580,760,416 B (p03.md first bullet only, with the 0.44s / 191 MiB /
  44 MiB-compiler-cache repeat that appears nowhere in the README),
  580,760,386 B (README table, canonical), and 580,760,438 B (README
  AMD64-addendum re-check of the then-tagged image, 52 B larger; the 386 B
  image retained dangling). Differences are 30–52 B; use 580,760,386 B.
- sccache size after tests is 104 MiB in p03.md vs 106M in the README
  table — a snapshot-timing difference, immaterial.

Staleness hazard: those 580 MB figures describe the pre-layers backend-only
Dockerfile at `c0d31e4e21`. Commit `dc4738d030` (2026-12-17) added the
Node/Bun/Python/wasm32/`dx` layers now in
[.devcontainer/foundation/Dockerfile](../../../../.devcontainer/foundation/Dockerfile);
the current `:local` image inspects at 755,595,587 B, which equals
580,760,438 + 174,835,149 exactly — the delta p03.md's Container-first
rollout bullet records. The README Contents table correctly describes the
current layers Dockerfile. Reading the 580 MB table row as the current
image size would be wrong.

### Linux AMD64 — base measured, Foundation build emulated only, native not measured

Split verdict; the documents agree with each other and disclose the limits:

- Base image: measured by pull/inspect — 602,016,226 B inspect size,
  601,848,698 B compressed layers, 602,009,422 B download. Identical in
  both documents.
- Foundation variant under QEMU on the ARM64 host: 626,860,021 B, cold
  `erpx-catalog` build 77s, warm repeat 1s (Finished 0.65s), sccache
  38 misses / 0 hits, final `du` target 124M / registry 73M / sccache 20M.
  These are emulation timings, explicitly not native AMD64 performance
  (`uname -m` = x86_64 only inside the emulated container; the legacy
  builder ignored `--platform` for the digest-pinned base, so the run
  substituted the already-pulled AMD64 child image `3ddd9771c00e` by ID —
  disclosed in the README). That emulated build also used the pre-layers
  Dockerfile; the current layers Dockerfile's per-arch `dx` branches are
  untested on AMD64 in either document.
- Default `.devcontainer/` variant on AMD64: final image bytes not
  measured. The build failed at the libvips step because the AMD64 Bun
  1.4.3 binary segfaults under QEMU without AVX (exit 139); only the
  Step 9 intermediate (729,241,118 B) exists.
- Native Linux AMD64 protocol (timings, editor, comparison against the
  default variant): not measured. The README carries the protocol but no
  results row, and [p03.md](p03.md) correctly leaves the bullet unchecked.

### WSL 2 — not measured, not measurable on this host

No WSL 2 numbers exist in either document, and none can be produced here:
this host is macOS ARM64 with no `wsl`/`wsl.exe` and no `/mnt/c`
(live-checked). The README states WSL 2 results cannot be produced from a
macOS host and prescribes running inside the distro with the checkout in
the WSL filesystem; p03.md leaves the bullet unchecked ("WSL 2 needs a
Windows host"). Accurate as recorded.

### Editor attach — unverified, live-corroborated

VS Code Dev Containers extension absent, Cursor extension present, attach
performed in neither editor — confirmed live on this host today (see the
table above), matching README and p03.md. `devcontainer.json` itself is
well-formed (compose file, `workspace` service, `/workspace/erpx`,
`shutdownAction: none`, rust-analyzer extension), but a correct file is not
an attach proof.

### Container-first rollout bullets

The context/compose/service/root form in p03.md matches live state; its
recorded key `erpx-3595247530-arm64` is the derived per-checkout key from
the 2026-12-17 probe, while this lane's lead-assigned key is
`checkout-arch-rust1.99.1` — same workspace, segregated volumes, both keys
present on the daemon. All layers version claims (Node 26.11.1, Bun 1.4.3,
wasm32 target, `dx` 0.8.0-alpha.4 (d1d8839), Python 3 with pip/venv) were
live-verified above; the end-to-end `dx build` timings in p03.md were not
re-run by this lane and remain document claims. The database/destination
bullets in that section are infra-migration scope (evidence in
[p03-dev-dbs.md](p03-dev-dbs.md)), not verified by this lane.

## Against GOAL.md

[P03 in GOAL.md](../../../../GOAL.md) requires cold/warm Dev Container
results on macOS ARM64, Linux AMD64, and WSL 2. Only the ARM64 set is
fully measured (historical SHA, pre-layers image); AMD64 is pull-measured
plus QEMU-emulated, and WSL 2 is unmeasured. `P03-DEV` therefore cannot
close on current evidence, and the queue's `in_progress` state plus the
unchecked native-protocol bullet in p03.md are the correct record. No
claim in either document asserts native AMD64 or WSL 2 results — the gap
is disclosed, not hidden.

## Not done in this lane

No image rebuild, no clean-fork timing protocol, no test or Clippy suite
re-run, no AMD64 or WSL 2 run, no editor attach, no database or
destination check. Deferred verification is recorded as deferred.

## Next executable step (lead)

On a native `x86_64` Linux host, run the README AMD64 protocol with this
lane's exact invocation form and a fresh test key: confirm host
`uname -m` = `x86_64` and `docker info` = `linux/x86_64`, then
`measure-cache.sh snapshot`, three timed `cargo build --locked -p erpx-catalog`
repeats with snapshots between, recording image `.Size`, download bytes,
and `du` sizes separately; repeat from WSL 2 inside the distro per the
README WSL 2 section. Expected result: the AMD64 and WSL 2 rows move from
`not measured` to measured native numbers, or an evidenced blocker replaces
the blank.
