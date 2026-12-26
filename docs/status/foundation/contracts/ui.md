# P02-UI · Stunning-Level Horizon + Pulse for Dioxus Blitz Web, Fallback Web DOM, and macOS

**Contract owner** The design system in `platform/ui/` together with product UI owners in `products/<product>/ui/` and `modules/<owner>/ui/`; the Dioxus Shell screen lives in `platform/ui/src/foundation.rs`; `platform/workplace/` and `platform/front/` hold TypeScript Shell/storefront surfaces per [architecture.md](../architecture.md). The Foundation coordinator accepts the shared contract. Status `done` in [queue.json](../queue.json) means this design contract is complete; it does not certify runtime behavior that has not yet been built.

## Principle: Redesign from User Tasks, Do Not Copy Next Screens

The unit of migration is one capability, such as searching a receipt and requesting a refund, not one file per page. Use [inventory/routes.csv](../inventory/routes.csv) only to check legacy entry points and missed external links. Never use the Next page count as the target page count or a pass criterion. One new page may combine several tasks, and one task may accept several entry points. Each feature must record its goal, user, role, successful outcome, prohibitions, intended improvements, and legacy entry versus Dioxus destination.

Horizon provides the service character and contextual imagery without obscuring numbers; Pulse provides type, spacing, Tiles, tables, navigation, focus, and motion. Every surface, from landing and sign-in to company selection, business work, and loading, empty, error, and offline states, uses the same visual language. The same business screens must open standalone, in the Shell, and in separate windows, with platform differences kept behind adapters only.

## Permitted Cases That Must Succeed

| ID | Concrete case | Required visible outcome |
| --- | --- | --- |
| A1 | Landing page and overview for an authorized role | Role-based Tiles and the urgent-work Inbox show key numbers, next steps, and last-known time from first view, preserving user-set values within existing permissions |
| A2 | POS, account tables, and data-dense work on Blitz Web and macOS | Type, spacing, and number alignment read quickly; the selected row and totals are clear; Horizon imagery does not crowd the workspace |
| A3 | Long forms and approval forms opened from the current page | Opens as a right-side panel with fixed header and scrolling body, full-width on narrow screens; page-specific forms use full-page inline layout; the eye moves from data to review to the primary action |
| A4 | Open the same work standalone, in the Shell, in separate windows, and via a valid deep link | Task, data, and permissions match; Shell chrome can surround it without changing task steps; window-specific drafts do not bleed across windows or companies |
| A5 | Detach to a separate window succeeds or fails; keyboard search, paste, and Thai IME input | Drafts are not lost; focus returns to the original field or a clearly indicated point; primary tasks complete without hover or motion |
| A6 | Test at 360, 768, and 1,440 CSS px and resize live during work | Layout reflows with Inbox below Tiles on narrow screens; primary actions and selected rows remain visible; focus and data positions do not jump |

## Prohibited Cases and How to Handle Them

| ID | Prohibition | Required alternative |
| --- | --- | --- |
| D1 | Never require motion, hover, or mouse drag to complete primary work | Provide keyboard routes and explicit commands; respect reduced-motion mode and still show complete status |
| D2 | Never use stale results from another window to confirm totals, permissions, or success in place of the data owner | Show awaiting-result state with last-checked time; let the verification task query the owner with the original ID and update status once confirmed |
| D3 | Never resend a write command when switching renderers or networks fail | Keep the original command ID, prevent resubmission, and do not reconfirm totals without knowing the result |
| D4 | Never let decorative imagery obscure numbers, totals, errors, or primary actions | Reduce or remove Horizon imagery while keeping work fully readable and completable |
| D5 | Never copy Next screen structure one-to-one or count pages as a pass criterion | Design from task intent, reduce steps and duplicate entry, and record the reason for each change |
| D6 | Never let the UI call another owner's database or server code directly | The UI calls only through contracts and clients; business rules and approvals always remain on the owner's server |

## Stunning-Level Visual Acceptance Matrix

The reviewer compares the overall result against the chosen Horizon + Pulse prototype and completes primary tasks end to end. Fail the review if temporary components remain, text is clipped, primary actions are missing, or motion is mistimed.

| Screen group | Shared visual criterion | Blitz Web | macOS |
| --- | --- | --- | --- |
| Landing and overview | Key numbers, urgent work, and next steps visible from first view | Number-to-pending-work order without scrolling to find primary actions | After window resize, Tiles and Inbox order stays fixed and task rows are not clipped |
| POS and dense tables | Fast to read; selected row and totals stand out; imagery does not crowd work | Numbers align consistently; headers and totals stay visible during scroll | Enlarged type does not overlap totals or primary buttons |
| Forms and approvals | Eye moves from review data to primary action; long forms use a right-side panel | Full-width on narrow screens; fixed header; errors sit next to the field to fix | After detaching, the draft remains and focus can return to the error field |
| Core, Account, Shell, Customer, and add-ons | One standard from sign-in through loading, empty, error, offline, and resume states | A valid deep link enters the Shell with unchanged steps | Standalone or detached windows keep company and permissions aligned with the work |
| Motion | Immediate response to press; details open from the selected item; return to the original position | Reduced-motion mode still shows complete status and focus | Resizing during motion does not lose focus position |

## Responsive and Interaction Rules

- Test at 360, 768, and 1,440 CSS px and resize live during work on both Blitz Web and macOS
- On narrow screens place Inbox below Tiles and keep primary actions visible; long forms open in a right-side panel at full narrow-screen width
- Check Thai IME, keyboard search, paste, long text, and enlarged type
- Check keyboard focus, zoom, color contrast, and loading, empty, error, and offline states without relying on color alone
- Device-specific capabilities such as files, printing, and macOS notifications sit behind adapters in `platform/runtime/ui/`; business screens must not bind to them directly

## Evidence Required for Acceptance Review

- At P02 level, submit canonical examples of key screens against the chosen Horizon + Pulse prototype, with task intent, improvements, and unproven limits recorded
- Submit screenshots from the real app and short clips of primary tasks on Blitz Web, fallback Web DOM, and macOS, comparing narrow and wide screens, with success, rejection, error, and resume outcomes split by window size and input method
- Compare identical data, role, window size, and business state across standalone, hosted, and detached views, with surrounding Shell chrome as a stated acceptance point
- Runtime evidence references P03-RENDER, P04-SHELL, and steps 03–04 review for each product; never cite P02 results in place of those

## Limits of P02

- This issue is a design contract only. P02 complete means design complete; it does not certify that the renderer, file structure, or Blitz, fallback Web DOM, and macOS behavior actually work. That verification starts at P03
- Examples use fictional data; they show no real customer data and do not replace cross-company permission tests or tests against the real data owner
- File-size, load-time, and beauty-score numbers remain unset until measured and observed from a working prototype. Window sizes 360, 768, and 1,440 CSS px are starting review sizes, not permanent pass criteria; adjust them after measuring a real prototype
- Fallback Web DOM must pass the same scenarios and criteria as Blitz, including prohibition D3 and the visual/motion matrix above, per [architecture.md](../architecture.md) and ADR-059. Do not choose the Web renderer before fallback review completes. P02 has no runtime evidence; real evidence starts at P03-RENDER
- Enterprise work in the private repository is out of scope and must be called only through the Community public contract

## Start-surface convergence (lead decision 2026-12-16)

The TypeScript holding home remains the gated entry; the Dioxus screen owns holding context, role Tiles, Inbox, deep links and start-page choice. All other home journeys stay in TypeScript and retire journey-by-journey under P05-EXIT-NEXT (see the retained-journey ledger in [p05-exit-next.md](../delivery/p05-exit-next.md) §6 and [p04-shell-convergence.md](../delivery/p04-shell-convergence.md) §5). During transition both surfaces must show the same company/branch label (`workspace_label` joins company, role, and branch from the held work context). The landed mechanism in code is `live_context()`/`context_from_env` with `HttpInbox.with_context` and `fetch_work_context`, and `workspace_label` itself; live two-surface parity on a gateway-mounted bundle remains unproven.

Completion-semantics decision (lead, 2026-12-17, P04-READY L0(c)): inbox task completion in the Dioxus screen denotes read-state only and is labelled honestly as read (button `Mark read` / `Read`, confirmation `Task read`); it is not percent-complete and not owner task completion, which stays with the owning domain APIs. No payload change: the existing state command continues to carry read-state. The three labels already read as-is in `platform/ui/src/foundation.rs`.
