# P05-EXIT-NEXT-RUNTIME evidence

Lane: `P05-EXIT-NEXT-RUNTIME` (inventory)
HEAD: `6777bc0fd500ca4a67e1f903b378ca71992503be`
Sources: [cases.csv](../trace/cases.csv), [queue.json](../queue.json), family docs `p05-<family>.md` (18 files in this directory)

Definitions used for every count below:

- Active Next.js/React runtime reference: [cases.csv](../trace/cases.csv) row with `source_kind=route`; `source_path` under `apps/<legacy_app>/src/app/`; `file_kind` in `page.tsx`, `route.ts`, `layout.tsx`.
- Tested replacement (register): [cases.csv](../trace/cases.csv) row with `verification_status=verified`. Signed-off: `signoff_status` not equal to `pending_owner_review`.
- Slice suite column: largest `N passed; 0 failed` test-result line cited in the family doc. Live-proof replacement claimed: family doc states a Dioxus replacement exercised against the live gateway/PostgreSQL.

## Totals

| Measure | Count |
| --- | ---: |
| Cases in [cases.csv](../trace/cases.csv) | 1681 |
| `source_kind=route` | 1513 |
| `source_kind=background_candidate` | 168 |
| Distinct `legacy_app` values (`source_kind=route`) | 21 |
| Register-verified replacements (`source_kind=route`) | 0 |
| Register-verified replacements (all cases) | 0 |
| Signed-off cases (all cases) | 0 |
| Families with a cited slice suite (`N passed; 0 failed`, N>0) | 18 of 18 |
| Families with any verified case | 0 of 18 |
| Families with a live-proof replacement claimed | 0 of 18 |

## Route census by file kind

| `file_kind` (`source_kind=route`) | Count |
| --- | ---: |
| `page.tsx` | 1423 |
| `route.ts` | 49 |
| `layout.tsx` | 41 |
| Total | 1513 |

| Register scope | `page.tsx` | `route.ts` | `layout.tsx` | Total |
| --- | ---: | ---: | ---: | ---: |
| [cases.csv](../trace/cases.csv) `source_kind=route` | 1423 | 49 | 41 | 1513 |
| [cases.csv](../trace/cases.csv) all rows | 1431 | 49 | 41 | 1521 |
| Disk `apps/*/src/app` census at HEAD | 1423 | 50 | 41 | 1514 |

Disk minus register (`source_kind=route`): `page.tsx` 0, `route.ts` +1, `layout.tsx` 0, total +1. Disk-only path: `apps/launcher/src/app/sso/start/route.ts` (1).
All-rows `page.tsx` minus route `page.tsx`: +8 (background-candidate rows).

## Route census by legacy app

| `legacy_app` | `page.tsx` | `route.ts` | `layout.tsx` | Total |
| --- | ---: | ---: | ---: | ---: |
| `finance` | 270 | 2 | 2 | 274 |
| `pms` | 221 | 8 | 3 | 232 |
| `admin` | 169 | 2 | 3 | 174 |
| `pos` | 142 | 8 | 3 | 153 |
| `people` | 107 | 2 | 2 | 111 |
| `sales` | 89 | 2 | 2 | 93 |
| `launcher` | 83 | 2 | 2 | 87 |
| `supply` | 77 | 2 | 2 | 81 |
| `legal` | 74 | 2 | 2 | 78 |
| `support` | 31 | 2 | 2 | 35 |
| `manufacturing` | 27 | 2 | 2 | 31 |
| `assets` | 24 | 2 | 2 | 28 |
| `learn` | 21 | 2 | 2 | 25 |
| `service` | 20 | 2 | 2 | 24 |
| `recruit` | 19 | 2 | 2 | 23 |
| `projects` | 17 | 2 | 2 | 21 |
| `account` | 13 | 3 | 1 | 17 |
| `portal` | 6 | 1 | 1 | 8 |
| `booking` | 5 | 0 | 2 | 7 |
| `legal-portal` | 5 | 1 | 1 | 7 |
| `forms` | 3 | 0 | 1 | 4 |
| Total | 1423 | 49 | 41 | 1513 |

`source_path` prefix `apps/<legacy_app>/src/app/` matched on 1513 of 1513 route rows; mismatches 0.

## Route census by semantic action

| `semantic_action` (`source_kind=route`) | Count |
| --- | ---: |
| `detail_view` | 933 |
| `list_or_index_view` | 425 |
| `settings_view` | 59 |
| `api_route_handler` | 49 |
| `layout_shell` | 41 |
| `create_view` | 6 |
| Total | 1513 |

## Verification state

| Scope | `verification_status=verified` | `verification_status=not_verified` | `signoff_status=pending_owner_review` | `permission_status=pending_owner_review` |
| --- | ---: | ---: | ---: | ---: |
| `source_kind=route` | 0 | 1513 | 1513 | 1513 |
| All cases | 0 | 1681 | 1681 | 1681 |

## Per-family totals

Route cases counted by `review_owner_proposed` in [cases.csv](../trace/cases.csv) (`source_kind=route`).

| Family | Doc | Route cases | Verified | Signed-off | Slice suite max passed | Live-proof replacement claimed |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| APPS | [p05-apps.md](p05-apps.md) | 87 | 0 | 0 | 19 | 0 |
| ASSETS | [p05-assets.md](p05-assets.md) | 28 | 0 | 0 | 22 | 0 |
| CRM | [p05-crm.md](p05-crm.md) | 6 | 0 | 0 | 35 | 0 |
| CUSTOMER | [p05-customer.md](p05-customer.md) | 26 | 0 | 0 | 18 | 0 |
| FINANCE | [p05-finance.md](p05-finance.md) | 274 | 0 | 0 | 26 | 0 |
| IT | [p05-it.md](p05-it.md) | 55 | 0 | 0 | 24 | 0 |
| LEARN | [p05-learn.md](p05-learn.md) | 25 | 0 | 0 | 24 | 0 |
| LEGAL | [p05-legal.md](p05-legal.md) | 78 | 0 | 0 | 21 | 0 |
| MANUFACTURING | [p05-manufacturing.md](p05-manufacturing.md) | 31 | 0 | 0 | 20 | 0 |
| PEOPLE | [p05-people.md](p05-people.md) | 111 | 0 | 0 | 27 | 0 |
| PMS | [p05-pms.md](p05-pms.md) | 232 | 0 | 0 | 23 | 0 |
| POS | [p05-pos.md](p05-pos.md) | 153 | 0 | 0 | 21 | 0 |
| PROJECTS | [p05-projects.md](p05-projects.md) | 21 | 0 | 0 | 22 | 0 |
| RECRUIT | [p05-recruit.md](p05-recruit.md) | 23 | 0 | 0 | 21 | 0 |
| SALES | [p05-sales.md](p05-sales.md) | 87 | 0 | 0 | 19 | 0 |
| SERVICE | [p05-service.md](p05-service.md) | 24 | 0 | 0 | 21 | 0 |
| SUPPLY | [p05-supply.md](p05-supply.md) | 81 | 0 | 0 | 21 | 0 |
| SUPPORT | [p05-support.md](p05-support.md) | 35 | 0 | 0 | 22 | 0 |
| Family subtotal (18) |  | 1377 | 0 | 0 | 406 | 0 |
| No family doc (`core-review` 119 + `account` 17) | none | 136 | 0 | 0 | — | — |
| Total (`source_kind=route`) |  | 1513 | 0 | 0 |  |  |

App-to-lane splits in the route census: `admin` 174 = `it` 55 + `core-review` 119; `sales` 93 = `sales` 87 + `crm` 6; `launcher` 87 = `apps` 87; `portal` 8 + `booking` 7 + `forms` 4 + `legal-portal` 7 = `customer` 26.

## Queue P05 totals

| Group | `done` | `review` | `in_progress` | `planned` |
| --- | ---: | ---: | ---: | ---: |
| `P05-*-01` (18 families) | 18 | 0 | 0 | 0 |
| `P05-*-02` (18 families) | 0 | 18 | 0 | 0 |
| `P05-*-03` (18 families) | 0 | 18 | 0 | 0 |
| `P05-*-04` (18 families) | 16 | 2 | 0 | 0 |
| `P05-*-05` (18 families) | 0 | 18 | 0 | 0 |
| `P05-EXIT-NEXT-MAP` | 0 | 0 | 1 | 0 |
| `P05-EXIT-NEXT-RUNTIME`, `P05-EXIT-NEXT-DEPS`, `P05-EXIT-NEXT-BUILD`, `P05-EXIT-NEXT-VERIFY` | 0 | 0 | 0 | 4 |
| Total (95 tasks) | 34 | 56 | 1 | 4 |
