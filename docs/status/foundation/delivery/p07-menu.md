# P07-MENU · AI-built extra menus and forms over schema and synthetic data

Discovery only. This document defines the implementation-ready audit for
[`P07-MENU`](../queue.json) on `codex/erpx-dioxus-foundation`. It builds no
runtime, claims no verification, and changes no contract. Contracts remain
the authority: [extensions.md](../contracts/extensions.md) for scope,
approval, permissions, and billing, and [app.md](../contracts/app.md) for
manifest, installation, and Core-compatibility rules.

- Checkout HEAD confirmed with `git rev-parse HEAD`:
  `9e1f5abb9fbd50ac860b3165845e5126f63ec10d`.
- Queue state at that HEAD: `P07-MENU` is `in_progress` with worker `w-p07`
  and this file as its only resource;
  [`P07-REVIEW`, `P07-BILL`, and `P07-ENT`](../queue.json) are `planned`.
- `p06-link.md` does not exist at this HEAD. Pairing is
  therefore treated only as a boundary in section 5, never as a dependency.
- Owner direction, verbatim in substance: AI may create extra menus, forms,
  and extension data only; product Core stays protected; generation uses
  schema and synthetic data; approval is by impact; authorization is per
  menu, record, and field; providers are BYOK, local inference, and metered
  ERPX AI at cost plus service fee ([GOAL.md](../../../../GOAL.md), approved
  direction and P07 delivery row).

## 1. What exists today, per need

Search method: `rg -i` over the tree excluding `node_modules`, `.next`, and
`target` for `byok`, `extension menu`, `generated menu`, `ai provider`,
`synthetic`, `supplementary`, `MenuDefinition`, and `menu_definition`, then
targeted reads of every hit that builds AI requests. The two menu phrases
return no menu-builder code: `generated menu` matches only POS menu
photographs in investor fixtures, and `MenuDefinition` /
`supplementary_menu` return zero hits under `modules/`, `platform/`,
`products/`, and `apps/`. `synthetic` matches no generation path for forms;
its only agent hit is a synthetic image test string. Everything below is
therefore provider, transport, quota, and billing infrastructure that a
menu builder can reuse, plus the contract that defines the missing builder.

| Need | Exists today | Evidence |
| --- | --- | --- |
| Contract for extra menus | Design complete, runtime not built. Only declarative screens, forms, and separately stored data added to the main menu are allowed; never replace main screens or change core commands. Published menus must work without any provider call. | [extensions.md](../contracts/extensions.md) status line and scope; limits section states runtime and menu builder are not built |
| Menu definition type | None. No `MenuDefinition`, version model, draft/publish state, or server validator for supplementary menus exists in code. | Tree search above, zero hits |
| Impact-based approval | Contract table only: Low presentation-only may be published by a human editor with publish permission; Medium keeps the previous version running until approval; High or prohibited is denied before publishing; Unknown or mixed goes to human review and never auto-publishes. AI may propose, never publish itself. | [extensions.md](../contracts/extensions.md), Approval by Impact |
| Three-level authorization | Contract only: menu, item (row), and field checks together for read, write, and export; never infer one level from another; money fields hidden without money permission even when the item is visible. A related per-field lock, range, and delegation model for HQ-to-branch configuration exists as contract text, but it governs configuration fields, not AI schema disclosure, and must not be conflated with it. | [extensions.md](../contracts/extensions.md), permissions section; [access.md](../contracts/access.md) per-field scope |
| Provider settings and selection | A bounded owner module exists: selection modes `deployment`, `custom`, `disabled`; presets `custom`, `opencode-zen`, `opencode-go`; bearer or no-auth; protocols `chat-completions`, `responses`, `messages`. HTTP ingress has a path table and origin and idempotency contract, but authority, credential sealing, transport, receipts, and audit remain behind a backend trait and fail closed until the A1 runtime is enabled. | `modules/agent/server/src/domain/providers.rs:48-150`; `modules/agent/server/src/public/providers.rs:1-22`; `modules/agent/server/src/adapters/provider_http.rs:1-8` |
| Fail-closed credential and transport stubs | `credential_unavailable` and `transport_unavailable` errors, plus `fail_closed_credentials` and `fail_closed_transport` application wrappers. The PostgreSQL adapter returns these for sealing, opening, and transport when the key service is absent. | `modules/agent/server/src/domain/providers.rs:718-730`; `modules/agent/server/src/application/providers.rs:816-822`; `modules/agent/server/src/adapters/provider_postgres.rs:382-424` |
| Provider snapshot (attempt fence) | `AiProviderSnapshot` freezes company, optional `connection_id`, revision, settings version, model, and text or image kind. `deployment_digest` is absent for BYOK. Settlement re-resolves the snapshot and aborts with a provider-changed error on mismatch, so a queued attempt can never silently run on a different provider. | `modules/agent/server/src/adapters/guided_intake_ports.rs:640-652`, `:720-730`, snapshot guard from `:1066`; `platform/composition/src/executive_generation.rs:429-433`, `:514-518`, `:663-672` |
| BYOK endpoint resolution | One owner path exists: `byok_endpoint` opens the sealed credential only when the deployment ring is supplied and fails closed with `credential_unavailable` otherwise; `AuthMode::None` needs no key. The executive-generation worker deliberately has no BYOK resolver (its B2 note): BYOK and simulation snapshots settle `ProviderUnavailable` without calling, never falling back to the deployment endpoint. | `modules/agent/server/src/adapters/guided_intake_ports.rs:1005-1046`; `platform/composition/src/executive_generation_worker.rs:31-33`, `:383-389` |
| ERPX AI (deployment) path | Deployment selection with a digest, gateway policy gating (platform kill-switch, monthly request limit, monthly spend cap with reservation), and per-Company quota reservation and exactly-once finish. Reservation is denied for ERPX funding when the platform is disabled, the cap would be exceeded, or the request limit is reached; BYOK survives a platform kill-switch. | `modules/agent/server/src/domain/gateway.rs:316-332` and tests `:369-392`; `modules/agent/server/src/domain/quota.rs:1-2`, `:25-42`; `modules/agent/server/src/application/quota.rs:20-43` |
| Local AI | No funding variant and no reachable endpoint. `FundingSource` has only `Erpx` and `Byok`. The base-URL validator requires a public HTTPS hostname containing a dot and rejects `localhost`, IP literals, and hosts ending in `local`, `internal`, `test`, `invalid`, or `example`. The transport DNS predicate likewise rejects loopback, private, and link-local addresses. A same-machine inference server therefore cannot be registered through the existing BYOK custom path today. | `modules/agent/server/src/domain/quota.rs:11-14`; `modules/agent/server/src/domain/providers.rs:182-235`; `modules/agent/server/src/domain/transport.rs:62-77` |
| Transport returning structured output | `AiTransportPorts` trait and `GeneratedJson` result (parsed value plus input and output tokens) exist, with wire shaping, public-address DNS pinning, and bounded timeouts. This is the reusable generation primitive; nothing calls it to build menus. | `modules/agent/server/src/application/transport.rs:52`, `:90-94`; `modules/agent/server/src/domain/transport.rs:62-135`, `:504-513` |
| Simulation and synthetic data | A deterministic simulation double exists for guided intake, and simulation snapshots carry a `simulation:` deployment digest, are excluded from ERPX billing, and must never be sent to a real transport. No synthetic-data generator for menu sample rows exists. | `platform/composition/src/guided_intake.rs:199-201`; `modules/agent/server/src/adapters/guided_intake_ports.rs:637-638`, `:1049-1053`; `platform/composition/src/executive_generation_worker.rs:406-409` |
| Billing facts | Measured Usage, Verified Provider Cost, and Rated Charge are defined terms and are not charges by themselves ([CONTEXT.md](../../../../CONTEXT.md) billing definitions). Gateway types hold provider statements, statement evidence, verified costs, and reconciliation facts, with prompts and credentials excluded from the ledger. Target rating charges ERPX-funded succeeded requests only after complete statement reconciliation, rates them with `rate_target_ai` (verified cost times `100 + markup_percent`, rounded, markup capped at 100), and records BYOK lines at zero ERPX provider amount with reconciliation `not_required`. That zero is a sandbox rating line, not a service-fee definition: the contract explicitly leaves the BYOK and Local service fee undefined and forbids reading it as 0. | `modules/agent/server/src/domain/gateway.rs:239-312`; `modules/billing/server/src/domain/target.rs:1307-1366`; `modules/billing/server/src/domain/target_pricing.rs:188-202`; [extensions.md](../contracts/extensions.md) billing section; [community.md](community.md) Extensions and AI row |
| Core protection primitives | Product manifest rules exist as contract: immutable product ID, owner, version and digest, surfaces, provided and required API majors in an N and N-1 range, permissions and routes, dependent modules, and migration. Installation, enabling, menu visibility, and user permission are four separate states; a rejected version must not open pages or menus; a failed upgrade keeps the enabled version. The fixed app catalogue in code has no dynamic supplementary-menu registry. | [app.md](../contracts/app.md) manifest, compatibility, and installation sections; `platform/contracts/src/apps.ts:5-22` |
| Field suggestions | The term exists and requires explicit human confirmation or rejection item by item, never blanket approval. No menu-field suggestion flow exists. | [CONTEXT.md](../../../../CONTEXT.md) Field Suggestion definition; [extensions.md](../contracts/extensions.md) approval section |

Headline: provider selection, snapshot fencing, transport, quota, gateway
policy, statement types, and sandbox rating all exist for other AI
features. The menu builder itself — definition, schema projection,
generation orchestration, impact classification, three-level enforcement
for supplementary data, rendering, and Local funding — does not exist.

## 2. Gaps in dependency order

Each gap is the smallest change that unblocks the next. File lists are the
lead's disjoint write scopes for implementation lanes; shared composition,
gateway, and catalogue mounts stay with the lead.

### G1 — Declarative menu definition with versions and server validation

Add a `MenuDefinition` value owned by the agent server module: stable ID,
Company scope, title and labels, ordered fields (name, kind, required,
validation, default, audience), storage binding to a separately stored
extension collection, and an immutable version number per draft and per
publication. Validation is server-side on every save and publish, never
client-only. Executable content (`script`, `html`, `css`, `url`, `fetch`,
event handlers, code) is outside the type, so it is unrepresentable rather
than filtered. A definition may reference only approved extension fields;
any reference to a Core screen, Core command, or Core table is a typed
validation error (see I3 and I8).

Files: `modules/agent/server/src/domain/supplementary_menu.rs` (new),
`modules/agent/server/src/application/supplementary_menu.rs` (new),
`modules/agent/server/src/adapters/supplementary_menu_postgres.rs` (new,
own tables only), `modules/agent/server/src/public/supplementary_menu.rs`
(new facade), exports in `modules/agent/server/src/public/mod.rs` and
`modules/agent/server/src/domain/mod.rs`.

### G2 — Schema projection and synthetic payload builder

Add the disclosure boundary the contract requires: from a source schema,
emit only the portion the requesting actor may read per field, default
deny. Locked fields, money fields without money-read permission, and fields
without read permission contribute nothing — no name, description,
structure, or values — even when the field name is visible on screen. Sample
rows come only from a synthetic generator owned by this path: fictional
identities, fictional values, no real record IDs, no copied production
values, each row tagged synthetic. The builder output is the only payload
ever handed to a provider; prompts, errors, and logs downstream receive
that output, never the source schema.

Files: `modules/agent/server/src/domain/schema_projection.rs` (new),
`modules/agent/server/src/domain/synthetic_rows.rs` (new), tests beside
both. Depends on G1 for the target field kinds.

### G3 — Explicit funding on the provider snapshot, including Local

Today funding is derived, not stated: `usage_funding_source` maps a
simulation digest to `simulation`, any `connection_id` to `byok`, any
deployment digest to `erpx`, else `unknown`. A Local connection would be
misclassified as BYOK by that derivation. Add an explicit `funding_source`
(`erpx`, `byok`, `local`, plus the existing non-billable `simulation` and
`unknown` handling) to `AiProviderSnapshot`, populated at resolution time
from the selection mode: deployment selection is `erpx`, a custom
connection is `byok`, an explicitly designated local connection is
`local`. Add `Local` to `FundingSource` in quota, and thread the new value
through gateway reservation (Local passes the platform kill-switch and
spend cap exactly as BYOK does, but stays a distinct billing label),
usage matching, commercial usage unions, and billing measured-evidence
classification (Local is provider-cost `not_required`, like BYOK, with its
own line label). Funding is never inferred from URL reachability.

Files: `modules/agent/server/src/domain/quota.rs`,
`modules/agent/server/src/domain/gateway.rs`,
`modules/agent/server/src/adapters/guided_intake_ports.rs` (snapshot and
`usage_funding_source`), `modules/agent/server/src/domain/transport.rs`
(scope funding), `modules/commercial/server/src/domain/usage.ts`,
`modules/billing/server/src/domain/target.rs`. Depends on nothing; should
land before G4 to G6 so adapters bind to a stated funding.

### G4 — Local endpoint transport behind its own validator

Do not relax the public-HTTPS validator or the public-address DNS
predicate; they are the SSRF guard for remote BYOK. Add a separate local
endpoint path reachable only when the snapshot funding is `local`: the
endpoint must be same-host (loopback literal or an operator-allowlisted
LAN address configured by the machine owner, never a DNS name resolved at
call time), plain HTTP only on that allowlisted address, no redirects, no
credential sealing (a local server needs no key, or uses `AuthMode::None`),
and the same wire protocols and timeouts as remote transport. Any remote
selection whose URL resolves private stays denied by the existing guards.
Contract wording is Local AI on the customer's own machine, so v1 scope is
same-machine; a LAN inference host is a lead decision recorded before any
allowlist widening, not an implementation assumption.

Files: `modules/agent/server/src/domain/providers.rs` (local validator
beside `ai_base_url`, new `ProviderPreset::Local` only if the lead accepts
a preset), `modules/agent/server/src/domain/transport.rs` (local endpoint
facts), `platform/composition/src/agent_ai_transport.rs` (bind the local
transport). Depends on G3.

### G5 — BYOK generation binding for menus

Reuse the existing `byok_endpoint` resolution (sealed credential opened
only with the deployment ring, fail closed otherwise) inside the new menu
generation orchestration. Do not copy the executive worker pattern, which
settles BYOK as unavailable because that worker has no resolver. The menu
path must either resolve the BYOK endpoint exactly as guided intake does
or settle `ProviderUnavailable` without calling; it must never call the
deployment endpoint for a BYOK snapshot.

Files: `modules/agent/server/src/application/supplementary_menu.rs`
(generation use case), `platform/composition/src/agent_ai_transport.rs`
(binding). Depends on G1, G2, G3.

### G6 — ERPX AI generation binding for menus

Bind deployment snapshots through the existing gateway reservation and
Company quota: reserve before the provider call, finish exactly once with
token and unit facts, IDs and counts only. The platform kill-switch,
monthly request limit, and spend cap gate ERPX funding as they do today.
Files: same application use case as G5 plus
`platform/composition/src/agent_ai_gateway.rs` and
`platform/composition/src/agent_ai_providers.rs` mounts (lead-owned).
Depends on G1, G2, G3.

### G7 — Generation orchestration producing drafts only

One use case for all three fundings: build the G2 payload, resolve and
freeze the provider snapshot, reserve quota where applicable, call the
transport once, parse the reply as declarative JSON through the existing
generated-output extraction, validate it against the G1 definition rules,
and store a new draft version. On any failure — provider down, invalid
output, snapshot changed mid-flight, validation rejection — no draft is
published and the currently published version is untouched. AI output is
never applied directly to a live form and never published by the provider
path. Switching the selected provider mid-flight aborts the attempt
(provider-changed settle), matching the existing executive-generation
fence, and the user is told the provider changed; a provider is never
switched silently.

Files: `modules/agent/server/src/application/supplementary_menu.rs`,
`platform/composition/src/` menu generation router and worker (new,
mirroring the guided-intake composition shape; lead owns the mount).
Depends on G2, G4, G5, G6.

### G8 — Impact classification stored with every version

Classify each draft against the version in use before any publish action:
Low (presentation only, with the contract's closed list of no-change
properties), Medium (new field, wider audience, changed read, write, or
export permission), High or prohibited (replaces a main screen, changes a
core command, executable code), Unknown or mixed (anything else, including
classifications the classifier cannot prove). Store impact level, human
decision, actor, and the version that remained in use, per the contract's
evidence requirement. Publishing stays a human action; Low may be
published directly only by a human editor holding publish permission.
Field-value proposals from AI require item-by-item human confirmation or
rejection. This gap supplies the data and decisions; the review experience
and its tests belong to P07-REVIEW (section 5).

Files: `modules/agent/server/src/domain/menu_impact.rs` (new),
`modules/agent/server/src/application/supplementary_menu.rs`. Depends on G1.

### G9 — Published-menu runtime with three-level enforcement

Render the published definition through a generic declarative form
renderer (standalone, in Shell, and in a separate window holding its own
context, per the app contract's surface rules) reading and writing only
the separately stored extension collection. Enforce menu, item, and field
permission server-side on every read, write, and export in every surface:
menu determines visibility, item determines which rows, field determines
read, write, and export per field, independently. The renderer consumes
published definitions only and keeps working when AI is disabled or down.
Disabling a menu blocks its menus and deep links immediately, mirroring
the app contract's disable rule.

Files: renderer placement is a lead decision (generic platform UI, not a
product page); storage and enforcement in
`modules/agent/server/src/adapters/supplementary_menu_postgres.rs` and the
application module from G1. Depends on G1, G8.

### G10 — Billing hooks on the generation path

Emit the billing facts at the orchestration seam, not per screen: one
source-bound Measured Usage observation per provider attempt (Holding,
Company when provable, Branch when provable, provider, model, funding,
feature `menu-generation`, token and unit counts, status), written through
the existing quota and gateway writers that already exclude prompts,
completions, and credentials. Simulation and mock attempts are excluded
from chargeable usage. ERPX-funded attempts become rateable only through
the existing statement path: complete provider statement, reconciliation,
Verified Provider Cost, then Rated Charge from the effective price
revision. No per-request charge is created anywhere in this path (section
4, invariants I9 and I10). The service-fee percentage is read from the
effective price revision by the billing owner; the menu path stores no
price and hardcodes no markup.

Files: `modules/agent/server/src/application/supplementary_menu.rs`
(hook calls), existing quota and gateway writers unchanged. Depends on G3,
G7. Pricing semantics themselves are P07-BILL scope.

### G11 — Protected-Core enforcement points

Four server-side points, all testable: (1) definition validation rejects
any binding to a Core screen, command, or table namespace, and any
executable content, before storage; (2) storage writes only to the
extension collection, through the owner adapter, never through a Core
command port; (3) publish re-validates the exact stored version and
records the decision from G8; (4) an install and publish check proves the
Core manifest and command catalogue are byte-identical before and after,
in the spirit of the app contract's host-hash evidence for added products.
Rejection at any point leaves the published version and all Core data
untouched and reports a reason without disclosing secrets.

Files: G1 validator and adapter; evidence test in the agent owner test
tree. Depends on G1, G7, G9.

### G12 — Cross-provider conformance evidence

Run one fixed scenario (a fictitious shift-record style form, per the
contract's allowed cases) through deterministic doubles for BYOK, Local,
and ERPX AI using identical G2 payloads: each funding produces a valid
draft, a denied unpermitted-field attempt, and a provider-failure attempt
that leaves the published version serving. Record definition version,
impact, human decision, funding channel, and usage facts per run. This is
the evidence P07-MENU closes on; review and billing verdicts stay with
their own tasks.

Files: owner tests under `modules/agent/server/` and integration tests
under `tests/integration/agent/`. Depends on G4 to G11.

## 3. Provider abstraction for menu generation

One generation use case (G7) over three fundings. The snapshot frozen at
attempt start is the only provider fact the attempt may use; composition
binds the transport per funding, and settlement re-resolves and compares
the snapshot before recording usage, exactly as executive generation does
today. Seeing schema on screen is never treated as per-field permission
anywhere below.

| Funding | Snapshot facts | Credential | Who pays the provider | ERPX gate |
| --- | --- | --- | --- | --- |
| BYOK | `connection_id` set, revision fenced, funding `byok` (G3) | Sealed per-Company credential opened only with the deployment ring; `AuthMode::None` needs none; fail closed when no ring | Customer, directly | None from the gateway policy: BYOK remains allowed when the platform kill-switch is off, subject to Company quota |
| Local | `connection_id` set with local designation, funding `local` (G3) | None required; same-host endpoint only (G4) | Nobody externally; the customer's own machine | None from the gateway policy, as BYOK; no statement can ever exist |
| ERPX AI | Deployment selection, `deployment_digest` set, funding `erpx` | Deployment credential held by composition, never persisted in the snapshot | ERPX first, statement-reconciled later | Platform enabled, monthly request limit, and monthly spend cap with reservation all required before the call |

Common port shape, reusing existing types rather than inventing new ones:
the use case builds a `GeneratedJson`-shaped request (messages over the G2
payload, model from the snapshot), calls the transport port once, and
receives parsed JSON plus input and output token counts
(`modules/agent/server/src/application/transport.rs:52`, `:90-94`). The
reply is accepted only as a declarative definition document (G1); free
text, HTML, or code in the reply is an invalid proposal, never rendered.
Protocols (`chat-completions`, `responses`, `messages`) and model
selection stay as the existing preset and revision machinery defines them.

## 4. Testable invariants

Each invariant is written so a unit or integration test can falsify it.
References are to the contract clauses they implement.

- **I1 Disclosure.** For any actor, the serialized provider payload
  contains only fields with read permission that are neither locked nor
  money fields without money-read permission. Test: a source schema with
  one locked field, one money field, and one readable field yields a
  payload containing only the readable field's permitted structure; the
  other names and descriptions appear nowhere in payload, prompt, error,
  or log capture ([extensions.md](../contracts/extensions.md) scope).
- **I2 Synthetic only.** Every sample row in the payload is produced by
  the synthetic generator, carries fictional values, and contains no real
  record identifier. Test: payload rows match the generator's synthetic
  marker and ID pattern, and a source record ID planted in the source
  schema cannot appear in the payload.
- **I3 Server validation, no executable content.** A definition containing
  executable keys or a Core binding is rejected server-side even when
  submitted by a client that validated it. Test: craft definitions with
  script, HTML, URL, or fetch fields, with a main-screen replacement, and
  with a core-command change; all three are denied before drafting
  ([extensions.md](../contracts/extensions.md) scope and denied cases).
- **I4 Drafts only.** Generation never publishes, never edits the live
  version, and never applies field values without item-by-item human
  confirmation. Test: after a successful generation, the published version
  pointer and its content are unchanged; after a provider failure, no new
  version exists at all ([extensions.md](../contracts/extensions.md)
  approval section).
- **I5 Impact outcomes.** Low is publishable only by a human holding
  publish permission; Medium leaves the previous version serving until a
  human approval is recorded; High is denied before publishing; Unknown or
  mixed is routed to human review and is never auto-published or silently
  dropped. Test: one fixture per level asserting the published pointer
  before and after, plus the stored impact and decision
  ([extensions.md](../contracts/extensions.md) approval table).
- **I6 Three-level authorization.** Menu visibility, item (row) access,
  and field read, write, and export are checked independently on every
  channel and surface. Test: an actor with item access but without a field
  grant cannot read, write, or export that field, and a money field is
  invisible, uncopyable, and unexportable to an actor without money
  permission who can still see the item
  ([extensions.md](../contracts/extensions.md) permissions section).
- **I7 Published without AI.** A published menu renders and completes
  submissions with AI disabled, with the provider down, and with the ERPX
  AI channel unused. Test: publish, then disable selection and stop the
  transport double; reads and writes still succeed
  ([extensions.md](../contracts/extensions.md) scope and allowed cases).
- **I8 Protected Core.** Generating, publishing, disabling, and
  uninstalling a supplementary menu leaves the Core manifest, the Core
  command catalogue, Core screens, and Core tables byte-identical, and
  writes extension rows only to the separate collection. Test: hash the
  manifest and catalogue and count Core table changes across one full
  lifecycle; both unchanged, extension collection changed only as intended
  ([app.md](../contracts/app.md) installation section;
  [extensions.md](../contracts/extensions.md) limits).
- **I9 Billing facts, never per-request charges.** Each provider attempt
  writes at most one source-bound Measured Usage observation carrying
  funding, provider, model, feature, counts, and status, and never prompt,
  completion, credential, or real field values. Simulation and mock
  attempts create no chargeable usage. BYOK and Local attempts create no
  Verified Provider Cost and no statement reconciliation obligation. An
  ERPX attempt becomes rateable only after a complete provider statement
  reconciles; the Rated Charge is the effective price revision applied to
  complete Measured Usage and Verified Provider Cost, and is not an
  invoice. No successful request produces a charge by itself. Test: drive
  one attempt per funding through the billing read and assert the line
  classification, the absence of prompt and credential material in stored
  rows, and that an unreconciled ERPX attempt rates to price-unavailable,
  never to an amount ([CONTEXT.md](../../../../CONTEXT.md) Measured Usage,
  Verified Provider Cost, and Rated Charge;
  [extensions.md](../contracts/extensions.md) billing section).
- **I10 No silent provider switch.** Changing the selected provider does
  not redirect a queued or in-flight attempt: the attempt settles as
  unavailable and the user starts a new generation on the new snapshot.
  Test: change selection between snapshot freeze and settlement; assert no
  provider call was made on the new endpoint and no usage row carries the
  new funding for the old attempt ([extensions.md](../contracts/extensions.md)
  billing section, final sentence; existing fence in
  `platform/composition/src/executive_generation.rs:514-518`).
- **I11 Local stays local.** A Local attempt reaches only the allowlisted
  same-host endpoint configured for Local funding; a BYOK or deployment
  URL that is loopback, private, or name-resolved at call time is rejected
  by the existing public-address guards. Test: Local snapshot against a
  loopback double succeeds; the same URL under BYOK funding is denied
  before any connection (G4;
  `modules/agent/server/src/domain/transport.rs:77`).

## 5. Community and Enterprise boundary, and handoffs

Boundary, from the approved split: Community stays in this monorepo and
Enterprise stays in a separate repository that calls only the public
Community API with no reverse dependency; a single-app installation never
implicitly pulls Enterprise material. For AI specifically, BYOK and Local
providers sit on the Community side; ERPX AI, where ERPX pays the provider
first and any charge is a Rated Charge after full statement
reconciliation, sits on the Enterprise side
([community.md](community.md) scope table;
[app.md](../contracts/app.md) limitations; [GOAL.md](../../../../GOAL.md)
approved direction). The menu builder, definition store, schema
projection, synthetic generator, renderer, and BYOK and Local bindings
therefore land in Community code in this checkout. The deployment
credential, statement ingestion, reconciliation verdict, and price
revision application are reached only through existing public billing and
gateway ports; no private Enterprise implementation is copied into this
repository, and P07-MENU closes without defining any price, markup, or
service fee (I9).

Handoffs, one per planned sibling task:

- **To P07-REVIEW** (impact checks and the three permission levels): the
  G1 version model, the G8 classifier outputs and stored decisions, and
  the G9 enforcement points, with I5 and I6 as its acceptance tests. REVIEW
  owns the approval experience and proves Medium keeps the prior version
  serving, Low reaches only a human publisher, and Unknown never
  auto-publishes.
- **To P07-BILL** (auditable cost-plus-fee charges in the mock system):
  the G3 funding values, the G10 usage hook, and I9 and I10. BILL owns the
  price revision source, the statement reconciliation cycle, and the
  verdict on whether the BYOK and Local service fee is defined at all; the
  existing sandbox rating (`rate_target_ai`, markup from the assigned
  price row) is evidence of mechanism only and must not be read as the
  production fee, which the contract leaves undefined.
- **To P07-ENT** (central commands by app, module, and field): the I8
  Core-protection points, the funding split above, and the app contract's
  four separate states (install, enable, menu visibility, user permission).
  ENT owns the per-app, per-module, per-field permission separation between
  Community and Enterprise and proves no central command reaches a
  supplementary menu except through an approved extension field.
- **Pairing boundary (no handoff yet).** `p06-link.md` is absent at this
  HEAD and P06-LINK is still in progress elsewhere. Nothing here depends
  on it: v1 supplementary data is same-Company, separately stored data
  ([extensions.md](../contracts/extensions.md) limits). Any future binding
  of a supplementary menu to records of a paired or linked Company is
  cross-company work, which the scope table places on the Enterprise side
  even on a shared database ([community.md](community.md) cross-app row),
  and must be designed with P06-LINK and P07-ENT before implementation.

## 6. Risks and open decisions for the lead

- **Local same-machine versus LAN.** The contract says the customer's own
  machine; G4 scopes v1 to same-host. Widening to an operator LAN host
  changes the SSRF analysis and needs an explicit lead decision and its
  own tests before any allowlist change.
- **Funding string spread.** Funding values are stringly typed across
  quota, gateway, guided intake ports, commercial usage, and billing. G3
  must update every classification site in one change or Local rows will
  silently fall into `unknown` and hold billing periods open.
- **Renderer ownership.** No generic declarative form renderer was found
  for company-defined forms. G9 placement (platform UI versus a product)
  is a lead architecture decision; the invariant set does not depend on
  the answer, but the write scope does.
- **Sandbox price versus contract silence.** The sandbox target price
  carries an AI markup percent and the pricing hypothesis describes
  statement-reconciled cost plus 10 percent for Sandbox only. The
  extensions contract defines no fee and forbids reading BYOK or Local as
  zero. Implementations must parameterize the fee from the effective
  price revision and must not hardcode the sandbox figure into the menu
  path; P07-BILL owns the production definition.
- **BYOK resolver asymmetry.** Guided intake can resolve BYOK endpoints;
  the executive worker cannot and settles unavailable. G7 must pick one
  behavior per path deliberately (resolve exactly as guided intake does,
  or settle unavailable) and test that the deployment endpoint is never
  called for a BYOK snapshot either way.

Next implementation command after lead review: claim G1 and G3 as the
first disjoint lanes (definition types and funding snapshot), then G2.
No runtime claim is made by this document.



## Lead decision (2026-12-16)

Local AI means same-machine loopback endpoints only in Community; any LAN-reachable Local endpoint needs the SSRF allowlist review named in the risks before widening. Funding (`Local` alongside BYOK/ERPX AI) lands atomically on the snapshot type (G3) before any generation lane ships, and draft-only generation (G7) never calls a deployment endpoint for a BYOK snapshot.

## Implementation addendum: REVIEW composition + persistence (2026-12-17, v2.3 lead session)

Landed: G8 pure impact classifier and G9 pure publish gate (domain/application, `menu_impact.rs`, `gate_menu_publish`); composed `publish_menu_definition` over a new `SupplementaryMenuPorts` port (no store existed — port mirrors `CompanyQuotaPorts`; denied persists nothing, requires-review lands pending with the full gate record, allowed persists published + assessment); migration `1108_supplementary_menus.sql` (published definitions, pending-review rows with gate JSON, append-only assessment records) and `PgSupplementaryMenu` Postgres adapter (transaction-required, per-menu advisory lock, save_published clears pending review); DB proof in dest lane (`agent.rust-supplementary-menu-postgres`) covering bootstrap denials, bootstrap persist with `unknown`/`initial-publication-no-baseline` assessment at published_version 0, diff-path allow/deny/review by re-read. Lead bootstrap policy: a menu with no published version has no diff baseline, so first publication is a separate human operation (`publish_initial_menu_definition`) requiring PublishApproved + publish permission + recorded actor, recorded at impact `Unknown` with reason `initial-publication-no-baseline`; the diff path keeps failing closed without a baseline.

Still owed on P07-REVIEW: G10 menu-generation usage hook, G11 real approved-field registry replacing caller-supplied sets, a canonical menu-publish permission id in the catalog (composition derives `has_publish_permission=false` fail-closed until one exists), and the REVIEW approval experience itself (no editor UI exists under `modules/agent/ui/` today). Host lib 148 tests green; dest-lane DB proof green (1 test, 1.89s).

Update (same session): in-crate HTTP publish surface landed (`supplementary_menu_http.rs`, mirroring `owner_write_http`: exact Host/slug targets, Origin + Idempotency-Key, actor/company derived server-side from gateway context headers, client-forged actor/company/permission body fields rejected; 151 crate tests host-run because the Docker daemon was briefly unavailable, container re-verified at integration) and the lead mounted it in composition (`agent_supplementary_menu.rs` backend with `PgSupplementaryMenu` inside the caller's `PgUnitOfWork`, merged beside `agent_owner_write_router` in `private_development_api.rs`; approved-extension-field set passed empty fail-closed pending G11). The endpoint is reachable and deny paths are live; no publish can succeed until G11 supplies approved fields and a publish-permission id exists.

Update 2 (same session): `agent.menu.publish` is registered in the canonical catalog (entry 201, module `agent`, risk `privileged`, availability `live`; lead narrowed the declaring lane's calendar-mirrored roles to `[holding_owner, it_admin]` per the `ai.manage` precedent and regenerated the mirror — `generate-permission-contracts --check` clean), and composition now derives `has_publish_permission` from the `x-erpx-context-permissions` header (comma-split membership, missing/duplicate fails closed) instead of the hardcoded `false`. Approved-extension-field supply remains the open G11 wiring point (empty set, fail-closed).

Addendum — 2026-12-19 (Ember lead G9 placement decision): option (a) Dioxus, placed as a new product crate `products/agent/ui-dioxus` (the established products/*/ui-dioxus pattern), NOT under `modules/agent/ui` (TS `@erpx/agent-ui` package remains the workplace presenter surface until retirement). The lead registers the workspace member and composition/gateway mount after the writer lane lands the crate files. The TS governance console stays retained; no TS editor is built.

Addendum — 2026-12-19 (Ember lead G11 approved-field decision): the v1 approved extension fields are `shift.note`, `shift.hours`, `shift.amount`, `shift.reviewed`, and `shift.starts_on`, funding-agnostic and config-scoped per `(holding_slug, company_id)`. Registry home is the existing `supplementaryMenuExtensionFields` config document on the private development API configuration (parsed fail-closed into `supplementary_menu_approved()` in `private_development_api.rs`, mounted into `SupplementaryMenuBackend` and menu generation); there is no separate registry table or code constant. Test-local vocabularies (`shift.extra`, `shift.locked`, `shift.cost`, `shift.audit`, `menu.*`) are excluded from the approved set. Money permissions for `shift.amount` remain header-only and inert fail-closed (`agent.menu.money.read`/`export`/`write` gates in composition); the catalogue decision for money fields is deferred and no publish path gains money access from this record. Operator example with the dev-topology scopes (`h001`/`acme-co`, `h001`/`co-1`, `h002`/`northstar-co`, `h003`/`erpx-co`, `h003`/`erpx-dev`): [`g11-approved-fields.example.json`](g11-approved-fields.example.json); copy its `supplementaryMenuExtensionFields` value into the private API config document. The `h004`/`ezze-co` host scope is intentionally absent: the container dev topology registers only `h001`–`h003`, and the parser rejects unregistered holding ids, so a host operator adds that scope only where `h004` is registered.
