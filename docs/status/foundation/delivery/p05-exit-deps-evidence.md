# P05-EXIT-NEXT-DEPS evidence: remaining TypeScript business runtime dependencies

Lane: `P05-EXIT-NEXT-DEPS` (inventory only; no code, queue, manifest or Git change by this lane)
HEAD: `6777bc0fd500ca4a67e1f903b378ca71992503be` (container `git rev-parse HEAD` and host agree)
Run route: `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, context `colima-erpx-foundation`, `docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace` in `/workspace/erpx` (cargo 1.99.1, bun 1.4.3 in container; no cargo ran in this lane, so `ERPX_BUN_BIN=/usr/local/bin/bun` and `CARGO_BUILD_JOBS=1` were not exercised). Counts were taken on the on-disk checkout bind-mounted in the container; unrelated in-flight edits by other lanes were present and untouched.
Queue task: `P05-EXIT-NEXT-DEPS` "Remove legacy TypeScript business runtime dependencies", status `planned` in [queue.json](../queue.json) at this HEAD.

Verdict, counted: **0 remaining TypeScript business runtime dependencies have a register-proven Rust replacement.** In the task scope (`apps/` + `platform/`), 31 packages still declare 16 distinct external dependencies (plus 96 distinct internal `@erpx/*` workspace dependencies) across 354 dependency edges, and 454 of 2808 scanned source files explicitly import `next`, `react` or `react-dom` (568 import statements). None of those dependencies retires until [p05-exit-next.md](p05-exit-next.md) proof legs are wired per case (§4).

Definitions used for every count below:

- Package inventory: every `package.json` under the repo root, walking with pruned `node_modules`, `.next`, `.git`, `target`, `dist`, `out`, `.scratch`, `.turbo`, `.cache`, `vendor`.
- Workspace-matched: a `package.json` whose directory matches one of the 15 patterns in root `package.json` `workspaces`.
- Business runtime dependencies: the `dependencies` field only. `devDependencies` and `peerDependencies` are counted separately where shown; every workspace package declares 0 of both, and only the root manifest declares any (22 dev, 0 peer). Root `dependencies` are shown as their own layer because Bun hoists them to workspace consumers that do not redeclare them.
- External dependency: a dependency name not starting with `@erpx/`. Internal dependency: an `@erpx/*` workspace name. An edge is one package declaring one name.
- Import scan: files under `apps/` and `platform/` with extension `.ts`, `.tsx`, `.js`, `.jsx`, `.mts`, `.cts`, `.mjs`, `.cjs`, excluding the pruned dirs above. Specifiers captured after `from`, side-effect `import`, dynamic `import(` and `require(`; classified `next` (`next` or `next/…`), `react` (`react` or `react/…`), `react-dom` (`react-dom` or `react-dom/…`).
- Proven (register): [cases.csv](../trace/cases.csv) `verification_status=verified` and `signoff_status=signed_off`, the exit-map definition restated in [p05-exit-owners.md](p05-exit-owners.md) §1. A Cargo crate or workspace pin merely existing is **present**, not proven; no equivalence is inferred from a similar name.

## 1. Package and workspace totals

| Scope | `package.json` | Dependency edges | Distinct dep names | Distinct internal `@erpx/*` | Distinct external | Pkgs declaring `next` / `react` / `react-dom` (in `dependencies`) |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `apps/` | 21 | 147 | 31 | 28 | 3 | 21 / 21 / 21 |
| `platform/` | 10 | 207 | 100 | 84 | 16 | 5 / 6 / 1 |
| `apps/` + `platform/` (task scope) | 31 | 354 | 112 | 96 | 16 | 26 / 27 / 22 |
| Root manifest only | 1 | 36 (+22 dev) | 36 | 1 | 35 | 1 / 1 / 1 |
| `apps/` + `platform/` + root | 32 | 390 | 131 | 96 | 35 | 27 / 28 / 23 |
| Workspace-matched (120) | 120 | 2160 | 131 | 99 | 32 | 70 / 68 / 24 |
| All on disk (121) | 121 | 2196 | 134 | 99 | 35 | 71 / 69 / 25 |

Workspace expansion: root `workspaces` has 15 patterns (`apps/*`, `modules/*/ui`, `modules/*/server`, `modules/identity-access/iam-ui`, `products/*/ui`, `platform/ui`, `platform/workplace`, `platform/front`, `platform/contracts`, `platform/native-sdk`, `platform/catalogue`, `platform/shared/ui`, `platform/shared/server`, `platform/runtime/ui`, `platform/runtime/server`) matching 120 packages: `apps` 21, `modules` 77, `platform` 10, `products` 12. The only on-disk `package.json` not matched is the root manifest itself (121 − 120 = 1). Context rows beyond the task scope: `modules/` 77 packages (next 32, react 40, react-dom 2 declaring packages), `products/` 12 packages (next 12, react 1, react-dom 0).

Arithmetic: 21 + 10 = 31 packages; 147 + 207 = 354 edges (internal 255 + external 99); apps external edges 63 = 21 × (`next` + `react` + `react-dom`); apps+platform+root external edges 134 = 99 + 35.

### 1.1 `apps/` packages (21 of 21 declare `next`, `react`, `react-dom`)

Every app declares exactly those 3 external names; the remainder of each count is internal `@erpx/*` edges.

| App package | `dependencies` |
| --- | ---: |
| `apps/account` | 9 |
| `apps/admin`, `apps/assets`, `apps/finance`, `apps/learn`, `apps/legal`, `apps/manufacturing`, `apps/people`, `apps/pms`, `apps/pos`, `apps/projects`, `apps/recruit`, `apps/service`, `apps/supply`, `apps/support` | 7 each |
| `apps/launcher`, `apps/sales` | 8 each |
| `apps/booking`, `apps/forms`, `apps/legal-portal`, `apps/portal` | 6 each |

Sum: 9 + 14×7 + 2×8 + 4×6 = 147. Note `apps/launcher/package.json` (`@erpx/app-apps`, 8 deps) coexists with the Rust `apps/launcher` Cargo member (§4); the Next app root is still present.

### 1.2 `platform/` packages (10)

| Package | Name | `dependencies` | Declares `next` | Declares `react` |
| --- | --- | ---: | --- | --- |
| `platform/catalogue` | `@erpx/platform-catalogue` | 1 | no | no |
| `platform/contracts` | `@erpx/platform-contracts` | 2 | no | yes |
| `platform/front` | `@erpx/platform-front` | 10 | yes | yes |
| `platform/native-sdk` | `@erpx/platform-native-sdk` | 2 | no | no |
| `platform/runtime/server` | `@erpx/platform-runtime-server` | 56 | no | no |
| `platform/runtime/ui` | `@erpx/platform-runtime-ui` | 20 | yes | yes |
| `platform/shared/server` | `@erpx/platform-shared-server` | 1 | no | no |
| `platform/shared/ui` | `@erpx/platform-shared-ui` | 23 | yes | yes |
| `platform/ui` | `@erpx/platform-ui` | 7 | yes | yes |
| `platform/workplace` | `@erpx/platform-workplace` | 85 | yes | yes |

Sum: 1 + 2 + 10 + 2 + 56 + 20 + 1 + 23 + 7 + 85 = 207. Only `platform/workplace` declares `react-dom` among platform packages (1 of 10).

## 2. External (non-`@erpx/*`) dependency inventory

The 16 distinct external names declared anywhere in `apps/` + `platform/`, with declaring-package counts. "Rust pin present" means a matching pin was found in the root `Cargo.toml` `[workspace.dependencies]` list (searched for the TS name's function: framework, SQL driver, auth, docs); it records presence of a candidate only, never proof of replacement (§4).

| External dependency | Pkgs in `apps/` | Pkgs in `platform/` | Pkgs in workspace-120 | In root `dependencies` | Rust workspace pin present | Register-proven replacement |
| --- | ---: | ---: | ---: | --- | --- | --- |
| `next` | 21 | 5 | 70 | yes | yes (`dioxus`, `axum`) | no |
| `react` | 21 | 6 | 68 | yes | yes (`dioxus`) | no |
| `react-dom` | 21 | 1 | 24 | yes | yes (`dioxus`) | no |
| `@aws-sdk/client-s3` | 0 | 1 | 1 | yes | none found | no |
| `@base-ui/react` | 0 | 1 | 1 | yes | none found | no |
| `@modelcontextprotocol/server` | 0 | 1 | 1 | yes | none found | no |
| `class-variance-authority` | 0 | 1 | 1 | yes | none found | no |
| `clsx` | 0 | 1 | 1 | yes | none found | no |
| `drizzle-orm` | 0 | 1 | 2 | yes | yes (`sqlx`) | no |
| `lucide-react` | 0 | 4 | 17 | yes | none found | no |
| `pg` | 0 | 1 | 7 | yes | yes (`sqlx`) | no |
| `redis` | 0 | 1 | 1 | yes | none found | no |
| `sanitize-html` | 0 | 1 | 1 | yes | none found | no |
| `server-only` | 0 | 4 | 47 | yes | none found | no |
| `tailwind-merge` | 0 | 1 | 1 | yes | none found | no |
| `zod` | 0 | 6 | 64 | yes | yes (`serde`) | no |

Pin search basis: root `Cargo.toml` workspace dependencies contain `dioxus =0.8.0-alpha.4`, `axum`, `sqlx` (postgres), `serde`/`serde_json`, `lopdf`, `docx-rs`, `libvips`, `ldap3_proto`, `argon2`/`scrypt`/`rsa`/`p521`; a regex search of that file for `aws|s3|mcp|modelcontext|redis|ammonia|sanitize|qrcode|oidc|openid|ldap` returned only `ldap3_proto` (line 38). "None found" is therefore a statement about workspace pins in root `Cargo.toml`, not about per-crate ad-hoc dependencies, which this lane did not inventory.

Root-only layer: root `dependencies` declare 35 external names; 19 of them are declared by no `apps/`/`platform/` package: `@pdf-lib/fontkit`, `@tiptap/extension-link`, `@tiptap/extension-table`, `@tiptap/extension-text-align`, `@tiptap/extension-text-style`, `@tiptap/extension-underline`, `@tiptap/pm`, `@tiptap/react`, `@tiptap/starter-kit`, `better-auth`, `diff`, `docx`, `jose`, `ldapts`, `mammoth`, `pdf-lib`, `pdfjs-dist`, `qrcode`, `sharp`. Of those, 3 are declared by no workspace-120 package either (`@tiptap/extension-link`, `@tiptap/extension-underline`, `mammoth`; workspace distinct external 32 vs all-121 distinct external 35), so they are reachable only through root hoisting. Root `devDependencies` (22 distinct, tooling, excluded from runtime totals) include the Next/React-adjacent `@types/react`, `@types/react-dom`, `eslint-config-next` (1 package each: root) plus `typescript`, `turbo`, `vitest`, `wrangler`, `tailwindcss` and others.

Internal layer: `apps/` + `platform/` declare 96 distinct `@erpx/*` names (255 edges; apps 28 distinct/84 edges, platform 84 distinct/171 edges). These retire with their owning packages, not by substitution; the workspace-wide internal distinct count is 99 (3 further internal names are declared only from `modules/`/`products/` packages).

## 3. Explicit `next` / `react` / `react-dom` imports in `apps/` and `platform/`

| Measure | `apps/` | `platform/` | Combined |
| --- | ---: | ---: | ---: |
| Source files scanned | 1803 | 1005 | 2808 |
| `.tsx` files | 1647 | 660 | 2307 |
| `.ts` files | 114 | 345 | 459 |
| `.mjs` files | 42 | 0 | 42 |
| Read errors | 0 | 0 | 0 |
| `next` import statements | 7 | 443 | 450 |
| Files importing `next` | 7 | 364 | 371 |
| `react` import statements | 0 | 117 | 117 |
| Files importing `react` | 0 | 116 | 116 |
| `react-dom` import statements | 0 | 1 | 1 |
| Files importing `react-dom` | 0 | 1 | 1 |
| Files importing any of the three | 7 | 447 | 454 |
| Total explicit statements | 7 | 561 | 568 |

Exact specifiers, `apps/` (7): `next` 4, `next/server` 2, `next/navigation` 1. The 7 files are `apps/account/src/app/login/page.tsx`, `apps/account/src/app/forgot-password/page.tsx`, `apps/account/src/app/reset-password/page.tsx`, `apps/account/src/app/verify-email/page.tsx` (each `import type { Metadata } from "next"`), `apps/account/src/app/account/device-return/route.ts` and `apps/account/src/proxy.ts` (`next/server`), and `apps/launcher/src/app/applications/page.tsx` (`next/navigation`). Exact specifiers, `platform/` (561): `next/navigation` 295, `react` 117, `next/headers` 100, `next` 25, `next/link` 10, `next/server` 4, `next/dynamic` 4, `next/image` 4, `react-dom` 1, `next/font/google` 1 (next-family sum 443).

Independent corroboration: a ripgrep search of `apps/` for `from 'react'` returned 0 files and for `from 'next` returned exactly the 7 lines listed above, matching the scan. The counted source for `platform/` is the scan itself.

Reading rule for this section: explicit imports **understate** the runtime. All 21 apps declare `next`+`react`+`react-dom` (§1.1) and carry 1647 `.tsx` files, yet only 7 apps files import `next` explicitly and none imports `react`: file-system routing, layouts, `next.config` (`.mjs`) and the automatic JSX runtime bind the framework without an import statement. Retirement therefore cannot be counted from import lines alone; the sibling route census in [p05-exit-runtime-evidence.md](p05-exit-runtime-evidence.md) counts 1514 on-disk route files (`page.tsx` 1423, `route.ts` 50, `layout.tsx` 41) at the same HEAD.

### 3.1 Per-app scan buckets

| Bucket | Files | `.tsx` | Files importing `next` | Files importing `react`/`react-dom` |
| --- | ---: | ---: | ---: | ---: |
| `apps/account` | 26 | 18 | 6 | 0 |
| `apps/admin` | 184 | 177 | 0 | 0 |
| `apps/assets` | 43 | 36 | 0 | 0 |
| `apps/booking` | 16 | 11 | 0 | 0 |
| `apps/finance` | 289 | 282 | 0 | 0 |
| `apps/forms` | 13 | 8 | 0 | 0 |
| `apps/launcher` | 103 | 95 | 1 | 0 |
| `apps/learn` | 40 | 33 | 0 | 0 |
| `apps/legal` | 93 | 86 | 0 | 0 |
| `apps/legal-portal` | 17 | 10 | 0 | 0 |
| `apps/manufacturing` | 46 | 39 | 0 | 0 |
| `apps/people` | 126 | 119 | 0 | 0 |
| `apps/pms` | 251 | 238 | 0 | 0 |
| `apps/portal` | 17 | 11 | 0 | 0 |
| `apps/pos` | 172 | 159 | 0 | 0 |
| `apps/projects` | 36 | 29 | 0 | 0 |
| `apps/recruit` | 38 | 31 | 0 | 0 |
| `apps/sales` | 108 | 101 | 0 | 0 |
| `apps/service` | 39 | 32 | 0 | 0 |
| `apps/supply` | 96 | 89 | 0 | 0 |
| `apps/support` | 50 | 43 | 0 | 0 |

### 3.2 Per-platform-package scan buckets

| Bucket | Files | `.tsx` | `next` stmt/files | `react` stmt/files | `react-dom` stmt/files | Any files |
| --- | ---: | ---: | --- | --- | --- | ---: |
| `platform/catalogue` | 9 | 0 | 0/0 | 0/0 | 0/0 | 0 |
| `platform/contracts` | 36 | 0 | 0/0 | 1/1 | 0/0 | 1 |
| `platform/front` | 6 | 6 | 6/4 | 4/4 | 0/0 | 6 |
| `platform/native-sdk` | 8 | 0 | 0/0 | 0/0 | 0/0 | 0 |
| `platform/runtime/server` | 175 | 0 | 3/3 | 0/0 | 0/0 | 3 |
| `platform/runtime/ui` | 32 | 9 | 2/2 | 8/8 | 0/0 | 10 |
| `platform/shared/server` | 6 | 0 | 0/0 | 0/0 | 0/0 | 0 |
| `platform/shared/ui` | 56 | 12 | 7/6 | 14/14 | 0/0 | 14 |
| `platform/ui` | 35 | 30 | 4/4 | 28/28 | 0/0 | 28 |
| `platform/workplace` | 642 | 603 | 421/345 | 62/61 | 1/1 | 385 |

`platform/workplace` alone holds 385 of 447 platform files with an explicit Next/React import and 421 of 443 platform `next` statements; it is the single largest import-surface package in either tree. No `.ts/.tsx/.js/.jsx/.mts/.cts/.mjs/.cjs` files were found under the Rust-only platform dirs (`platform/composition`, `platform/client`, `platform/edge`, `platform/catalog`), so they contribute 0 to the scan.

## 4. Which dependencies have Rust replacements proven?

Three tiers, kept separate. Only the first tier counts as proven for `P05-EXIT-NEXT-DEPS`.

| Tier | Test | Counted result at this HEAD |
| --- | --- | --- |
| Proven (register) | [cases.csv](../trace/cases.csv) `verification_status=verified` + `signoff_status=signed_off` | **0 of 1681** cases (verified 0, signed-off 0, recount in container this lane); 0 of 16 external names in `apps/`+`platform/`, 0 of 35 external names in `apps/`+`platform/`+root |
| Task-done (partial, not dep proof) | [queue.json](../queue.json) `status=done` | 60 of 141 tasks; exit tasks: `P05-EXIT-NEXT-MAP` `in_progress`, `P05-EXIT-NEXT-RUNTIME`/`-DEPS`/`-BUILD`/`-VERIFY` `planned` (4). Platform-adjacent done: `P03-CUT`, `P03-CAT`, `P04-LOGIN`. Per [p05-exit-runtime-evidence.md](p05-exit-runtime-evidence.md) at the same HEAD: `P05-*-01` done 18/18, `P05-*-04` done 16/18, `P05-*-02`/`-03`/`-05` done 0/18 each (all `review`) |
| Present (crate/pin exists) | Root `Cargo.toml` workspace members + pins | 72 members (`apps` 1: `apps/launcher`; `platform` 7; `modules` 40; `products` 24); `dioxus =0.8.0-alpha.4` pinned. Proposed (not recorded) owners: `rust_crates_proposed` assigned on 1649 of 1681 cases, unassigned 32 (recounted this lane) |

Consequences by dependency group:

- **Framework (`next`, `react`, `react-dom`; 70/68/24 workspace packages):** Dioxus crates are present (`apps/launcher`, `platform/ui`, 24 `products/*/ui*` members, `platform/composition`), but 0 route cases are register-verified, so the runtimes are not proven replacements and stay `planned` under `P05-EXIT-NEXT-RUNTIME`.
- **Data (`pg`, `drizzle-orm`; 7 and 2 workspace packages):** `sqlx` (postgres) is pinned and module server crates exist, but no per-dependency proof is recorded; counted as present, not proven.
- **Validation (`zod`; 64 workspace packages):** `serde` is pinned; no mapping proof is recorded.
- **No workspace pin found:** `@aws-sdk/client-s3`, `@modelcontextprotocol/server`, `redis`, `sanitize-html`, `server-only`, `@base-ui/react`, `clsx`, `class-variance-authority`, `tailwind-merge`, `lucide-react` (10 of the 16 task-scope external names). Each needs a lead decision (adopt a maintained Rust crate behind a shared `platform/` adapter, per reuse-first policy, or record retirement with its last TS caller) before `P05-EXIT-NEXT-DEPS` can remove it.
- **Root-only 19 (§2):** assessed only for presence (`lopdf`, `docx-rs`, `libvips`, `ldap3_proto` pins cover `pdf-lib`/`pdfjs-dist`/`docx`/`sharp`/`ldapts` functions at most); none is register-proven either.

No dependency in §2 may be deleted on the strength of a pin or a proposed crate: [p05-exit-owners.md](p05-exit-owners.md) §3 lists the per-disposition proof legs (recorded owner, permissions, links, data round-trip, standalone+Shell) that must complete and be wired per case before the lead flips any register cell.

## 5. Reproduction commands

Run in the Foundation container at HEAD `6777bc0fd500ca4a67e1f903b378ca71992503be`. If a reader runs cargo, use the same route with `ERPX_BUN_BIN=/usr/local/bin/bun` and `CARGO_BUILD_JOBS=1` set; never run cargo on the host. This lane ran no cargo (docs-only inventory).

C1 — package/workspace totals (§1, §2):

```bash
ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1 docker-compose --context colima-erpx-foundation -f .devcontainer/foundation/compose.yaml exec -T workspace python3 - <<'PY'
import json, pathlib, collections, glob, os
root = pathlib.Path('/workspace/erpx')
EXCLUDE = {'node_modules','.next','.git','target','dist','out','.scratch','.turbo','.cache','vendor'}
allpkgs = []
for dirpath, dirnames, filenames in os.walk(root):
    dirnames[:] = [d for d in dirnames if d not in EXCLUDE]
    if 'package.json' in filenames: allpkgs.append(pathlib.Path(dirpath)/'package.json')
def top(p):
    rel = p.relative_to(root); return rel.parts[0] if len(rel.parts)>1 else '(root)'
def load(p): return json.loads(p.read_text())
def stats(pkgs, label):
    edges = internal = external = 0; distinct = set(); ext = set(); intd = set()
    for p in pkgs:
        for name in (load(p).get('dependencies') or {}):
            edges += 1; distinct.add(name)
            if name.startswith('@erpx/'): internal += 1; intd.add(name)
            else: external += 1; ext.add(name)
    print(label, len(pkgs), edges, len(distinct), len(intd), len(ext), sorted(ext)[:4])
apps = [p for p in allpkgs if top(p)=='apps']; plat = [p for p in allpkgs if top(p)=='platform']
stats(apps,'apps'); stats(plat,'platform'); stats(apps+plat,'apps+platform')
stats([root/'package.json'],'root'); stats(apps+plat+[root/'package.json'],'apps+platform+root')
print('all package.json', len(allpkgs), sorted(collections.Counter(top(p) for p in allpkgs).items()))
PY
```

C2 — import scan totals (§3; per-bucket tables come from the same loop grouped by `apps/<id>` and platform package dir):

```bash
ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1 docker-compose --context colima-erpx-foundation -f .devcontainer/foundation/compose.yaml exec -T workspace python3 - <<'PY'
import pathlib, collections, re, os
root = pathlib.Path('/workspace/erpx')
EXCLUDE = {'node_modules','.next','.git','target','dist','out','.turbo','.cache'}
EXTS = {'.ts','.tsx','.js','.jsx','.mts','.cts','.mjs','.cjs'}
pat = re.compile(r"""(?:\bfrom\s*|\bimport\s*|\bimport\s*\(\s*|\brequire\s*\(\s*)['\"]([^'\"]+)['\"]""", re.M)
def classify(spec):
    if spec=='next' or spec.startswith('next/'): return 'next'
    if spec=='react-dom' or spec.startswith('react-dom/'): return 'reactdom'
    if spec=='react' or spec.startswith('react/'): return 'react'
for label in ['apps','platform']:
    files = 0; stmt = collections.Counter(); fwith = collections.Counter(); exact = collections.Counter(); any_n = 0
    for dirpath, dirnames, filenames in os.walk(root/label):
        dirnames[:] = [d for d in dirnames if d not in EXCLUDE]
        for fn in filenames:
            p = pathlib.Path(dirpath)/fn
            if p.suffix.lower() not in EXTS: continue
            files += 1; hits = collections.Counter()
            for spec in pat.findall(p.read_text(errors='ignore')):
                c = classify(spec)
                if c: hits[c] += 1; stmt[c] += 1; exact[spec] += 1
            for c in hits: fwith[c] += 1
            if hits: any_n += 1
    print(label, 'files', files, 'stmt', dict(stmt), 'files_with', dict(fwith), 'any', any_n)
    print(label, 'exact', exact.most_common())
PY
```

C3 — proof recount (§4):

```bash
ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1 docker-compose --context colima-erpx-foundation -f .devcontainer/foundation/compose.yaml exec -T workspace python3 - <<'PY'
import csv, json, collections
rows = list(csv.DictReader(open('docs/status/foundation/trace/cases.csv')))
print('cases', len(rows),
      'verified', sum(1 for r in rows if r['verification_status']=='verified'),
      'signed', sum(1 for r in rows if r['signoff_status']=='signed_off'),
      'unassigned', sum(1 for r in rows if r['rust_crates_proposed']=='unassigned_pending_review'))
q = json.load(open('docs/status/foundation/queue.json'))
print('queue', len(q['tasks']), dict(collections.Counter(t['status'] for t in q['tasks'])))
print('exit', [(t['id'], t['status']) for t in q['tasks'] if 'EXIT' in t['id']])
PY
```

## 6. Next step for the lead

1. Keep `P05-EXIT-NEXT-DEPS` at `planned` until `P05-EXIT-NEXT-MAP` records owners and the §4 proof legs flip cases from 0 verified; this file retires nothing.
2. Decide the 10 no-pin external names in §4 (adopt behind a shared `platform/` adapter or retire with last caller), starting with the widest workspace surfaces after the framework trio: `zod` (64 packages, pin present), `server-only` (47), `lucide-react` (17).
3. Remove in dependency order once proven: platform packages first (`platform/workplace` carries 385 of 447 platform any-import files), then the 21 app manifests (each drops its 3 external edges only when its routes are verified), then the 19 root-only names and 3 hoisted-only names with their last workspace caller.


