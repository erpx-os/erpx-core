# P05-EXIT-NEXT census 2 evidence: legacy Next.js page/route/layout recount with family mapping

Lane: `P05-EXIT` census 2 (evidence only; no code changed, nothing retired, no queue edit).
Checkout HEAD for every count: `b3926c56c35501901650fce3b8f7237c7afa6a12`
(`git rev-parse HEAD`, branch `codex/erpx-dioxus-foundation`). This recount
updates the first census in
[p05-exit-runtime-evidence.md](p05-exit-runtime-evidence.md) (HEAD
`6777bc0fd500ca4a67e1f903b378ca71992503be`) and the grouped map in
[p05-exit-next.md](p05-exit-next.md).

Run route: context `colima-erpx-foundation`, key
`checkout-arch-rust1.99.1`,
`docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace`
in `/workspace/erpx` for every container command (cargo/rustc 1.99.1,
`dx` 0.8.0-alpha.4, bun 1.4.3, node v26.11.1 observed; no cargo build or
test ran in this lane, version probes only). No cargo ran on the host.
Counts were first taken at HEAD `ee4e02b6b775ee8760a0e4841eb204d8bd49ec27`
and re-counted at the pinned HEAD above after intervening lead commits;
every total in §1–§2 is identical at both HEADs, and every family-doc line
cited in §3 was re-read at the pinned HEAD.

Reading rule, applied throughout: only counted numbers are stated. A count
is a counted file on disk, a counted register row, a counted queue field,
or a family-document line cited by number. No route equivalence is inferred
from a similar name, a shared prefix, or a proposed crate.

Definitions:

- Disk file: a file under `apps/<app>/src/app/` whose basename stem is
  `page`, `route`, or `layout` (any extension; §1 counts the extensions
  actually present).
- Tracked: the path appears in `git ls-files -- apps`.
- Register route case: a [cases.csv](../trace/cases.csv) row with
  `source_kind=route`. Its family lane is
  `review_owner_proposed` on that row; its app is `legacy_app` on that row.
- Proven (register): `verification_status=verified`. Signed off:
  `signoff_status` other than `pending_owner_review`.
- Replacement status (family doc): the family's five queue task statuses
  (`-01`..`-05`) plus the single decisive unproven/live-proof line cited
  from its `p05-<family>.md` document. The lane ran no journey, role, or
  data round-trip proof of its own.

Headline result, counted: 1514 legacy page/route/layout files remain on
disk = 1513 register route cases + 1 disk-only `route.ts`. Register-proven
replacements: 0. Families whose document claims a Dioxus replacement
exercised against the live gateway/PostgreSQL: 0 of 18 (§3).

## 1. Totals

| Measure | Count |
| --- | ---: |
| Disk `page`/`route`/`layout` files under `apps/*/src/app` (any extension) | 1514 |
| Disk `page.tsx` / `route.ts` / `layout.tsx` | 1423 / 50 / 41 |
| Disk files with any other extension | 0 |
| Tracked (in `git ls-files -- apps`) | 1514 |
| Disk-only untracked | 0 |
| Tracked but missing on disk | 0 |
| [cases.csv](../trace/cases.csv) rows, all | 1681 |
| [cases.csv](../trace/cases.csv) `source_kind=route` | 1513 |
| [cases.csv](../trace/cases.csv) `source_kind=background_candidate` | 168 |
| Register route `page.tsx` / `route.ts` / `layout.tsx` | 1423 / 49 / 41 |
| [routes.csv](../inventory/routes.csv) rows | 1513 |
| Register-only paths (in register, not on disk) | 0 |
| Disk-only paths (on disk, not in register) | 1 |
| Distinct `legacy_app` values on disk | 21 |
| Distinct route `review_owner_proposed` lanes in register | 20 |
| P05 family documents in this directory | 18 |
| Route lanes with no family document (`account`, `core-review`) | 2 (17 + 119 = 136 cases) |
| Verified route cases (`verification_status=verified`) | 0 of 1513 |
| Signed-off cases (all 1681) | 0 |
| Verified cases (all 1681) | 0 |
| `permission_status=pending_owner_review` (route) | 1513 of 1513 |

Disk-only path (1): `apps/launcher/src/app/sso/start/route.ts`. It is
tracked, counted in the launcher disk total, and absent from both
registers. Everywhere below it is flagged separately; its lane is assigned
only by its `launcher` directory (the register lane for all 87 registered
launcher files is `apps`).

Cross-register check: [cases.csv](../trace/cases.csv) route `source_path`
set and [routes.csv](../inventory/routes.csv) `source_path` set are
identical (1513 = 1513, 0 in either direction only). The disk set minus
the register set is exactly the 1 path above (`route.ts` +1, `page.tsx`
+0, `layout.tsx` +0); the register minus the disk set is 0.

Semantic split of the 1513 register route cases (`semantic_action`):
`detail_view` 933, `list_or_index_view` 425, `settings_view` 59,
`api_route_handler` 49, `layout_shell` 41, `create_view` 6. Sum 1513. The
49 register `api_route_handler` rows are the 49 register `route.ts` files;
the 50th disk `route.ts` is the disk-only path above.

## 2. Per-app census (disk vs register)

Query: disk files under `apps/<app>/src/app/` by basename, cross-checked
against [cases.csv](../trace/cases.csv) `source_kind=route` grouped by
`legacy_app` × `file_kind` and against [routes.csv](../inventory/routes.csv).

| Legacy app | Register owner lane(s) | Disk `page.tsx` | Disk `route.ts` | Disk `layout.tsx` | Disk total | Register total | Δ |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `finance` | `finance` | 270 | 2 | 2 | 274 | 274 | 0 |
| `pms` | `pms` | 221 | 8 | 3 | 232 | 232 | 0 |
| `admin` | `core-review` 119 + `it` 55 | 169 | 2 | 3 | 174 | 174 | 0 |
| `pos` | `pos` | 142 | 8 | 3 | 153 | 153 | 0 |
| `people` | `people` | 107 | 2 | 2 | 111 | 111 | 0 |
| `sales` | `sales` 87 + `crm` 6 | 89 | 2 | 2 | 93 | 93 | 0 |
| `launcher` | `apps` | 83 | 3 | 2 | 88 | 87 | +1 `route.ts` |
| `supply` | `supply` | 77 | 2 | 2 | 81 | 81 | 0 |
| `legal` | `legal` | 74 | 2 | 2 | 78 | 78 | 0 |
| `support` | `support` | 31 | 2 | 2 | 35 | 35 | 0 |
| `manufacturing` | `manufacturing` | 27 | 2 | 2 | 31 | 31 | 0 |
| `assets` | `assets` | 24 | 2 | 2 | 28 | 28 | 0 |
| `learn` | `learn` | 21 | 2 | 2 | 25 | 25 | 0 |
| `service` | `service` | 20 | 2 | 2 | 24 | 24 | 0 |
| `recruit` | `recruit` | 19 | 2 | 2 | 23 | 23 | 0 |
| `projects` | `projects` | 17 | 2 | 2 | 21 | 21 | 0 |
| `account` | `account` | 13 | 3 | 1 | 17 | 17 | 0 |
| `portal` | `customer` | 6 | 1 | 1 | 8 | 8 | 0 |
| `booking` | `customer` | 5 | 0 | 2 | 7 | 7 | 0 |
| `legal-portal` | `customer` | 5 | 1 | 1 | 7 | 7 | 0 |
| `forms` | `customer` | 3 | 0 | 1 | 4 | 4 | 0 |
| **Total** | 20 lanes | **1423** | **50** | **41** | **1514** | **1513** | **+1** |

App-to-lane splits, counted per register row: `admin` 174 splits as
`core-review` 119 + `it` 55; `sales` 93 splits as `sales` 87 + `crm` 6.
The four `customer` apps sum to the `customer` lane: `portal` 8 +
`booking` 7 + `legal-portal` 7 + `forms` 4 = 26. Every other app carries
exactly 1 register lane.

## 3. Per-family mapping and replacement status

Register cases are counted by `review_owner_proposed`. Disk files are the
intersection of that lane's register `source_path` set with the disk set,
plus, for `apps` only, the 1 disk-only launcher file (`87 + 1 = 88`).
Queue shorthand is `-01/-02/-03/-04/-05` for `P05-<FAMILY>-01`..`-05` in
[queue.json](../queue.json). “Doc-stated status” is the family's own
decisive line; every row's status is therefore a documented state, not a
proof by this lane. Verified and signed-off counts are 0 in every row
(§1), so no row is proven at any subtotal.

| Family / lane | Doc | Legacy app(s) | Register cases | Disk files | Queue `-01..-05` | Doc-stated replacement status |
| --- | --- | --- | ---: | ---: | --- | --- |
| APPS (`apps`) | [p05-apps.md](p05-apps.md) | `launcher` | 87 | 88 | done/review/review/review/review | Recording-transport/fixture coverage only; “does not mean live HTTP, session, database, or rendered evidence”, unproven for every row (L200) |
| ASSETS (`assets`) | [p05-assets.md](p05-assets.md) | `assets` | 28 | 28 | done/review/review/done/review | “Not proven and owing live proof” vs real gateway/PostgreSQL (L389) |
| CRM (`crm`) | [p05-crm.md](p05-crm.md) | `sales` (part) | 6 | 6 | done/review/review/done/review | “Not proven and requiring live proof” vs real gateway/PostgreSQL (L270) |
| CUSTOMER (`customer`) | [p05-customer.md](p05-customer.md) | `portal`, `booking`, `forms`, `legal-portal` | 26 | 26 | done/review/review/done/review | “Not proven and owing live proof” vs real gateway/PostgreSQL (L320) |
| FINANCE (`finance`) | [p05-finance.md](p05-finance.md) | `finance` | 274 | 274 | done/review/review/done/review | “Not proven and requiring live proof” (L260); cited suite is `FAILED. 68 passed; 1 failed` (L200) |
| IT (`it`) | [p05-it.md](p05-it.md) | `admin` (part) | 55 | 55 | done/review/review/done/review | “Still owed and unproven: a live round trip” vs running server/PostgreSQL (L93) |
| LEARN (`learn`) | [p05-learn.md](p05-learn.md) | `learn` | 25 | 25 | done/review/review/done/review | “No live round trip” exercised vs real gateway/PostgreSQL (L351) |
| LEGAL (`legal`) | [p05-legal.md](p05-legal.md) | `legal` | 78 | 78 | done/review/review/done/review | “Unproven and requiring live proof” vs real gateway/PostgreSQL (L142) |
| MANUFACTURING (`manufacturing`) | [p05-manufacturing.md](p05-manufacturing.md) | `manufacturing` | 31 | 31 | done/review/review/done/review | “Not proven and requiring live proof (live DB proof owed)” (L315) |
| PEOPLE (`people`) | [p05-people.md](p05-people.md) | `people` | 111 | 111 | done/review/review/done/review | “Anything labelled unproven … was not exercised against a live native server or database” (L653–L655) |
| PMS (`pms`) | [p05-pms.md](p05-pms.md) | `pms` | 232 | 232 | done/review/review/done/review | Every cited test uses recording/in-memory mock transports; “none touches PostgreSQL, a live gateway or rendered DOM” (L174) |
| POS (`pos`) | [p05-pos.md](p05-pos.md) | `pos` | 153 | 153 | done/review/review/review/review | “Not proven and requiring live proof” (L336); cited suite is `FAILED. 73 passed; 1 failed` (L285) |
| PROJECTS (`projects`) | [p05-projects.md](p05-projects.md) | `projects` | 21 | 21 | done/review/review/done/review | “Not proven and owing live proof” vs real gateway/PostgreSQL (L286) |
| RECRUIT (`recruit`) | [p05-recruit.md](p05-recruit.md) | `recruit` | 23 | 23 | done/review/review/done/review | “Not proven and owing live proof” vs real gateway/PostgreSQL (L227) |
| SALES (`sales`) | [p05-sales.md](p05-sales.md) | `sales` (part) | 87 | 87 | done/review/review/done/review | “Still owed (unproven)” live round trip to PostgreSQL (L208) |
| SERVICE (`service`) | [p05-service.md](p05-service.md) | `service` | 24 | 24 | done/review/review/done/review | “Still owed and labeled unproven: any live round trip” (L311) |
| SUPPLY (`supply`) | [p05-supply.md](p05-supply.md) | `supply` | 81 | 81 | done/review/review/done/review | “Proves a recording-transport round trip only”; no live server (L317, L313) |
| SUPPORT (`support`) | [p05-support.md](p05-support.md) | `support` | 35 | 35 | done/review/review/done/review | Data round trips proven at “recording transport only” level (L221) |
| **Family subtotal (18)** | 18 docs | 19 apps | **1377** | **1378** | `-01` done 18, `-02` review 18, `-03` review 18, `-04` done 16 + review 2, `-05` review 18 | Live-exercised replacement claimed: 0 of 18 |
| Residual `account` | none | `account` | 17 | 17 | — | No family document; register verified 0, signed-off 0 |
| Residual `core-review` | none | `admin` (part) | 119 | 119 | — | No family document; register verified 0, signed-off 0 |
| **Total** |  | 21 apps | **1513** | **1514** |  | Proven 0 |

Queue totals behind the shorthand: 95 `P05-*` tasks (`done` 34, `review`
56, `in_progress` 1, `planned` 4). `-04` is `review` for exactly 2
families, `APPS` and `POS`, and `done` for the other 16. Exit tasks:
`P05-EXIT-NEXT-MAP` `in_progress`; `P05-EXIT-NEXT-RUNTIME`, `-DEPS`,
`-BUILD`, `-VERIFY` all `planned` (4).

Arithmetic: register family subtotal 1377 + residual 136 = 1513; disk
family subtotal 1378 + residual 136 = 1514. The +1 disk difference sits
entirely in the APPS row.

## 4. Delta against the first census

First census: [p05-exit-runtime-evidence.md](p05-exit-runtime-evidence.md)
at HEAD `6777bc0fd500ca4a67e1f903b418ca71992503be`.

| Measure | First census | This recount | Δ |
| --- | ---: | ---: | ---: |
| Disk files | 1514 (1423 / 50 / 41) | 1514 (1423 / 50 / 41) | 0 |
| Register route cases | 1513 (1423 / 49 / 41) | 1513 (1423 / 49 / 41) | 0 |
| Disk-only paths | 1 (`sso/start/route.ts`) | 1 (same path) | 0 |
| Register-only paths | 0 | 0 | 0 |
| Verified / signed-off (all cases) | 0 / 0 | 0 / 0 | 0 |
| `-01` done / `-02` review / `-03` review | 18 / 18 / 18 | 18 / 18 / 18 | 0 |
| `-04` done / review | 16 / 2 | 16 / 2 | 0 |
| `-05` review | 18 | 18 | 0 |

No legacy page/route/layout file was added or removed between the two
censuses, and no register or queue count moved. The tree changed around
the census (other lanes); the counted legacy surface did not.

## 5. Reproduction

Run in the Foundation container at the pinned HEAD. If a reader runs
cargo, use the same route with `ERPX_BUN_BIN=/usr/local/bin/bun` and
`CARGO_BUILD_JOBS=1` set; never run cargo on the host. This lane ran no
cargo build or test (docs-only recount).

```bash
ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1 docker-compose --context colima-erpx-foundation -f .devcontainer/foundation/compose.yaml exec -T workspace python3 - <<'PY'
import pathlib, collections, csv, json, subprocess
root = pathlib.Path('/workspace/erpx')
print('HEAD', subprocess.check_output(['git','rev-parse','HEAD'], text=True).strip())
disk = []
for appdir in sorted((root/'apps').iterdir()):
    ar = appdir/'src'/'app'
    if not ar.is_dir(): continue
    for p in ar.rglob('*'):
        if p.is_file() and p.name.split('.')[0] in ('page','route','layout'):
            disk.append(str(p.relative_to(root)))
print('disk', len(disk), dict(sorted(collections.Counter(pathlib.Path(p).name for p in disk).items())))
tracked = set(subprocess.check_output(['git','ls-files','--','apps'], text=True).splitlines())
print('tracked', sum(1 for p in disk if p in tracked), 'untracked', sum(1 for p in disk if p not in tracked))
cases = list(csv.DictReader(open(root/'docs/status/foundation/trace/cases.csv')))
route = [r for r in cases if r['source_kind']=='route']
print('cases', len(cases), 'route', len(route),
      'verified', sum(1 for r in cases if r['verification_status']=='verified'),
      'signed', sum(1 for r in cases if r['signoff_status']!='pending_owner_review'))
print('disk-only', sorted(set(disk)-set(r['source_path'] for r in route)))
print('register-only', sorted(set(r['source_path'] for r in route)-set(disk)))
q = json.load(open(root/'docs/status/foundation/queue.json'))
print('queue', len(q['tasks']), dict(sorted(collections.Counter(t['status'] for t in q['tasks']).items())))
PY
```

Family rows in §3 come from the same register grouped by
`review_owner_proposed` (route rows only), intersected with the disk set
above, plus the queue statuses and the cited doc lines read directly from
each `p05-<family>.md` at the pinned HEAD.

## 6. Limits and next step

- Lane assignment for register files is the register's
  `review_owner_proposed`; this lane assigns no owner and infers no
  replacement equivalence. The 1 disk-only file has no register row.
- Replacement status is limited to queue state and each family document's
  own unproven/live-proof statement. Recording-transport coverage claimed
  in a family document is reported as that document's stated level, never
  promoted to live proof by this census.
- Next step for the lead: keep `P05-EXIT-NEXT-RUNTIME` at `planned` and
  retire no file on this evidence; re-run the §5 queries on the clean
  candidate before any deletion, and require the §3 rows to flip from
  doc-stated unproven to register-verified per case first.
