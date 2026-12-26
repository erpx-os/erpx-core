# P05-EXIT-NEXT-BUILD evidence: Next.js build, deployment and setup inventory

Lane: `P05-EXIT-NEXT-BUILD` (inventory only; no code changed, nothing retired).
Queue task `P05-EXIT-NEXT-BUILD` — “Remove Next.js build and deployment
requirements and stale setup instructions” — is `planned` in
[queue.json](../queue.json). This document counts what that task must remove
and orders the removal. It does not remove it.

Checkout HEAD for every count: `6777bc0fd500ca4a67e1f903b378ca71992503be`
(`git rev-parse HEAD`, branch `codex/erpx-dioxus-foundation`). The queue
baseline recorded in [queue.json](../queue.json) is the older
`d1f9fee6ee1be2b888a6421271c0c0aa555f23da`; the gap is noted where it matters
and no count below is silently rebased. The working tree held unrelated
modifications from other lanes while counting, so every table states its
query and must be re-run at retirement time against the then-current tree.

Companion registers (not re-counted here): [p05-exit-next.md](p05-exit-next.md)
§3 counts the `next`/`react` declarations (71 / 69 files) and the route cases
(1513 route + 168 background = 1681, 0 verified, 0 signed off);
[p05-exit-runtime-evidence.md](p05-exit-runtime-evidence.md) counts the same
1513 routes by app and family. This BUILD inventory covers only the build,
release, deployment and setup-instruction surface those routes still need in
order to compile, package and run.

## 1. Package scripts

Query: every `package.json` matched by the root `workspaces` globs in
[package.json](../../../../package.json) (`apps/*`, `modules/*/ui`,
`modules/*/server`, `modules/identity-access/iam-ui`, `products/*/ui`,
`platform/ui`, `platform/workplace`, `platform/front`, `platform/contracts`,
`platform/native-sdk`, `platform/catalogue`, `platform/shared/ui`,
`platform/shared/server`, `platform/runtime/ui`, `platform/runtime/server`),
plus the root manifest. Result: 120 workspace manifests + 1 root = 121 files,
the same 121 searched in [p05-exit-next.md](p05-exit-next.md) §3.1.

| Scope | `scripts` entries | Notes |
| --- | ---: | --- |
| Root [package.json](../../../../package.json) | 105 | Classified in §1.1 |
| Workspace manifests (120 files) | 278 | `typecheck` 118 + `lint` 118 + `dev` 21 + `build` 21; no other keys |
| **Total** | **383** | 278 + 105 |

Two workspace manifests declare no scripts at all:
`modules/field-service/server/package.json` and
`platform/native-sdk/package.json`. Every other manifest (118 of 120)
declares both `typecheck` and `lint`.

### 1.1 Root scripts by build/deployment relevance

| Class | Count | Scripts |
| --- | ---: | --- |
| Build / release / cache (12) | 12 | `build`, `build:affected`, `start`, `preview`, `deploy:build`, `deploy:provision`, `deploy:doctor`, `deploy:bootstrap-admin`, `release:prepare`, `release:acceptance`, `cache:report`, `cache:prune` |
| Development gateway (2) | 2 | `dev` (host gateway on 3100 via `scripts/local/dev.ts`), `dev:jobs` |
| Seed/test scripts carrying `--conditions=react-server` (17) | 17 | `seed:local`, the 3 `seed:organization:*`, the 3 `seed:staff-defaults:*`, `test:business:local`, `seed:hospitality:local`, `seed:hospitality:acme:local`, `seed:roster:local`, `seed:retirement:local`, the 3 `seed:pos:*`, `test:pms:stripe:sandbox`, `test:pos:stripe:sandbox` |
| All other root scripts | 74 | Test runners, docs/contract generators, UI checks, Rust wrappers (`rust:check`, `rust:test`, `rust:fmt`, `rust:clippy`) and miscellany; 105 − 12 − 2 − 17 = 74 |

Direct build-chain wording: exactly 5 root script values name the Next build
path (`build` and `build:affected` → `scripts/testing/scoped.ts build`;
`start` → `node .next/standalone/server.js`; `deploy:build` →
`scripts/local/build-release.ts`; `release:prepare` →
`scripts/local/prepare-workspace-release.ts`). The other 7 build/release
scripts reach the chain indirectly (`preview` → `deploy:build`;
`release:acceptance` → `scripts/testing/release-acceptance.ts`;
`cache:*` → `scripts/local/build-cache.ts`).

### 1.2 Per-app scripts (21 × 4 = 84 entries)

All 21 `apps/*/package.json` files declare the same four scripts (launcher
keeps the stable `apps` identity, package name `@erpx/app-apps`):

| Script | Count | Value pattern |
| --- | ---: | --- |
| `dev` | 21 | `bun run --cwd ../.. dev -- --app=<id>` (root gateway prewarm; `app-task.ts` rejects direct `next dev` outside the supervisor) |
| `build` | 21 | `bun ../../scripts/local/app-task.ts build --app=<id>` → isolated build (§3) |
| `typecheck` | 21 of the 118 | `bun ../../scripts/testing/app-typecheck.ts --app=<id>` |
| `lint` | 21 of the 118 | `bun ../../scripts/testing/scoped-lint.ts --app=<id>` |

Retirement consequence: deleting an app deletes its 4 script entries, its
`next`/`react`/`react-dom` declarations (§2) and its 5 config files (§2.1)
together. The 21 `build` entries are the only per-app path into `next build`;
there is no per-app `next build` literal in any manifest.

## 2. Build configuration and toolchain requirements

| Requirement | Count | Detail |
| --- | ---: | --- |
| `next.config` files | 22 | 1 root [next.config.ts](../../../../next.config.ts) (111 lines) + 21 `apps/*/next.config.mjs` (2 lines each, delegating to `scripts/local/app-next-config.ts`) |
| Per-app config files | 21 × 4 sets | `next.config.mjs`, `tsconfig.json` (Next plugin, `.next/types` includes), `next-env.d.ts`, `postcss.config.mjs` (re-export), plus `turbo.json` (extends `//`) — 21 files in each set |
| Root build configs | 8 files | `next.config.ts`, `next-env.d.ts` (generated; imports `.next/dev/types/*`), `tsconfig.json`, `tsconfig.base.json` (`jsx: react-jsx`), `turbo.json` (29 lines), `eslint.config.mjs` (32 lines), `postcss.config.mjs`, `components.json` (shadcn, `rsc: true`) |
| `next` declarations | 71 files | Root `16.4.6` (sole skew) + 70 × `16.4.3`; see [p05-exit-next.md](p05-exit-next.md) §3.1 |
| `react` / `react-dom` declarations | 69 / 25 files | All `19.3.1`; all 21 apps declare the full `next`+`react`+`react-dom` trio |
| Root `engines` / `packageManager` | 2 pins | `node 26.11.1`, `bun 1.4.3`, `packageManager bun@1.4.3` |
| Root `overrides` | 4 entries | `esbuild 0.28.2`, `next 16.4.6`, `undici 7.30.1`, `zod 4.6.7` (the `next` override retires with the runtime) |
| Build-only devDependencies (root) | 4 counted | `turbo 2.11.10`, `eslint-config-next 16.4.3`, `@tailwindcss/postcss 4.3.3` (+ `tailwindcss 4.3.3`), `wrangler 4.152.0` + `@cloudflare/vitest-plugin 1.4.7` (historical E2E only, §4.3) |

Root [next.config.ts](../../../../next.config.ts) requirements that BUILD
must retire or replace: `output: "standalone"`, `distDir` from
`ERPX_BUILD_DIR` (default `.next`), `deploymentId` from
`NEXT_DEPLOYMENT_ID`, Turbopack `root` + `outputFileTracingRoot` (workspace
root, or the isolated browser-variant root), `devIndicators: false`,
experimental `agentUpgrade`, `authInterrupts`, `webpackMemoryOptimizations`
and `proxyClientMaxBodySize` (11 MiB), webpack `contributorWebpackCachePlugin`
in dev and `ERPX_RELEASE_NO_WEBPACK_CACHE` opt-out in release,
`skipProxyUrlNormalize`, the retired-Console `skipTrailingSlashRedirect`
guard, conditional `allowedDevOrigins`, and the development
`/_next/static/*` cache headers. Per-app
`scripts/local/app-next-config.ts` (25 lines) adds `assetPrefix`
`/__erpx/<id>` and image path `/__erpx/<id>/_next/image` under Holding
routing, per-app `deploymentId` (`development-<id>` default) and per-app
`tsconfig.json`.

Bundler selection ([workspace-settings.json](../../../../scripts/local/workspace-settings.json)):
21 active apps; `bundlers` assigns `turbopack` to 20 apps and `webpack` to
1 (`pos`, retained after its Turbopack trial failed refresh);
`defaultBundler` is `webpack`. Turbo ([turbo.json](../../../../turbo.json))
declares `build` outputs `.next/**` (excluding `.next/dev/**` and
`.next/cache/**`), `typecheck` output `.cache/typecheck.tsbuildinfo`, a
persistent uncached `dev` task, `cacheDir .turbo/cache` and `globalEnv`
`ERPX_NODE_BIN` / `ERPX_BUN_BIN`. ESLint
([eslint.config.mjs](../../../../eslint.config.mjs)) extends
`eslint-config-next/core-web-vitals` and `eslint-config-next/typescript` and
ignores `**/.next/**`, `apps/*/next-env.d.ts`, `.open-next/**` and
`.wrangler/**`.

### 2.1 Container toolchain layers

| Layer | Node/Bun requirement |
| --- | --- |
| [.devcontainer/foundation/Dockerfile](../../../../.devcontainer/foundation/Dockerfile) | Copies pinned `node:26.11.1` and `oven/bun:1.4.3` binaries into the Rust 1.99.1 + Dioxus CLI workspace; asserts `node v26.11.1` / `bun 1.4.3` |
| [.devcontainer/Dockerfile](../../../../.devcontainer/Dockerfile) (root/demo) | Header states “TypeScript services/jobs remain active”; same Node/Bun pins plus libvips provisioning via Bun |
| [ops/docker/erpx-local/Dockerfile](../../../../ops/docker/erpx-local/Dockerfile) | Builds on the foundation image; asserts Node 26.11.1 / Bun 1.4.3 / Rust 1.99.1 and sets `ERPX_NODE_BIN` / `ERPX_BUN_BIN` |

`ERPX_NODE_BIN` appears in 47 files (58 lines) and `ERPX_BUN_BIN` in 16 files
(18 lines) across `scripts/`, `ops/`, `.github/` and `.devcontainer/` (ripgrep
`-l` / `-c` at HEAD). Both layers keep Node/Bun until the last TypeScript
test/build lane retires (§7, step 8); removing them earlier breaks
`scripts/testing/` and the seed scripts in §1.1.

## 3. Build and release chain

Query: `rg -l` over `scripts/`, `ops/`, `.github/` at HEAD. The literal
`next/dist/bin/next` appears in 11 files; `node_modules/next` in 16 files.
No file contains the literal `next build` — every build spawns the Next
binary argv. `buildIsolatedApp` is referenced by 5 files;
`scripts/local/isolated-app-build.ts` by 6 files.

| Chain file | Lines | Role in the Next build/release path |
| --- | ---: | --- |
| `scripts/local/app-task.ts` | 31 | `pinnedNode()` (Node 26.11.1 gate) + `appTaskArguments()` (`next dev|build <dir> --<bundler>`); `build` mode delegates to the isolated builder |
| `scripts/local/isolated-app-build.ts` | 140 | Per-app isolated build: snapshot copy, `next build` (≤2 attempts), standalone artifact (`standalone/<app>/server.js` required), `entry.mjs` wrapper, `erpx-app-artifact/v2` receipt with per-file hashes |
| `scripts/local/app-next-config.ts` | 25 | Per-app `NextConfig` factory (§2) |
| `scripts/local/build-release.ts` | 130 | Single-app release behind `deploy:build`: frozen copy → `next build --webpack` → `.next/standalone` + `entry.mjs` + bundled tools (Bun, `react-server` condition, `next/navigation` redirect plugin) |
| `scripts/local/prepare-workspace-release.ts` | 133 | Workspace release behind `release:prepare`: frozen snapshot, per-app isolated builds for all selected apps, gateway/jobs (or stage + native `erpx-server`) tool bundles, `release.json` manifest |
| `scripts/local/standalone-links.ts` | 61 | Relocates standalone symlinks/aliases after tracing |
| `scripts/local/app-artifact-cache.ts` | 31 | Verifies `erpx-app-artifact/v2` receipts before cache reuse |
| `scripts/local/copy-release-artifact.ts` | 7 | Copies a built release artifact (browser-simulation caller) |
| `scripts/local/workspace-release-manifest.ts` | 86 | `erpx-workspace-release/v2` / `erpx-oasis-demo-release/v1` manifest + verification |
| `scripts/local/workspace-release-gateway.ts` / `workspace-release-jobs.ts` | 12 each | Bundled gateway/jobs entries for the workspace release |
| `scripts/local/build-cache.ts` | 147 | `cache:report` / `cache:prune` over per-app `.next` and `.build` output |
| `scripts/local/prepare-next-development.ts` | 154 | Prepares Next development trees (gateway `dev` path) |
| `scripts/local/contributor-webpack-cache.ts` | 14 | Webpack cache plugin wired in [next.config.ts](../../../../next.config.ts) |
| `scripts/testing/scoped.ts` (build mode) | 157-line file | `bun run build` / `build:affected`: `turbo run build --filter=@erpx/app-<id> … --concurrency=1` |
| `scripts/testing/app-artifact-smoke.ts` | 73 | Smoke-checks built app artifacts |
| `scripts/testing/ui-module-build-proof.ts` | 24 | UI-module build proof via the isolated builder |
| `scripts/testing/workspace-tasks.ts` | 33 | Workspace task catalogue incl. build inputs |

Build environment variables counted (`rg -l` / lines over `scripts/`, `ops/`,
`.github/`, `.devcontainer/`): `ERPX_BUILD_DIR` 8 files / 8 lines;
`NEXT_DEPLOYMENT_ID` 7 files / 11 lines; `ERPX_RELEASE_NO_WEBPACK_CACHE`
2 files / 2 lines; `NEXT_PUBLIC_*` 11 files / 13 lines;
`NEXT_TELEMETRY_DISABLED` 6 files / 6 lines. The isolated builder also
allowlists compiler-trust keys and forces `NODE_ENV=production`,
`NODE_OPTIONS=--max-old-space-size=8192` and `ERPX_RELEASE_NO_WEBPACK_CACHE=1`
for every app build; [build-release.ts](../../../../scripts/local/build-release.ts)
does the same for the single-app release and additionally builds the native
`erpx-operator-readiness` binary with Cargo.

Deployment entrypoints generated by the chain (both builders emit the same
shape): a loopback `entry.mjs` that spawns the standalone `server.js` on an
ephemeral internal port, proxies everything except `/api/ready` to it, and
proxies `/api/ready` to the native readiness authority (preset
`ERPX_OPERATOR_READINESS_ORIGIN`, else a spawned
`tools/erpx-operator-readiness`). The isolated variant additionally requires
an owned port in 3200–3299 (`EXPLICIT_OWNED_APP_PORT_REQUIRED`).

## 4. Deployment requirements

### 4.1 Runtime shape and ports

| Surface | Requirement at HEAD |
| --- | --- |
| Production artifact | Standalone Node server (`server.js` + `.next/static`) under `/Library/Application Support/ERPX`, loopback `3101`, launchd labels `com.erpx.web` / `com.erpx.jobs` ([ops/macos/README.md](../../../../ops/macos/README.md)) |
| Installed runtime skew | Private production still runs Node 24.20.0; new standalone releases target Node 26.11.1 ([ops/README.md](../../../../ops/README.md), [ops/macos/README.md](../../../../ops/macos/README.md)) — BUILD retirement must not strand the installed service |
| Development | Host gateway `3100` (`scripts/local/dev.ts` → bundled `gateway.mjs`), owned app processes 3200–3299, private API `3197`; Holding hosts + central Account are the public entry |
| Staging | Retired 2026-12-17: former `3103` service disabled, hostnames return generic 404; [ops/macos/staging.md](../../../../ops/macos/staging.md) procedures are historical only and must not be re-enabled |
| Edge | Single `erpx-local` Cloudflare Tunnel connector (Docker on `colima-erpx-foundation`); host `com.erpx.tunnel` disabled; remote DNS deletion unverified ([ops/cloudflare/erpx-local/README.md](../../../../ops/cloudflare/erpx-local/README.md)) |
| Reserved / retired | Ports 3000, 3001, 8080 reserved; PostgreSQL clusters 5433/5435 disabled (data retained) |

### 4.2 Ops tree census

Query: `git ls-files ops` at HEAD = 83 tracked files: `macos` 39,
`containers` 12, `samba` 9, `docker` 8, `ucs` 4, `cloudflare` 3,
`observability` 2, `runbooks` 2, `windows` 2, plus `README.md` and
`web-production-evidence.example.json`. Markdown files: 21 of 83.

Deployment-command references (`rg -l` over `ops/` at HEAD): `3100` in
20 files, `3101` in 17, `3103` in 13, `3200` in 4, `bun run dev` in 2
(`holding-development.md`, `product-development.md`), `deploy:build` in 2
(`ops/macos/README.md` build step 1, `ops/macos/staging.md`),
`bun install --frozen-lockfile` in 1 (`ops/macos/README.md`), `standalone`
in 6 files, `turbo` in 1 file (`ops/containers/field-files-native.Dockerfile`),
and `next.config` / `wrangler` / `open-next` / `.next/standalone` in 0 files.
The four compose files checked
(`ops/docker/erpx-local/compose.yaml` 177 lines,
`ops/docker/erpx-operator/compose.yaml` 174 lines,
`ops/containers/development-services.compose.yaml` 42 lines,
`ops/cloudflare/erpx-local/compose.yaml` 78 lines) contain no `standalone`
or `next` reference; only the 3100 gateway hostname set appears.

Named deployment runbooks/alerts that retire with the standalone runtime:
[ops/runbooks/nextjs-incident.md](../../../../ops/runbooks/nextjs-incident.md)
(11 lines; build gates stated as “Bun lint, TypeScript, native PostgreSQL
integration and the isolated standalone release build”),
[ops/runbooks/nextjs-recovery.md](../../../../ops/runbooks/nextjs-recovery.md)
(17 lines; defers to `ops/macos/README.md`), and
[ops/observability/nextjs-alerts.yml](../../../../ops/observability/nextjs-alerts.yml)
(24 lines, 4 alerts on `nextjs_*` metrics; header already notes the Dioxus
`erpx_projection_*` replacement direction).

### 4.3 Negative counts (no such deployment requirement)

`git ls-files` contains 0 files matching `wrangler`, `open-next` or `vercel`
in the path, and no `vercel.json` exists. [ops/macos/README.md](../../../../ops/macos/README.md)
states the remaining Wrangler/D1 fixtures serve a historical E2E adapter
“not deployment commands” and that removed Workers/OpenNext tooling is
recoverable via [README.md](../../../../README.md) recovery references.
Deployment is therefore standalone Node behind launchd/Docker + Tunnel
only; BUILD removes no Vercel or Workers requirement because none is active.
The root `wrangler` devDependency (§2) is the only residue and retires with
the test tooling, not with a deployment cutover.

## 5. CI workflows

Query: `git ls-files .github` at HEAD = 10 tracked files, of which workflow
YAML is 1 workflow + 1 composite action (the remaining 8 are
`CODEOWNERS`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `PULL_REQUEST_TEMPLATE.md`,
`copilot-instructions.md` and 3 issue templates).

| File | Size | Build/deployment content |
| --- | --- | --- |
| [.github/workflows/nextjs.yml](../../../../.github/workflows/nextjs.yml) | 190 lines, 3 jobs (`native-worker`, `verification`, `acceptance`) | Triggers: `push` to `development` only, `pull_request`, `merge_group`, manual `workflow_dispatch` acceptance. Contains 0 occurrences of `next build`. Pins Node 26.11.1 (`setup-node`) + Bun 1.4.3 (`setup-bun`) in `native-worker`; delegates affected verification to `bun run test:ci --base/--head` and acceptance to `bun run release:acceptance --candidate` |
| [.github/actions/test-runtime/action.yml](../../../../.github/actions/test-runtime/action.yml) | 88 lines, composite | `setup-node 26.11.1` + `setup-bun 1.4.3`, `bun install --frozen-lockfile`, disposable PostgreSQL admin, ClamAV/HEIF/Poppler tools, libvips provisioning, optional Chromium install |

Findings that bound the BUILD task:

- There is no dedicated Next build job in CI. Next compilation reaches CI
  only indirectly through `test:ci` (`scripts/testing/scoped.ts`, Turbo
  `build` mode, §3) and `release:acceptance`. Retiring the build chain
  therefore changes CI behaviour through those two script entrypoints, not
  through a workflow-local build step.
- The push trigger names only `development`. Pushes to
  `codex/erpx-dioxus-foundation` do not trigger this workflow, and
  [GOAL.md](../../../../GOAL.md) defers hosted CI to the final gate with
  `[skip ci]` milestone pushes until the fresh unmarked candidate. BUILD
  retirement of CI files is consequently a final-gate edit (§7, step 7),
  never an interim one.
- Both files pin the Node/Bun pair. Removing either pin before the
  TypeScript test lanes retire breaks `bun install --frozen-lockfile` and
  every `scoped.ts` / seed invocation that asserts Bun 1.4.3 / Node 26.11.1.

## 6. Stale setup instructions

Query: 15 candidate surfaces searched with `rg -l` at HEAD for each setup
command. File sizes: [README.md](../../../../README.md) 329 lines,
[CONTRIBUTING.md](../../../../CONTRIBUTING.md) 96, [AGENTS.md](../../../../AGENTS.md) 156,
[GOAL.md](../../../../GOAL.md) 115, [docs/development/environment.md](../../../../docs/development/environment.md) 172,
[docs/start-here.md](../../../../docs/start-here.md) 37,
[docs/find-the-code.md](../../../../docs/find-the-code.md) 27,
[docs/local-seed.md](../../../../docs/local-seed.md) 88,
[.devcontainer/foundation/README.md](../../../../.devcontainer/foundation/README.md) 255,
[.env.example](../../../../.env.example) 559, [ops/macos/README.md](../../../../ops/macos/README.md) 119,
[ops/macos/staging.md](../../../../ops/macos/staging.md) 124,
[ops/macos/holding-development.md](../../../../ops/macos/holding-development.md) 45,
[ops/macos/product-development.md](../../../../ops/macos/product-development.md) 157,
[ops/README.md](../../../../ops/README.md) 10.

| Instruction | Files (of 15) | Where |
| --- | ---: | --- |
| `bun install --frozen-lockfile` | 3 | `AGENTS.md`, `CONTRIBUTING.md`, `ops/macos/README.md` |
| `bun run dev` | 4 | `AGENTS.md`, `docs/local-seed.md`, `ops/macos/holding-development.md`, `ops/macos/product-development.md` |
| `bun run build` | 1 | `AGENTS.md` only |
| `deploy:build` | 4 | `AGENTS.md`, `docs/local-seed.md`, `ops/macos/README.md`, `ops/macos/staging.md` |
| `bun run typecheck` | 2 | `AGENTS.md`, `ops/macos/README.md` |
| `bun run lint` | 3 | `AGENTS.md`, `docs/local-seed.md`, `ops/macos/README.md` |
| `Node.js 26.11.1` | 4 | `.devcontainer/foundation/README.md`, `AGENTS.md`, `CONTRIBUTING.md`, `ops/README.md` |
| `Bun 1.4.3` | 7 | `.devcontainer/foundation/README.md`, `AGENTS.md`, `CONTRIBUTING.md`, `docs/local-seed.md`, `ops/README.md`, `ops/macos/README.md`, `ops/macos/product-development.md` |
| `Next.js 16.4` | 4 | `AGENTS.md`, `ops/README.md`, `ops/macos/README.md`, `ops/macos/holding-development.md` |

Staleness judgement, counted rather than inferred:

- [AGENTS.md](../../../../AGENTS.md) Tooling + Dev & Verify (lines 55–77)
  instruct host `bun run dev` on `http://localhost:3100`, `bun run
  deploy:build`, `bun install --frozen-lockfile` and `cache:prune` of `.next`
  directories. [GOAL.md](../../../../GOAL.md) (Dev Container first, final-CI
  deferral) and the Foundation manual supersede the host flow for new work;
  the AGENTS text remains correct only for the legacy gateway it describes.
  Both statements are kept here; the lead decides the rewrite wording.
- [README.md](../../../../README.md) Quick start is already
  container-first and states the host gateway `3100` / private API `3197`
  “remain authoritative until a verified cutover”. It needs no BUILD edit
  until that cutover exists; deleting its gateway sentence earlier would
  claim a cutover that has not happened.
- [ops/macos/README.md](../../../../ops/macos/README.md) “Build and initial
  install” step 1 (`bun install`, `lint`, `typecheck`, `deploy:build`) is
  the live production build instruction for the installed `3101` service
  and must survive until a reviewed Dioxus release replaces it. Its
  duplicated trailing “Local preview bundle” section (launcher `.app`
  wrapping, already Dioxus/`dx`-based) is a pre-existing doc defect, not a
  Next build requirement.
- Dated records ([ops/macos/acceptance-2026-09-09.md](../../../../ops/macos/acceptance-2026-09-09.md),
  [ops/macos/incident-2026-09-09-public-origin.md](../../../../ops/macos/incident-2026-09-09-public-origin.md),
  the historical half of [ops/macos/staging.md](../../../../ops/macos/staging.md))
  are immutable evidence per [AGENTS.md](../../../../AGENTS.md). BUILD lists
  them as preserved, never as rewrite targets.

## 7. Retirement order

Precondition for every step: the affected app’s cases carry a tested
Dioxus/Rust replacement (standalone + Shell, allowed/denied roles, data
round-trip) per [p05-exit-next.md](p05-exit-next.md) §4 and
[GOAL.md](../../../../GOAL.md) “Next.js exit”. At HEAD that count is 0 of
1681 cases, `P05-EXIT-NEXT-RUNTIME` / `DEPS` / `BUILD` / `VERIFY` are all
`planned`, and all 18 families still show `-02` standalone use not started
in the queue. BUILD therefore starts only as replacements prove out; the
steps below are ordered so each deletion leaves a runnable tree.

1. **Freeze new Next build requirements.** No new `next.config` keys, apps,
   bundler switches or standalone-only behaviour. Re-run §§1–5 queries;
   counts must not grow. (`pos` keeps Webpack until its own replacement
   proves Turbopack-equivalent refresh; the other 20 keep Turbopack.)
2. **Retire per-app isolated builds app-by-app** as each family proves its
   replacement: delete that app’s `build`/`dev` script entries (§1.2), its
   5 config files (§2) and its workspace-settings bundler row, then remove
   its `.build` artifact handling from
   `scripts/local/isolated-app-build.ts`. Exit check per app: `rg` finds
   0 references to the app id in `scripts/local/` build chain files.
3. **Retire the workspace release builder** once every selected app has
   retired step 2: remove `prepare-workspace-release.ts`,
   `workspace-release-manifest.ts`, `workspace-release-gateway.ts`,
   `workspace-release-jobs.ts`, `app-artifact-cache.ts` and
   `standalone-links.ts` (335 lines combined as counted in §3), and the
   `release:prepare` root script. Gateway/jobs release roles must already
   run from Rust artifacts by then.
4. **Retire the single-app release builder**: remove `build-release.ts`,
   `copy-release-artifact.ts`, the `deploy:build` / `preview` / `start`
   root scripts (`start` → `node .next/standalone/server.js` dies here),
   and the generated `entry.mjs` standalone wrappers. The installed `3101`
   service keeps running its last reviewed standalone release until the
   reviewed Dioxus/macOS release replaces it; BUILD deletes source, not
   the installed service.
5. **Retire root build plumbing**: `build` / `build:affected`
   (`scoped.ts` Turbo mode), `cache:report` / `cache:prune`
   (`build-cache.ts`), `prepare-next-development.ts`,
   `contributor-webpack-cache.ts`, `app-artifact-smoke.ts`,
   `ui-module-build-proof.ts` build-proof paths, and the
   `dev` gateway’s Next preparation once the Dioxus dev path serves
   `3100` (or its replacement port). Exit check: `rg 'next/dist/bin/next'`
   over `scripts/` returns 0 files (11 at HEAD).
6. **Retire configuration files**: 22 `next.config` files (§2), root
   `turbo.json` build task, `eslint-config-next` extension, per-app
   `tsconfig` Next plugin + `next-env.d.ts` sets, `postcss.config.mjs`
   Next/Tailwind-postcss wiring if no non-Next consumer remains, and the
   `next` root override. Exit check: `git ls-files` returns 0
   `next.config.*` files (22 at HEAD).
7. **Retire CI build requirements at the final gate only**
   ([GOAL.md](../../../../GOAL.md) final-CI policy): rename/replace
   `.github/workflows/nextjs.yml` (190 lines) and slim
   `.github/actions/test-runtime/action.yml` (88 lines) once no
   `test:ci` / `release:acceptance` TypeScript lane remains. Until the
   fresh unmarked candidate, CI files stay byte-identical so deferred runs
   remain comparable.
8. **Retire container Node/Bun layers last among build inputs**: remove
   the Node/Bun binary copies and version asserts from the three
   Dockerfiles in §2.1 only when `rg ERPX_NODE_BIN` over `scripts/` returns
   0 (47 files at HEAD) and the 17 `react-server` seed/test scripts (§1.1)
   have Rust replacements. Removing them earlier breaks every remaining
   TypeScript check.
9. **Rewrite live ops/setup docs; preserve dated evidence.** Update
   `ops/macos/README.md` build/install/upgrade steps, `ops/README.md`
   toolchain line, the two `nextjs-*` runbooks, `nextjs-alerts.yml`,
   `AGENTS.md` Tooling/Dev & Verify host commands, and
   `CONTRIBUTING.md` pinned-version setup to describe the shipped
   Rust/Dioxus build. Leave dated acceptance/incident records and the
   historical staging procedures untouched. Exit check: §6 queries return
   0 live-instruction hits (dated-evidence hits excluded by path).
10. **VERIFY (separate task, final gate):** clean Web and macOS builds +
    installation from a tree with 0 counts in steps 5–6 exit checks, on
    the exact final candidate SHA. BUILD completion alone never claims
    this; `P05-EXIT-NEXT-VERIFY` stays open until it passes.

## 8. Method and limits

- Manifest/script counts: Python `json` load of the 120 workspace manifests
  named by the root `workspaces` globs plus the root manifest; script-entry
  totals are sums of `len(scripts)` (383). Bundler counts: direct read of
  `scripts/local/workspace-settings.json` (`turbopack` 20, `webpack` 1).
- Text counts: ripgrep `-l` (files) and `-c` (lines) scoped to the roots
  stated in each section (`scripts/`, `ops/`, `.github/`, `.devcontainer/`,
  and the 15 setup surfaces in §6). `standalone` as a bare word was counted
  only in `ops/` (§4.2, 6 files) because the unscoped word matches hundreds
  of unrelated Rust/TS uses; build-chain conclusions rest on the
  `next/dist/bin/next` (11 files) and `node_modules/next` (16 files)
  queries instead.
- Line counts are `wc -l` on the working tree at HEAD above. The tree was
  dirty with other lanes’ work during counting; no dirty file was edited,
  and the lead must re-run the §8 queries on the clean candidate before
  any deletion step in §7.
- No build was executed for this inventory (evidence lane; deferred broad
  verification per [GOAL.md](../../../../GOAL.md)). Whether each counted
  builder still succeeds today is therefore unverified here and belongs
  to the per-family replacement proof + final gate, not to this document.

