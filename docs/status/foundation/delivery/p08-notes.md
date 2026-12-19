# P08-NOTES · Community beta draft notes (unreleased)

Status: **draft only — no release exists and no product is approved.** Task `P08-NOTES` ("Prepare release notes, install guide, known issues, and issue reporting") in [queue.json](../queue.json) is `review`; `P08-UPGRADE` is `in_progress` and `P08-RELEASE` is `planned`, and development readiness stays separate from release approval per [GOAL.md](../../../../GOAL.md) and [p08-matrix.md](p08-matrix.md) section 1.3. Approval state for all 18 products is `not-submitted`. Publish nothing from this file until the lead promotes it against a reviewed candidate SHA and completed `P08-UPGRADE` rehearsals.

Inventory base: HEAD `70f30863dc4801a700a0d11fe44b29b7dacb2876`, branch `codex/erpx-dioxus-foundation`. Queue at that SHA: 141 tasks — 43 `done`, 82 `review`, 4 `in_progress`, 10 `planned`, 1 `blocked` (`P03-QUALITY`), 1 `waived`. All 18 P05 product `-01` scopes are `done` and `-02`/`-03` slices are in `review`; no cell in the [p08-matrix.md](p08-matrix.md) 216-cell grid (18 products × N/N−1 × macOS/Linux/WSL2 × standalone/Shell) is `pass` yet.

**Current-state update at HEAD `d69d134b3f625723e103640129b1daff43a9ebaf` (2026-12-19, docs-only refresh; the inventory base above and the candidate SHA in section 4 remain dated draft state, not a current candidate).** Live board re-read was attempted read-only with `python3 scripts/community/board.py P08-MATRIX` and `python3 scripts/community/board.py P08-NOTES` and failed on a GitHub GraphQL API rate limit, so live board states for those IDs are **pending re-read** and are not quoted. Board facts used here are the lead snapshot supplied for this lane, corroborated by the 2026-12-19 snapshot in [GOAL.md](../../../../GOAL.md): all 18 families at **Verification** for `-02`/`-03`/`-04` and **Blocked** for `-05`; `P04-READY` **Blocked**; `P08-RELEASE` stays **Backlog**; final CI **deferred**. A local recompute of the historical [queue.json](../queue.json) at this HEAD (44 `done` / 82 `review` / 7 `in_progress` / 6 `planned` / 1 `blocked` / 1 `waived`; `-01` `done`, `-02`..`-05` `review` for all 18 families; `P08-MATRIX`/`P08-NOTES` `review`, `P08-UPGRADE` `in_progress`, `P08-RELEASE` `planned`) agrees no `-02`..`-05` task is `done`; where its vocabulary diverges from the board (`P04-READY`, `-05`), the board snapshot governs pending re-read. Nothing below promotes this draft: **no release exists, no cell passes, every approval stays `not-submitted`, and readiness is never authorization.**

## 1. Install guide (draft)

### 1.1 Reporters and evaluators: develop in the Dev Container first

All Foundation work runs in the shared Linux Dev Container per [GOAL.md](../../../../GOAL.md) "Dev Container first" and [.devcontainer/foundation/README.md](../../../../.devcontainer/foundation/README.md). Do not install host toolchains as a substitute, do not start duplicate gateways, and keep ports `3000`, `3001`, and `8080` untouched (reserved for other projects). Development uses `3100`; owned app processes may use `3200`–`3299` only.

Select your own local Docker engine first (contributors on Mac with the existing dedicated Colima profile export `DOCKER_CONTEXT=colima-erpx-foundation`), then run commands in the `workspace` service rather than a host-specific container name:

```sh
export ERPX_FOUNDATION_KEY="erpx-$(pwd -P | cksum | cut -d' ' -f1)-$(uname -m)"
docker compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c '<command>'
```

Use only synthetic fixtures for evaluation. Never use production data, staging (`3103`), or real credentials in a beta evaluation; see [GOAL.md](../../../../GOAL.md) exit rules.

### 1.2 macOS Local mode (single-machine beta path, not yet live-proven)

Prerequisites: macOS host, the pinned Rust toolchain from `rust-toolchain.toml`, PostgreSQL 18 tools (`pg_ctl`, `initdb`, `psql`, `createdb`) and `openssl` on `PATH`, loopback `127.0.0.1:5432` free or already owned by a prior ERPX Local install (the installer creates its owned cluster on that port and refuses a foreign cluster already listening there), and a validated Local document whose control and holding databases are distinct `erpx_local_*` databases. The server refuses a data home shaped like a development, staging, or test home; see `LocalApiConfiguration::parse` in [p04-local.md](p04-local.md) section C9 and [p04-ready-plan.md](p04-ready-plan.md).

Preview the installer before touching anything; dry-run and verify are read-only:

```sh
ops/macos/install-local-api.sh --dry-run
ops/macos/install-local-api.sh --verify
```

`--dry-run` prints every planned path and change and writes nothing. `--verify` checks an existing install without changing it and cannot be combined with `--load` or `--dry-run`. The live install path is `ops/macos/install-local-api.sh --load`, which creates the owned cluster, renders and lints the launchd plist before publishing it, and bootstraps the agent; holding-bindings seeding is deferred until after the server's first-start migrations by design. Full operator detail, including LAN flags (`--lan-listen`, `--lan-days`), is in [README-local-api.md](../../../../ops/macos/README-local-api.md). Foreign-cluster markers are refused; a refusal is a stop sign, not a prompt to delete the marker.

**Blocker:** no live `--load` run on a clean Mac is recorded yet (see Known issues K2). Treat Local mode as preview-only until that receipt exists.

### 1.3 First administrator and sign-in

Bootstrap the first administrator with the `first-admin` CLI arm; the password comes from `ERPX_FIRST_ADMIN_PASSWORD`, and a missing password, a relative config path, or a second create each refuse with a typed code (`FIRST_ADMIN_PASSWORD_REQUIRED`, `PRIVATE_ABSOLUTE_API_CONFIGURATION_REQUIRED`, `FIRST_ADMIN_EXISTS`). Evidence and refusal cases are recorded in [p04-login.md](p04-login.md). Holding-scope and branch-scope sign-in rules are covered in [p04-login.md](p04-login.md) and re-scored in [p04-ready-plan.md](p04-ready-plan.md) Integration re-score (3 proven: C1, C2, C3; 8 partial: C4–C11). C2 is proven via the leased rerun receipted in [p04-login.md](p04-login.md), with the recorded caveat: HEAD-built binary on a leased database, not a from-source destination build.

### 1.4 Web builds (evaluator builds only)

In-container release web builds for Blitz and DOM renderers are receipted in [p03.md](p03.md) (Batch O / L11b), but a built bundle is not an installed release: there is no bundle mount in `local-api` and no loopback holding slug for browser-Local; native/wasm client fingerprint pinning is implemented, but a physical second-device join by pin remains unproven (see Known issues K4). Evaluators must not present a `dx build` artifact as a supported install.

### 1.5 What "supported" will mean at promotion time

Promotion requires, per product, all 12 matrix cells `pass` (install, N−1 → N upgrade, restore, data verification, denial probes) on one candidate SHA, plus the final CI gate in [GOAL.md](../../../../GOAL.md). Until then this guide describes how to preview and report, not how to deploy.

## 2. Known issues

Severity key: **Blocker** = must close before promotion; **Limitation** = disclosed behaviour evaluators will hit.

| ID | Severity | Issue | Evidence |
| --- | --- | --- | --- |
| K1 | Blocker | P04-READY gate not certified: 3 proven / 8 partial / 0 open (C1, C2, C3 proven; C4–C11 partial). C2 is proven via leased rerun on a HEAD-built binary on a leased database, not a from-source destination build. Real-build rows for offline expiry, role tiles, start pages, window contexts, deep links, Local/Server/LAN modes lack recorded receipts. | [p04-ready-plan.md](p04-ready-plan.md) Integration re-score; [p04-login.md](p04-login.md) C2 rerun |
| K2 | Blocker | Installer never run live (`--load`) on a clean Mac; first-admin → sign-in → save → quit → relaunch round trip and launchd supervision unproven. Dry-run/verify receipts exist only. | [p04-local.md](p04-local.md) C9; [muse-handoff.md](muse-handoff.md) Batch O/BT |
| K3 | Blocker | `P03-QUALITY` blocked, `P03-DEV` in progress, `P03-RENDER`/`P03-CAT` in review: native AMD64Linux/WSL2 measurement, signed independent-product Shell launch with real publisher keys, and the quality gate are open. | [queue.json](../queue.json); [p03.md](p03.md) |
| K4 | Limitation | LAN sharing: native/wasm client fingerprint pinning is implemented (presented leaf must match the pin), but no physical second-device join by pin with independent LAN sign-in is receipted, and expiry, revocation and LAN closure denial on the very next request remain unproven. Loopback behaviour is unaffected by LAN expiry. | [p04-ready-plan.md](p04-ready-plan.md) C10/C11; [muse-handoff.md](muse-handoff.md) Batches M/N |
| K5 | Limitation | Screen reader, native keyboard focus, and long-session behaviour unproven on real builds; Blitz exposes no text semantics and native `focus_id` is a no-op off wasm. DOM keyboard substrate exists but is not the criterion. | [p03.md](p03.md) P03-RENDER open item; [p04-ready-plan.md](p04-ready-plan.md) P03 residuals |
| K6 | Limitation | Product record stubs remain in some crate ports (for example manufacturing spec/scenario, CRM activity, customer doc, IT assignment render the error block with zero rows); POS reads need the signed module/destination context stamp before records return. Sections `identity_access`, `learning`, and `talent` are granted to no business role server-side today. | [muse-handoff.md](muse-handoff.md) Batches U–AI |
| K7 | Limitation | No N/N−1 install, upgrade, restore, or data-comparison rehearsal exists (`P08-UPGRADE` planned); the 216-cell matrix is 0 pass. The legacy Next.js release builder proves only the retained runtime. | [p08-matrix.md](p08-matrix.md) sections 3–4 |
| K8 | Limitation | Next.js retirement incomplete (`P05-EXIT-NEXT-*`): runtimes, TypeScript business dependencies, and the Dioxus build path replacement are still open, so clean-install claims cannot be made at the final gate yet. | [queue.json](../queue.json); [p05-exit-next.md](p05-exit-next.md) |
| K9 | Blocker | Shared-base certification gate `P04-READY` is Blocked on the board snapshot (Verification evidence not yet certified `done`); every Shell cell and, indirectly, every product cell stays pending until it closes. The historical queue file still reads `review` for `P04-READY` — divergence noted, board governs pending live re-read. | Lead board snapshot; [GOAL.md](../../../../GOAL.md); [p08-matrix.md](p08-matrix.md) current-state update |
| K10 | Limitation | Live board states for `P08-MATRIX` and `P08-NOTES` are pending re-read: the read-only `board.py` lookups failed on a GitHub GraphQL API rate limit at HEAD `d69d134b3f`. Do not quote board states for these IDs from this draft until the lead re-reads them. | This lane's board.py attempts (2026-12-19, rate-limited) |
| K11 | Blocker | No per-product submission exists to support or promote: every `-05` is Blocked on the board snapshot, so every approval stays `not-submitted` and `P08-RELEASE` stays Backlog. Install, N/N−1 upgrade, restore, and data-verification rehearsals (`P08-UPGRADE`) have produced no matrix rows; final CI is deferred, and a skipped or missing check reads pending, never pass. | Lead board snapshot; [p08-matrix.md](p08-matrix.md) current-state update; [GOAL.md](../../../../GOAL.md) final-CI policy |

## 3. Issue reporting template

Copy this template for every beta report. Attach evidence under `.scratch/dev/` for lead review; never attach credentials, real data, or raw agent logs.

```markdown
Title: [area] short symptom

- Product / family: (18-family code, or CORE)
- Candidate SHA: (full 40-char `git rev-parse HEAD`)
- Queue tasks implicated: (e.g. P08-NOTES, P04-LOCAL)
- Environment: macOS/Linux/WSL2, arm64/amd64, renderer (Blitz/DOM/native), install mode (standalone/Shell), deployment mode (Local/Server/LAN)
- Steps to reproduce:
  1.
  2.
- Expected:
- Actual (typed error codes verbatim, e.g. FIRST_ADMIN_EXISTS):
- Evidence links: (paths under docs/status/foundation/delivery/ or .scratch/dev/, with line refs)
- Data safety: synthetic only? fields touched? acknowledged writes (count)?
- Severity: Blocker (K1–K8 above) / Limitation / new
- Workaround found: none / describe
```

Routing: sign-in and bootstrap defects cite [p04-login.md](p04-login.md); Local/installer defects cite [p04-local.md](p04-local.md) and [README-local-api.md](../../../../ops/macos/README-local-api.md); matrix and upgrade defects cite [p08-matrix.md](p08-matrix.md) gaps G1–G14. Do not file staging, production, or port `3000`/`3001`/`8080` reports against this beta.

Support handling at this HEAD: because every `-05` submission is Blocked and `P08-RELEASE` stays Backlog, there is no per-product owner/publisher support channel to route to yet (matrix gap G12 pending). File reports by stable task ID (`P05-<FAMILY>-02` standalone, `-03` Shell, `-04` correctness, `-05` submission) with the template above to the lead; name the exact board section id, not only the family code, for "destination never appears" reports. Reports against dirty-tree-only behaviour are triage notes, not release defects, until reproduced on a clean candidate SHA. The lead needs, per report: candidate SHA, environment (OS/architecture/renderer), install mode, quoted typed error codes, synthetic-data confirmation, and evidence paths — credentials, real data, and raw agent logs are never attached.

## 4. Release notes (draft, unreleased)

Release version: **unreleased**. Candidate SHA for this draft: `70f30863dc4801a700a0d11fe44b29b7dacb2876`. Nothing in this section is a release claim; each item links its evidence and stops at the queue state recorded beside it.

### Included in this draft checkpoint

- Foundation base: `P03-CUT` done; `P03-RENDER` and `P03-CAT` evidence in review; `P03-DEV` in progress; `P03-QUALITY` blocked. See [p03.md](p03.md).
- Sign-in: first-administrator bootstrap, holding login and branch login proven; C2 caveat stands (HEAD-built binary on a leased database, not a from-source destination build). See [p04-login.md](p04-login.md) and [p04-ready-plan.md](p04-ready-plan.md) Integration re-score.
- Shell: role Tiles + Inbox substrate, user-choice start pages, and deep-link selection landed in code; real-build role/start-page/deep-link receipts remain partial (K1). See [p04-shell.md](p04-shell.md) and [p04-ready-plan.md](p04-ready-plan.md) Integration re-score.
- Local mode: loopback server bind/serve with migrations, installer dry-run/verify with plist lint-before-publish and foreign-cluster refusal landed; live `--load` unproven (K2). See [p04-local.md](p04-local.md).
- Products: all 18 families have `-02` standalone-pattern crates and `-03` Shell destinations in review (Batches P–AI in [muse-handoff.md](muse-handoff.md)); `-04` correctness, `-05` release review, and every `P08-UPGRADE` cell remain open (K7).
- Sharing safeguards under review: `P06-LINK` in progress, `P06-RETRY` in review; offline/revoke/exit rehearsals planned. AI menu work (`P07-*`) is in review/in progress and ships no claim in this draft.

### Per-product draft entries at HEAD `d69d134b3f` (all pending)

Every entry below is identical in posture because the evidence is identical: standalone, Shell, and correctness sit at Verification, submission is Blocked, install/N/N−1 upgrade/restore/data verification have no `P08-UPGRADE` rehearsal rows, final CI is deferred, and approval is `not-submitted` with `P08-RELEASE` in Backlog. No entry claims a shipped feature, measurement, or support commitment.

| Product | Draft entry |
| --- | --- |
| APPS | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| POS | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| PMS | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| FINANCE | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| PEOPLE | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| SALES | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| SUPPLY | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| ASSETS | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| PROJECTS | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| RECRUIT | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| LEARN | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| SUPPORT | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| SERVICE | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| LEGAL | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| MANUFACTURING | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| IT | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| CRM | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |
| CUSTOMER | Unreleased — pending Verification (`-02`/`-03`/`-04`), Blocked (`-05`); gate `P04-READY` Blocked |

### Explicitly not included

- No general-availability, Community, or Enterprise release; no package publication, deployment, or approval decision (`P08-RELEASE` planned, all products `not-submitted`).
- No N/N−1 upgrade or restore support claim, no LAN second-device support claim, no screen-reader/native-keyboard claim (K4, K5, K7).
- No final CI result: CI stays deferred to the final gate per [GOAL.md](../../../../GOAL.md) "Final CI entry"; a skipped or missing check is pending, never green.

### Promotion checklist (lead-owned, all must hold before editing the banner)

1. `P08-UPGRADE` rehearsals produce evidence-complete matrix rows per [p08-matrix.md](p08-matrix.md) section 2 on the exact candidate SHA.
2. K1–K3 blockers close or carry named, visible waivers with remediation tracked separately.
3. Final local CI equivalent passes on the candidate; the unmarked candidate commit's PR CI is confirmed separately.
4. One approval decision per product is recorded outside this file; readiness alone never sets `approved`.
