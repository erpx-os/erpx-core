# P05-EXIT-NEXT-BUILD evidence 2: remaining Next.js build/deploy surface, with Rust/Dioxus supersession

Lane: `P05-EXIT` (evidence only; no code changed, nothing retired, no queue edit).
Queue task `P05-EXIT-NEXT-BUILD` — “Remove Next.js build and deployment
requirements and stale setup instructions” — is `planned` in
[queue.json](../queue.json). This document recounts what that task must still
remove at the current HEAD and marks, per item, whether Rust/Dioxus packaging
already supersedes it. It replaces no prior document: the first inventory is
[p05-exit-build-evidence.md](p05-exit-build-evidence.md) at HEAD
`6777bc0fd500ca4a67e1f903b378ca71992503be`; the route/case map is
[p05-exit-next.md](p05-exit-next.md).

Checkout HEAD for every count: `0307efa8e75db2595bd1061f847e0360ff0873e2`
(`git rev-parse HEAD`, branch `codex/erpx-dioxus-foundation`). Line counts are
`wc -l`. File counts are `git ls-files` (tracked files only) unless a section
states a disk count. The working tree held unrelated modifications from other
lanes while counting; the lead must re-run the §10 queries on the clean
candidate before any deletion.

Supersession labels, applied throughout:

- `SUPERSEDED` — a Rust/Dioxus artifact, toolchain layer or script already
  performs that build/deploy role today. The Next item may still exist, but
  BUILD deletes it without needing a replacement build.
- `PARTIAL` — the Rust replacement exists only as one slice inside the Next
  chain (for example a Cargo-built native binary bundled by a Next release
  script, or Cargo work orchestrated by a Bun script). Deleting the Next item
  still requires finishing the slice.
- `LIVE-NEXT` — the only path that performs the role today is the Next.js /
  TypeScript one. BUILD can remove it only after the owning family proves a
  tested replacement (see the precondition in §9).

Headline result: the Next build/deploy surface did not grow or shrink since
the first inventory (105 root scripts, 120 workspace manifests, 22
`next.config` files, 83 `ops/` files, 1 workflow — all identical counts, §3).
Rust/Dioxus packaging grew alongside it instead of replacing it in place:
73 Cargo workspace members, a hash-pinned `dx` 0.8.0-alpha.4 layer, a
Cargo-built launcher `.app` preview path, and a Cargo-only CI job now exist
next to the untouched Next chain (§8). Every `LIVE-NEXT` item below therefore
still blocks `P05-EXIT-NEXT-BUILD`; every `SUPERSEDED` item can be deleted
first, in the order given in §9.

## 1. Method and container corroboration

Counts were taken read-only (Python `json` loads of tracked manifests,
`git ls-files` filters, `wc -l`, substring line counts over tracked trees).
No build was executed for this inventory beyond toolchain and metadata
probes. Cargo was never run on the host: every Cargo command ran inside the
Foundation workspace via Compose exec with context `colima-erpx-foundation`,
key `checkout-arch-rust1.99.1`, `ERPX_BUN_BIN=/usr/local/bin/bun` and
`CARGO_BUILD_JOBS=1`. Observed output:

```text
$ docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c '... cargo --version; rustc --version; dx --version; bun --version; node --version; git rev-parse HEAD'
/workspace/erpx
cargo 1.99.1 (5f94df478 2026-08-27)
rustc 1.99.1 (58cf8f9c3 2026-10-13)
dioxus 0.8.0-alpha.4 (d1d8839)
1.4.3
v26.11.1
0307efa8e75db2595bd1061f847e0360ff0873e2

$ cargo metadata --no-deps --format-version 1   (in the same container)
cargo metadata packages 73
workspace_members 73
```

The metadata count (73 packages = 73 workspace members) corroborates the
host-side `Cargo.toml` member count in §8 by an independent route. Host-side
Python recounts and in-container recounts agree on HEAD, root scripts (105),
tracked `next.config.*` (22), tracked `Cargo.toml` (75), `Dioxus.toml` (1),
`ops/` (83) and `.github/` (10).

## 2. Precondition gate (unchanged)

BUILD deletions stay blocked per family until replacements are proven.
Recounted at this HEAD: [cases.csv](../trace/cases.csv) has 1681 rows,
`verification_status=not_verified` on 1681 of 1681 and
`signoff_status=pending_owner_review` on 1681 of 1681. Queue tasks
`P05-EXIT-NEXT-RUNTIME`, `DEPS`, `BUILD` and `VERIFY` are all `planned`.
No counted item below is eligible for deletion on the strength of this
document alone; §9 orders deletions behind that proof.

## 3. Delta against the first BUILD inventory

| Surface | First inventory (HEAD `6777bc0…`) | This recount (HEAD `0307efa8…`) | Delta |
| --- | ---: | ---: | ---: |
| Root `package.json` scripts | 105 | 105 | 0 |
| Workspace manifests (root `workspaces` globs) | 120 | 120 | 0 |
| Workspace `scripts` entries | 278 | 278 | 0 |
| Total script entries | 383 | 383 | 0 |
| Tracked `next.config.*` files | 22 | 22 | 0 |
| `next` / `react` / `react-dom` declaring files | 71 / 69 / 25 | 71 / 69 / 25 | 0 |
| Root scripts with `--conditions=react-server` | 17 | 17 | 0 |
| `.github/workflows/nextjs.yml` (`wc -l`) | 190 | 190 | 0 |
| `.github/actions/test-runtime/action.yml` (`wc -l`) | 88 | 88 | 0 |
| Tracked `.github/` files | 10 | 10 | 0 |
| Tracked `ops/` files (Markdown inside) | 83 (21) | 83 (21) | 0 |
| `ERPX_NODE_BIN` files/lines (tracked `scripts/`,`ops/`,`.github/`,`.devcontainer/`) | 47 / 58 | 47 / 58 | 0 |
| `ERPX_BUN_BIN` files/lines (same roots) | 16 / 18 | 16 / 18 | 0 |
| `next/dist/bin/next` files (same roots) | 11 | 11 | 0 |
| Setup-instruction hits over 15 surfaces (§7) | 3/4/1/4/2/3/4/7/4 | 3/4/1/4/2/3/4/7/4 | 0 |

Conclusion of the delta: nothing in the Next chain was removed between the
two inventories, and no new Next build requirement was added. All movement
visible at this HEAD is additive Rust/Dioxus packaging (§8) beside the
unchanged Next surface.

Recount addendum (HEAD `d1b2d664200454257a21e6b6a05dfcaa5269ab5f`, MAP-1 lane `maprecount2`): every §3 row recounts identical except tracked `ops/` files — 89 (22 Markdown), +6 (+1) since `0307efa8…`, all added under `ops/containers/`: `mac-development-init.sh`, `mac-development-minio.Dockerfile`, `mac-development-proof.py`, `mac-development.compose.yaml`, `mac-development.md`, `mac-development.sh`. The §3.1 M4/R2 census (121 manifests; `next` 71, `react` 69, `react-dom` 25) is likewise identical at this HEAD.

## 4. Package scripts

Query: Python `json` load of the root manifest plus the 120 workspace
manifests matched by the root `workspaces` globs
(`apps/*`, `modules/*/ui`, `modules/*/server`, `modules/identity-access/iam-ui`,
`products/*/ui`, `platform/ui`, `platform/workplace`, `platform/front`,
`platform/contracts`, `platform/native-sdk`, `platform/catalogue`,
`platform/shared/ui`, `platform/shared/server`, `platform/runtime/ui`,
`platform/runtime/server`) in [package.json](../../../../package.json).
Two workspace manifests declare no scripts:
`modules/field-service/server/package.json` and
`platform/native-sdk/package.json`.

### 4.1 Root scripts (105), partitioned without overlap

| Class | Count | Scripts | Label |
| --- | ---: | --- | --- |
| Build / release / cache | 12 | `build`, `build:affected`, `start`, `preview`, `deploy:build`, `deploy:provision`, `deploy:doctor`, `deploy:bootstrap-admin`, `release:prepare`, `release:acceptance`, `cache:report`, `cache:prune` | `LIVE-NEXT`, except the two `PARTIAL` rows in §4.2 |
| Development gateway | 2 | `dev`, `dev:jobs` | `LIVE-NEXT` |
| Scripts carrying `--conditions=react-server` | 17 | 14 `seed:*` entries (including `seed:local`) + `test:business:local`, `test:pms:stripe:sandbox`, `test:pos:stripe:sandbox` (full list in first inventory §1.1) | `LIVE-NEXT` |
| Rust wrappers | 4 | `rust:check`, `rust:clippy`, `rust:fmt`, `rust:test` | `SUPERSEDED`, except `rust:test` is `PARTIAL` (Bun wrapper, §4.2) |
| All other root scripts | 70 | Test runners (`test*` prefix totals 23 entries overall, 3 of them already counted in the react-server row), docs/contract generators, UI checks, DB-local and miscellany | `LIVE-NEXT` / TS tooling |
| **Total** | **105** | 12 + 2 + 17 + 4 + 70 | |

Overlapping prefix counts (not additive with the partition): `test*` 23
entries, `seed:*` 15 entries (14 carry `--conditions=react-server`;
`seed:verify:local` does not). Exactly 5 root script values name the Next
build path directly: `build` and `build:affected` →
`scripts/testing/scoped.ts build`; `start` → `node .next/standalone/server.js`;
`deploy:build` → `scripts/local/build-release.ts`; `release:prepare` →
`scripts/local/prepare-workspace-release.ts`.

### 4.2 Root scripts with a Rust slice already inside

| Script | Rust slice already present | Label |
| --- | --- | --- |
| `rust:check`, `rust:clippy`, `rust:fmt` | Direct `cargo check` / `cargo clippy` / `cargo fmt` values in [package.json](../../../../package.json); no Bun/Node step in the value | `SUPERSEDED` |
| `rust:test` | Value is `bun scripts/testing/rust-unit.ts` (14 lines); Cargo runs only through the Bun wrapper | `PARTIAL` |
| `deploy:build` | `scripts/local/build-release.ts` (130 lines) builds the Next standalone release and additionally builds the native `erpx-operator-readiness` binary with Cargo (`cargo` occurs 2 times; `erpx-operator-readiness` 6 times) | `PARTIAL` |
| `release:prepare` | `scripts/local/prepare-workspace-release.ts` (133 lines) runs per-app isolated Next builds and, at lines 116–119, `cargo build --release --locked -p erpx-platform-composition --bin erpx-server`, copying `release/erpx-server` into the release as `native/erpx-server` | `PARTIAL` |

### 4.3 Workspace scripts (278 entries over 120 manifests)

| Script key | Count | Value pattern | Label |
| --- | ---: | --- | --- |
| `typecheck` | 118 | `tsc --noEmit --project tsconfig.json` (modules/platform) or the app typecheck runner (21 apps) | `LIVE-NEXT` (TS) |
| `lint` | 118 | `eslint src` or the scoped lint runner (21 apps) | `LIVE-NEXT` (TS) |
| `dev` | 21 | `bun run --cwd ../.. dev -- --app=<id>` (all 21 `apps/*/package.json`) | `LIVE-NEXT` |
| `build` | 21 | `bun ../../scripts/local/app-task.ts build --app=<id>` (all 21 apps) | `LIVE-NEXT` |

Grand total: 278 workspace + 105 root = 383 script entries. The 21 per-app
`build` entries are the only per-app path into `next build`; no manifest
contains a `next build` literal. Supersession note: the Rust build targets
for the same products already exist as Cargo members (§8: 24 product UI
crates against only 12 tracked `products/*/ui/package.json` manifests), but
no workspace script invokes Cargo, so these 42 `dev`/`build` entries remain
`LIVE-NEXT` until their apps retire with them.

## 5. Build configuration and toolchain requirements

| Requirement | Count at this HEAD | Label |
| --- | ---: | --- |
| Tracked `next.config.*` files | 22 (1 root `next.config.ts`, 111 lines, + 21 `apps/*/next.config.mjs`) | `LIVE-NEXT` |
| Tracked per-app config sets (21 apps each) | `next.config.mjs` 21, `tsconfig.json` 21, `postcss.config.mjs` 21, `turbo.json` 21 | `LIVE-NEXT` |
| Tracked `turbo.json` including root | 22 | `LIVE-NEXT` |
| Tracked `next-env.d.ts` files | 0 (generated on disk, untracked; not a tracked removal item) | — |
| Root build configs present on disk | 8: `next.config.ts`, `next-env.d.ts`, `tsconfig.json`, `tsconfig.base.json`, `turbo.json`, `eslint.config.mjs`, `postcss.config.mjs`, `components.json` | `LIVE-NEXT` |
| `next` declarations (root + workspace manifests) | 71 files (root `16.4.6` sole skew, override pinned) | `LIVE-NEXT` |
| `react` / `react-dom` declarations | 69 / 25 files, all `19.3.1` | `LIVE-NEXT` |
| Root `engines` + `packageManager` pins | `node 26.11.1`, `bun 1.4.3`, `packageManager bun@1.4.3` | `PARTIAL` (still required by every TS lane; the Rust pins beside them are `SUPERSEDED`, §8) |
| Root `overrides` | 4 entries (`esbuild`, `next`, `undici`, `zod`) | `LIVE-NEXT` |
| Root devDependencies counted | 22, including `turbo 2.11.10`, `eslint-config-next 16.4.3`, `wrangler 4.152.0`, `@cloudflare/vitest-plugin 1.4.7` | `LIVE-NEXT` |
| Bundler assignment | `turbopack` 20 apps, `webpack` 1 (`pos`), `defaultBundler: webpack` ([workspace-settings.json](../../../../scripts/local/workspace-settings.json)) | `LIVE-NEXT` |

Root `next.config.ts` requirements and the per-app factory in
`scripts/local/app-next-config.ts` are inventoried in the first BUILD
inventory §2; the recount confirms the file count and the app delegation
shape are unchanged. Rust-side pinning already exists in parallel and is
not part of this table: [Cargo.toml](../../../../Cargo.toml) pins
`dioxus = "=0.8.0-alpha.4"` once at workspace level and `rust-version =
"1.99.1"`; that pinning role is `SUPERSEDED` for Rust/Dioxus targets, while
the 22 Next configs remain the only configuration for the 21 Next apps.

Negative count (unchanged): `git ls-files` contains 0 paths matching
`wrangler`, `open-next` or `vercel`, and no `vercel.json` exists. The root
`wrangler` devDependency is the only residue and serves historical test
fixtures, not a deployment requirement BUILD must cut over.

## 6. Build and release chain (scripts/)

Line counts are `wc -l` at this HEAD. Behavioural detail for each file is in
the first BUILD inventory §3; this section adds only the supersession label
and the `PARTIAL` Rust slices found on recount.

| Chain file | Lines | Label | Note |
| --- | ---: | --- | --- |
| `scripts/local/app-task.ts` | 31 | `LIVE-NEXT` | `next dev|build` argv construction; Node 26.11.1 gate |
| `scripts/local/isolated-app-build.ts` | 140 | `LIVE-NEXT` | Per-app standalone artifact + `erpx-app-artifact/v2` receipt |
| `scripts/local/app-next-config.ts` | 25 | `LIVE-NEXT` | Per-app `NextConfig` factory |
| `scripts/local/build-release.ts` | 130 | `PARTIAL` | Next standalone release + Cargo-built `erpx-operator-readiness` |
| `scripts/local/prepare-workspace-release.ts` | 133 | `PARTIAL` | Isolated Next builds + Cargo-built `native/erpx-server` |
| `scripts/local/standalone-links.ts` | 61 | `LIVE-NEXT` | Standalone symlink relocation |
| `scripts/local/app-artifact-cache.ts` | 31 | `LIVE-NEXT` | Artifact receipt verification |
| `scripts/local/copy-release-artifact.ts` | 7 | `LIVE-NEXT` | Release artifact copy |
| `scripts/local/workspace-release-manifest.ts` | 86 | `LIVE-NEXT` | Workspace release manifest/verification |
| `scripts/local/workspace-release-gateway.ts` / `workspace-release-jobs.ts` | 12 each | `LIVE-NEXT` | Bundled gateway/jobs entries |
| `scripts/local/build-cache.ts` | 147 | `LIVE-NEXT` | `cache:report` / `cache:prune` over `.next`/`.build` |
| `scripts/local/prepare-next-development.ts` | 154 | `LIVE-NEXT` | Next development tree preparation |
| `scripts/local/contributor-webpack-cache.ts` | 14 | `LIVE-NEXT` | Webpack cache plugin |
| `scripts/testing/scoped.ts` | 157 | `PARTIAL` | Turbo `next build` mode behind `build`/`build:affected`, and Cargo inputs (`cargo` occurs 24 times) behind `test:ci` |
| `scripts/testing/app-artifact-smoke.ts` | 73 | `LIVE-NEXT` | Built-artifact smoke check |
| `scripts/testing/ui-module-build-proof.ts` | 24 | `LIVE-NEXT` | UI-module build proof |
| `scripts/testing/workspace-tasks.ts` | 33 | `LIVE-NEXT` | Workspace task catalogue |
| `scripts/testing/native-worker-toolchain.ts` | 158 | `SUPERSEDED` (native slice) | Cargo check/clippy/build/inspect for native workers (`cargo` 29 occurrences); still invoked through Bun |
| `scripts/testing/rust-unit.ts` | 14 | `PARTIAL` | Bun wrapper behind `rust:test` |

The literal `next/dist/bin/next` occurs in 11 tracked files and
`node_modules/next` in 16 tracked files across `scripts/`, `ops/`,
`.github/` and `.devcontainer/` — identical to the first inventory. No file
contains the literal `next build`; every build spawns the Next binary argv.

## 7. CI workflows and setup instructions

### 7.1 Workflows (`.github/`: 10 tracked files)

One workflow and one composite action carry build/deploy content; the other
8 tracked files are community templates and policy documents with no build
content. Triggers are unchanged: `push` to `development` only,
`pull_request`, `merge_group`, and manual `workflow_dispatch` acceptance.
The workflow contains 0 occurrences of `next build`.

| File | Size | Jobs / steps | Label |
| --- | ---: | --- | --- |
| [.github/workflows/nextjs.yml](../../../../.github/workflows/nextjs.yml) | 190 lines | 3 jobs: `native-worker`, `verification`, `acceptance` | Mixed, below |
| [.github/actions/test-runtime/action.yml](../../../../.github/actions/test-runtime/action.yml) | 88 lines | Composite setup: Node/Bun pins, `bun install --frozen-lockfile`, disposable PostgreSQL, ClamAV/HEIF/Poppler, libvips provisioning, optional Chromium; plus `rustup toolchain install 1.99.1` and native-preview link/inspect steps | `PARTIAL` |

| Job | What it runs today | Label |
| --- | --- | --- |
| `native-worker` | `rustup` 1.99.1 install, hash-pinned libvips prefix, then `native-worker-toolchain.ts` check, clippy, build and ELF/startup inspection. Node 26.11.1 + Bun 1.4.3 are set up only to run those Bun scripts. | `SUPERSEDED` for compilation; `PARTIAL` because Bun remains the runner |
| `verification` | `bun run test:ci --base/--head` (scoped Turbo/TS lanes plus Cargo suites through `scoped.ts`) on disposable PostgreSQL | `LIVE-NEXT` |
| `acceptance` | `bun run release:acceptance --candidate=…` on the manually dispatched clean candidate | `LIVE-NEXT` |

There is still no dedicated Next build job in CI: Next compilation reaches
CI only through `test:ci` and `release:acceptance`. Hosted CI stays deferred
to the final gate under [GOAL.md](../../../../GOAL.md), and pushes to
`codex/erpx-dioxus-foundation` do not trigger this workflow (the push
trigger names `development` only), so §9 retires CI files at the final gate
only.

### 7.2 Stale setup instructions (15 surfaces, all present)

Query: substring file counts over the same 15 candidate surfaces as the
first inventory (`README.md`, `CONTRIBUTING.md`, `AGENTS.md`, `GOAL.md`,
`docs/development/environment.md`, `docs/start-here.md`,
`docs/find-the-code.md`, `docs/local-seed.md`,
`.devcontainer/foundation/README.md`, `.env.example`, `ops/macos/README.md`,
`ops/macos/staging.md`, `ops/macos/holding-development.md`,
`ops/macos/product-development.md`, `ops/README.md`). All 15 exist at this
HEAD; every hit count is identical to the first inventory.

| Instruction | Files (of 15) | Label |
| --- | ---: | --- |
| `bun install --frozen-lockfile` | 3 | `LIVE-NEXT` |
| `bun run dev` | 4 | `LIVE-NEXT` |
| `bun run build` | 1 | `LIVE-NEXT` |
| `deploy:build` | 4 | `LIVE-NEXT` |
| `bun run typecheck` | 2 | `LIVE-NEXT` |
| `bun run lint` | 3 | `LIVE-NEXT` |
| `Node.js 26.11.1` | 4 | `PARTIAL` (Rust pins supersede the requirement for Rust work; TS lanes still need it) |
| `Bun 1.4.3` | 7 | `PARTIAL` (same) |
| `Next.js 16.4` | 4 | `LIVE-NEXT` |

Judgement, counted rather than inferred (unchanged from the first
inventory): [AGENTS.md](../../../../AGENTS.md) Tooling / Dev & Verify still
instructs the host Bun/Next flow, while [GOAL.md](../../../../GOAL.md)
Dev-Container-first and the Foundation manual supersede that flow
normatively for new work. Both statements stand until the lead rewrites the
AGENTS text at cutover; BUILD must not delete the legacy instruction while
the legacy gateway it describes is still the running path. Dated records
under `ops/macos/` remain immutable evidence, never rewrite targets.

## 8. Ops/deploy surface and the Rust/Dioxus packaging already present

### 8.1 Ops tree census (`git ls-files ops` = 83 tracked files)

| Directory | Files |
| --- | ---: |
| `ops/macos/` | 39 (12 Markdown, 11 Python, 7 shell) |
| `ops/containers/` | 12 |
| `ops/samba/` | 9 |
| `ops/docker/` | 8 |
| `ops/ucs/` | 4 |
| `ops/cloudflare/` | 3 |
| `ops/observability/` | 2 |
| `ops/runbooks/` | 2 |
| `ops/windows/` | 2 |
| `ops/` root (`README.md`, `web-production-evidence.example.json`) | 2 |
| **Total** | **83** (21 Markdown overall) |

A substring scan (`next` + `standalone` + `.next`, case-insensitive) flags
17 of the 39 `ops/macos/` files. One flag is a verified false positive:
`ops/macos/upgrade-launcher-preview.sh` matches only its `--next` CLI flag
meaning “verified newer preview bundle” (for example line 63 usage and
line 666 option parsing); it is not Next.js. The remaining flagged files
need line-level review at retirement time; this document does not convert
substring hits into deletion items.

### 8.2 Deploy/ops items by supersession label

| Surface | Counted state at this HEAD | Label |
| --- | --- | --- |
| Production install path in [ops/macos/README.md](../../../../ops/macos/README.md) (119 lines): `bun install`, `lint`, `typecheck`, `deploy:build` for the standalone Node service on loopback `3101` (installed service still Node 24.20.0; new releases target 26.11.1) | Live production build instruction | `LIVE-NEXT` |
| Same file, “Local preview bundle” sections (headings at lines 101 and 113; second copy is a formatting-stripped duplicate — pre-existing doc defect, still present) | Describes wrapping a prebuilt `erpx-launcher` binary in an unsigned `.app` | `PARTIAL` (Rust content inside the Next production README) |
| [ops/runbooks/nextjs-incident.md](../../../../ops/runbooks/nextjs-incident.md) and [ops/runbooks/nextjs-recovery.md](../../../../ops/runbooks/nextjs-recovery.md) | 2 files; build gates stated in Next/Bun terms | `LIVE-NEXT` |
| [ops/observability/nextjs-alerts.yml](../../../../ops/observability/nextjs-alerts.yml) (24 lines) | 3 `nextjs_*` alert hits; header already notes the Dioxus `erpx_projection_*` replacement direction (1 hit each) | `PARTIAL` |
| `ops/macos/install-staging.py`, `upgrade-front-staging.py`, `install.py` | Heaviest Next/standalone substring counts in `ops/macos/` on the §8.1 scan | `LIVE-NEXT` (staging remains retired/historical; do not re-enable) |
| `ops/macos/package-launcher-preview.sh` | `--build` runs `cargo build -p erpx-launcher --release --no-default-features --features blitz` (lines 579, 588–590), then wraps/verifies the `.app`; without `--build` it wraps a prebuilt binary and never builds | `SUPERSEDED` (macOS launcher packaging already Cargo/`dx`-native) |
| `ops/macos/upgrade-launcher-preview.sh`, `verify-launcher-preview.sh` | Upgrade/verify the Rust launcher `.app` preview bundles; `--next` is a bundle-path flag, not Next.js | `SUPERSEDED` |
| [.devcontainer/foundation/Dockerfile](../../../../.devcontainer/foundation/Dockerfile) + [compose.yaml](../../../../.devcontainer/foundation/compose.yaml) (5 tracked files in the directory) | Rust 1.99.1 + `wasm32-unknown-unknown` target + hash-pinned `dx` 0.8.0-alpha.4 (SHA-256 checked per arch); named Cargo target/registry/git/sccache volumes keyed by `checkout-arch-rust1.99.1`; Node 26.11.1 and Bun 1.4.3 binaries are copied in alongside | Compilation layer `SUPERSEDED`; Node/Bun copies `LIVE-NEXT` until TS lanes retire |
| [ops/docker/erpx-local/Dockerfile](../../../../ops/docker/erpx-local/Dockerfile) | `FROM erpx-foundation-rust1.99.1:local`; asserts Rust/Cargo 1.99.1 and `dx` present; 0 occurrences of `next`/`standalone`. Still asserts Node v26.11.1 / Bun 1.4.3 and sets `ERPX_NODE_BIN`/`ERPX_BUN_BIN` | `SUPERSEDED` base image; Node/Bun asserts `PARTIAL` |
| [ops/containers/verification.Dockerfile](../../../../ops/containers/verification.Dockerfile) | PostgreSQL 18.6 + toolchain layer; 0 occurrences of `next` | Neutral (no Next requirement to remove) |
| Foundation ops contract [operations.md](../contracts/operations.md) | Target-state Rust/Dioxus operations contract; 0 `next` occurrences on recount | `SUPERSEDED` as target contract (not a live install path) |

Deployment shape is otherwise unchanged from the first inventory §4:
standalone Node behind launchd/Docker + a single Cloudflare Tunnel
connector; development gateway `3100` with owned app ports 3200–3299;
staging retired; ports 3000/3001/8080 reserved; PostgreSQL 5433/5435
disabled with data retained. No Vercel or Workers deployment requirement
exists to remove (§5 negative count).

### 8.3 Rust/Dioxus packaging inventory (the supersession evidence)

| Artifact | Counted state | Role already performed |
| --- | --- | --- |
| Root Cargo workspace ([Cargo.toml](../../../../Cargo.toml), 129 lines) | 73 members: 41 `modules/*/server`, 24 `products/*/ui` (+ `ui-dioxus`), 7 `platform/*`, 1 `apps/launcher`; `edition 2024`, `rust-version 1.99.1`, single `dioxus = "=0.8.0-alpha.4"` workspace pin | Server + product-UI compilation target replacing `next build` per crate |
| Tracked `Cargo.toml` files | 75 = 73 member manifests + root + `fixtures/external-product/Cargo.toml` | — |
| Tracked `Dioxus.toml` files | 1: `apps/launcher/Dioxus.toml` (`[web.app]` title only) | App-level Dioxus web configuration exists for the launcher shell only |
| `apps/launcher` Cargo manifest | 20 `erpx-*` dependencies (`platform/client`, `platform/ui`, 18 product UIs); features `blitz` (default, `dioxus/native`) and `web` (`dioxus/web`) | One Dioxus shell already composes the product UIs for native and web |
| Product UI Rust members | 24 (15 under `products/*/ui`, 9 under `products/*/ui-dioxus`: people, supply, learn, recruit, service, apps, admin, portal, legal-portal) | Product screens exist as Cargo crates beside 12 legacy `products/*/ui/package.json` manifests |
| Container verification | `cargo metadata` = 73 packages / 73 workspace members in-container (§1); `dx 0.8.0-alpha.4`, `cargo/rustc 1.99.1` observed | Workspace resolves as one lockfile-backed unit |
| Native release binaries inside Next chain | `erpx-server` (composition, `private-development-api`) and `erpx-operator-readiness` built with Cargo during workspace/single-app releases (§4.2, §6) | Production-adjacent native artifacts already ship from Cargo |
| macOS preview packaging | `package-launcher-preview.sh --build` (Cargo `erpx-launcher` blitz build → `.app` wrapping/verification) | macOS bundle packaging needs no Next step |

Gap stated plainly: supersession is complete at the crate, toolchain and
launcher-shell level, and partial inside two release scripts and one CI
job. It is not complete at the per-product bundle level — only 1 tracked
`Dioxus.toml` exists (the launcher), so standalone per-product Dioxus
packaging (the BUILD exit check in §9) still has to be produced per family
as replacements prove out. No `SUPERSEDED` label above should be read as
“the corresponding Next app may be deleted”; it means only that the Rust
build/packaging role exists, so BUILD deletion needs no new packaging
invention once the family gate (§2) passes.

## 9. Retirement order (superseded-first)

Precondition for steps 2–9, per app/family: a tested Dioxus/Rust replacement
(standalone + Shell, allowed/denied roles, data round-trip). At this HEAD
that count is 0 of 1681 cases (§2), so today only steps 0–1 are executable.

0. **Freeze and re-verify counts.** No new `next.config` keys, apps, bundler
   switches or standalone-only behaviour. Re-run the §10 queries on the
   clean candidate; counts must not exceed this document’s (383 scripts,
   22 configs, 83 ops files, 190-line workflow).
1. **No-regret deletions (already `SUPERSEDED`, no family proof needed).**
   Nothing in this step deletes a live Next path. It records only that the
   foundation `dx`/Cargo layer, `ops/docker/erpx-local` base, launcher
   preview packaging and the `native-worker` Cargo slice require no BUILD
   replacement work — their Node/Bun runners are removed later at step 8.
2. **Retire per-app isolated builds app-by-app** as each family proves its
   replacement: the app’s 4 script entries (§4.3), its tracked config sets
   (§5) and its bundler row, then its handling in
   `scripts/local/isolated-app-build.ts`. Exit check per app: 0 references
   to the app id in the `scripts/local/` build chain.
3. **Retire the workspace release builder** (finishing its `PARTIAL` native
   slice first): `prepare-workspace-release.ts`,
   `workspace-release-manifest.ts`, `workspace-release-gateway.ts`,
   `workspace-release-jobs.ts`, `app-artifact-cache.ts`,
   `standalone-links.ts` and the `release:prepare` script.
4. **Retire the single-app release builder**: `build-release.ts`,
   `copy-release-artifact.ts`, `deploy:build` / `preview` / `start`
   (killing `node .next/standalone/server.js`) and the generated
   `entry.mjs` wrappers. The installed `3101` service keeps its last
   reviewed standalone release until a reviewed Dioxus/macOS release
   replaces it; BUILD deletes source, not the installed service.
5. **Retire root build plumbing**: `build` / `build:affected` (`scoped.ts`
   Turbo mode), `cache:*`, `prepare-next-development.ts`,
   `contributor-webpack-cache.ts`, `app-artifact-smoke.ts`,
   `ui-module-build-proof.ts`, and the `dev` gateway’s Next preparation.
   Exit check: `next/dist/bin/next` over tracked `scripts/` returns 0 files
   (11 at this HEAD).
6. **Retire configuration files**: 22 `next.config` files, root `turbo.json`
   build task, `eslint-config-next` extension, per-app `tsconfig` Next
   plugin sets, and the `next` root override. Exit check: `git ls-files`
   returns 0 `next.config.*` files (22 at this HEAD).
7. **Retire CI build requirements at the final gate only**: rename/replace
   `.github/workflows/nextjs.yml` (190 lines) and slim
   `.github/actions/test-runtime/action.yml` (88 lines) once no
   `test:ci` / `release:acceptance` TypeScript lane remains. The
   `native-worker` job’s Cargo steps carry over; only its Bun/Node setup
   retires here.
8. **Retire container Node/Bun layers last among build inputs**: remove the
   Node/Bun copies and asserts from the foundation and `erpx-local`
   Dockerfiles only when `ERPX_NODE_BIN` over tracked roots returns 0
   (47 files at this HEAD) and the 17 `react-server` scripts (§4.1) have
   Rust replacements.
9. **Rewrite live ops/setup docs; preserve dated evidence.** Update
   `ops/macos/README.md` build/install steps (keeping its already-Rust
   preview-bundle content), the two `nextjs-*` runbooks,
   `nextjs-alerts.yml`, `AGENTS.md` Tooling/Dev & Verify and
   `CONTRIBUTING.md` setup to describe the shipped Rust/Dioxus build. Fix
   the duplicated preview-bundle heading (§8.2) in the same edit. Leave
   dated acceptance/incident records untouched. Exit check: §7.2 queries
   return 0 live-instruction hits (dated-evidence hits excluded by path).
10. **VERIFY (separate task `P05-EXIT-NEXT-VERIFY`, final gate):** clean Web
    and macOS builds + installation from a tree with 0 counts in steps 5–6
    exit checks, on the exact final candidate SHA. BUILD completion alone
    never claims this.

## 10. Method, limits and re-run command

- Manifest/script counts: Python `json` load of the root manifest and the
  120 workspace manifests named by the root `workspaces` globs; script
  totals are sums of `len(scripts)` (383). Bundler counts: direct read of
  `scripts/local/workspace-settings.json` (`turbopack` 20, `webpack` 1).
- Cargo counts: member list parsed from root [Cargo.toml](../../../../Cargo.toml)
  (73) and independently corroborated in-container by
  `cargo metadata --no-deps` (73 packages, 73 workspace members) under the
  §1 Compose invocation. No Cargo command ran on the host.
- Text counts: substring occurrence/file counts over the tracked roots
  stated per section. Substring hits were not treated as behavioural proof;
  the one verified false positive (`--next` bundle flag, §8.1) is called
  out rather than silently excluded from the raw count.
- The working tree was dirty with other lanes’ work during counting. No
  dirty file was edited; the only file written by this lane is this
  document. Every count must be re-run on the clean candidate before the
  §9 deletions.
- No Next build, release build or test suite was executed (evidence lane;
  broad verification deferred to the final gate per
  [GOAL.md](../../../../GOAL.md)). Whether each counted builder still
  succeeds today is unverified here and belongs to per-family replacement
  proof plus the final gate.

Re-run on the clean candidate (from the Foundation container):

```sh
git rev-parse HEAD
python3 -c "import json; p=json.load(open('package.json')); print(len(p['scripts']))"
git ls-files ops | wc -l; git ls-files .github | wc -l
git ls-files | grep -c 'next\.config\.'
wc -l .github/workflows/nextjs.yml .github/actions/test-runtime/action.yml
export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1
cargo metadata --no-deps --format-version 1 >/dev/null && echo cargo-metadata-ok
```

Expected at an unchanged tree: root scripts 105, `next.config.*` 22,
`ops/` 83, `.github/` 10, workflow 190 lines, action 88 lines, and
`cargo metadata` succeeding with 73 workspace members.
