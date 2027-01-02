# Shell panel vs standalone launcher coverage — static census

Worker evidence lane. Static source census only. No code edited. No runtime,
render, permission, or navigation behaviour is proven by this file.

Sources read in the working tree at HEAD `a9ff7fe501e28a20796d0f03b418a403ce705b91`
(`codex/erpx-dioxus-foundation`):

- Shell: `platform/ui/src/foundation.rs` (10375 lines). Panels mount in `screen()`
  at lines 6031-6089; each panel is gated by a `*_active` helper (lines 415-575).
  When no panel is on, the section at line 6089 shows the Inbox instead.
- Standalone: `apps/launcher/src/*.rs`. Product set is `select::Product`
  (`apps/launcher/src/select.rs:2-21`, 18 products), dispatched by `root()` in
  `apps/launcher/src/main.rs:230-251`. With no product selected, `ProductRoot`
  (`main.rs:202-212`) renders the Shell `FoundationScreen`.
- `apps/launcher/src/catalog.rs` and `apps/launcher/src/select.rs` define no
  product screens and are excluded from screen counts.

Working-tree note: `platform/ui/src/foundation.rs` was already modified versus
HEAD when read (external WIP preserved by this lane). Counts describe the tree
as read, not a clean checkout.

## Counting rules

- Shell count: distinct `erpx_<product>_product_ui::*` screen components invoked
  by the `*Panel` function. Thin panels call components directly. Switched
  panels call `*View` wrappers; each wrapper forwards to one product component.
- Standalone count: distinct product components invoked by the launcher `*View`
  functions, plus two separately reported numbers — `Screen` tabs
  (`fn all() -> [Screen; N]`) and view functions — because they differ for Legal.
- Overlap is crate-aware and exact-name. `TicketList` in the portal, support,
  and customer crates counts as three different components.
- Parameterised lists count once. Legal `KindList`/`KindRecord` take a `kind`
  from `KINDS` and count as one component each.
- Port traits, `Http*Port` constructors, `Access`, and helper types never count.

## Shell render models

Two models exist. Coverage below counts reachable components, not visibility.

- Stacked (14 panels): every listed component mounts at once inside one
  `section.fx-card` when the panel is on. Finance always mounts home plus two
  lists, plus at most one record selected by the Inbox row
  (`FinanceRecord`, `foundation.rs:609-614`, match at 2868-2872).
- Switched (5 panels: Sales, POS, Manufacturing, PMS, CRM): tile nav
  (`aria_label: "<Product> screens"`) selects one `*Screen` variant at a time.
  Record variants gate the record view behind an id text input and Open button
  (`sales_id`/`pos_id`/`mfg_id`/`pms_id`/`crm_id` helpers; see e.g.
  `ManufacturingPanel` arms at `foundation.rs:3898-4012`).

Standalone launches always switch: one `Screen` tab at a time from
`for tab in Screen::all()`, with record screens behind a lookup input.

## Per-product census

| Product | Shell panel (model) | Shell | Standalone file (tabs/views) | Standalone | Exact overlap |
| --- | --- | --- | --- | --- | --- |
| Finance | `FinancePanel` stacked+record | 5 | `finance.rs` (12/12) | 12 | 5 |
| Sales | `SalesPanel` switched | 10 | `sales.rs` (10/10) | 10 | 10 |
| Assets | `AssetsPanel` stacked | 3 | `assets.rs` (9/9) | 9 | 3 |
| POS | `PosPanel` switched | 8 | `pos.rs` (6/6) | 6 | 6 |
| Projects | `ProjectsPanel` stacked | 2 | `projects.rs` (7/7) | 7 | 2 |
| Support | `SupportPanel` stacked | 3 | `support.rs` (11/11) | 11 | 3 |
| Manufacturing | `ManufacturingPanel` switched | 7 | `manufacturing.rs` (7/7) | 7 | 7 |
| PMS | `PmsPanel` switched | 13 | `pms.rs` (13/13) | 13 | 13 |
| CRM | `CrmPanel` switched | 8 | `crm.rs` (8/8) | 8 | 8 |
| Customer | `CustomerPanel` stacked | 3 | `customer.rs` (12/12) | 12 | 2 |
| Legal | `LegalPanel` stacked | 3 | `legal.rs` (7 tabs/10 views) | 10 | 3 |
| Portal | `PortalPanel` stacked | 2 | none | 0 | 0 |
| Technology (IT) | `ItPanel` stacked | 1 | `it.rs` (19/19) | 19 | 1 |
| People | `PeoplePanel` stacked | 3 | `people.rs` (13/13) | 13 | 3 |
| Supply | `SupplyPanel` stacked | 3 | `supply.rs` (21/21) | 21 | 3 |
| Learn | `LearnPanel` stacked | 3 | `learn.rs` (8/8) | 8 | 3 |
| Recruit | `RecruitPanel` stacked | 3 | `recruit.rs` (7/7) | 7 | 3 |
| Service | `ServicePanel` stacked | 3 | `service.rs` (7/7) | 7 | 3 |
| Apps | `AppsPanel` stacked | 3 | `apps.rs` (14/14) | 14 | 3 |
| Total | 19 panels (5 switched, 14 stacked) | 86 | 18 products | 194 views / 191 tabs | 81 |

Totals: Shell 86 components (46 switched + 40 stacked). Standalone 191 tabs,
194 views/components. Exact-name overlap 81. Shell-only 5. Standalone-only 113.
Full component parity: Sales, Manufacturing, PMS, CRM (4 products).

## Gaps by product

Shell-only components (5):

- POS: `CashTicket` (Shell `Ticket` screen, `foundation.rs:3386-3387`) and
  `ShiftRecord` (`foundation.rs:3401-3402`). Standalone `pos.rs` imports neither
  (line 5); its `TicketView` resolves to `SaleRecord` (`pos.rs:73-74`). POS is
  the only product where Shell exceeds standalone: Shell 8, standalone 6,
  overlap 6, standalone-only 0.
- Portal: `PortalHome` and portal-crate `TicketList`
  (`foundation.rs:4896-4897`). No `Product::Portal` exists in `select.rs:2-21`
  and `root()` maps only 18 products (`main.rs:230-251`). Nearest standalone
  surfaces are different components in other crates: support-crate
  `PortalList`/`PortalRecord` (`support.rs`) and customer-crate
  `LegalPortalHome` (`customer.rs`). Neither counts as Portal overlap.
- Customer: `CustomerHome` (`foundation.rs:4785`). Standalone home uses
  `CustomerHomeWithPorts` (`customer.rs:193`). Different component names; exact
  Customer overlap is therefore 2 (`CustomerList`, `DocList`), not 3.

Standalone-only components (113), by product:

- Finance (7): `JournalCreate`, `BankReconciliation`, `PaymentList`,
  `PaymentRecord`, `RefundList`, `RefundRecord`, `FinanceApp`.
- Assets (6): `AssetRecord`, `WorkRecord`, `PlanList`, `PlanRecord`,
  `FinancialList`, `FinancialRecord`. Shell mounts only `AssetsHome`,
  `AssetList`, `WorkList` (`foundation.rs:3281-3283`).
- Projects (5): `ProjectRecord`, `MilestoneList`, `ProjectMembers`,
  `WbsRecord`, `ProjectActuals`. Shell mounts only `ProjectsHome`,
  `ProjectList` (`foundation.rs:3644-3645`).
- Support (8): `TicketRecord`, `IncidentRecord`, `SessionList`,
  `SessionRecord`, `SlaList`, `PortalList`, `PortalRecord`, `ServiceTeamList`.
- Customer (10 exact-name): `CustomerHomeWithPorts`, `CustomerRecord`,
  `CustomerNotes`, `DocRecord`, customer-crate `TicketList`, `TicketRecord`,
  `BookingPanel`, `PublicCustomerForm`, `LegalPortalHome`, `LegalEnrollForm`.
  Beyond the 12 tabs/views, `CustomerStandalone` also resolves public deep
  links through `Entry::Public` to `CustomerPublicRoute`
  (`customer.rs` near line 510). That routed surface has no Shell counterpart
  and is not in the 194 view count.
- Legal (7): `DeadlineList`, `MatterList`, `KindList`, `RequestRecord`,
  `MatterRecord`, `ContractRecord`, `KindRecord`. Tabs (7) undercount views
  (10) because the single `Record` tab multiplexes four record views by kind
  pick (`legal.rs:102-119`, dispatch near line 244).
- IT (18): everything except `ItHome` — `EntryList`, `EntryRecord`,
  `AssignmentList`, `AssignmentRecord`, `AgentList`, `AgentRecord`,
  `AccessSetup`, `ApprovalSection`, `ApprovalRecord`, `AiAdminSection`,
  `NotificationsSection`, `ExecutiveSection`, `ExecutiveRecord`,
  `ReadinessSection`, `UsageSection`, `UsageRecord`, `PlatformUsageList`,
  `ItSuite`. Shell `ItPanel` mounts only `ItHome` (`foundation.rs:4952`),
  the thinnest panel.
- People (10): `PersonRecord`, `RunRecord`, `LeaveList`, `OvertimeList`,
  `PayslipList`, `RunPayslipList`, `PayslipRecord`, `BenefitsList`,
  `MyBenefitsList`, `BenefitRecord`.
- Supply (18): everything except `SupplyHome`, `RfqList`, `BillList` —
  `StockMovementJourney`, `RfqCreateJourney`, `RfqRecord`, `RfqActJourney`,
  `BillRecord`, `BillDecisionJourney`, `TransferList`, `TransferJourney`,
  `TransferCreateJourney`, `TransferRecord`, `TransferTransitionJourney`,
  `StockCountList`, `StockCountJourney`, `StockCountSaveJourney`,
  `StockCountRecord`, `StockCountReviseJourney`, `StockCountTransitionJourney`,
  `SupplierPromiseJourney`.
- Learn (5): `CourseRecord`, `AssignmentRecord`, `MineList`,
  `LearnerSettings`, `LearnerRecord`.
- Recruit (4): `RequisitionRecord`, `CandidatePipeline`, `ApplicationRecord`,
  `CandidatePrivacyRecord`.
- Service (4): `JobRecord`, `ExceptionRecord`, `SupportRecord`,
  `CollaborationList`.
- Apps (11): `PostRecord`, `PostActions`, `PostComments`, `PostCompose`,
  `NoticeCompose`, `NoticeRecord`, `NotificationList`, `MenuForm`, `Calendar`,
  `CalendarView`, `CalendarViewAt`. The last three include two loader screens
  (`CalendarViewScreen`, `CalendarViewAtScreen`, `apps.rs:232-267`) that fetch
  milestones before rendering; Shell Apps mounts only `AppsHome`, `PostList`,
  `NoticeList` (`foundation.rs:5292-5294`).

Full-parity sets (identical components, different chrome):

- Sales (10): `SalesHome`, `QuoteList`, `QuoteRecord`, `OrderList`,
  `OrderRecord`, `PricingList`, `PricingRecord`, `ServiceCatalogue`,
  `FollowupList`, `FollowupRecord`. Shell `SalesScreen` at
  `foundation.rs:2923`; standalone `Screen` in `sales.rs:19`.
- Manufacturing (7): `ManufacturingHome`, `SpecList`, `SpecRecord`,
  `ScenarioList`, `ScenarioRecord`, `OrderPanel`, `OrderRecord`. Order/Orders
  naming is swapped between hosts (`manufacturing.rs:144-150` vs
  `foundation.rs:3960-4011`); the component set is equal.
- PMS (13) and CRM (8): equal sets; standalone PMS places `Today` second,
  Shell places it ninth. Order only.

## Reading of the result

- 4 of 19 Shell panels reach standalone parity. 13 stacked panels expose only
  home plus one or two lists (IT exposes home alone). POS exceeds standalone
  by two record/ticket components. Portal exists only in Shell.
- Stacked mounting is not screen-for-screen parity: lists render together in
  Shell but one tab at a time standalone, and stacked panels offer no record
  screens at all (Finance records arrive only via the selected Inbox row).
- No Cargo command was needed for this lane, so none was run. Deferred by
  design: build proof, runtime rendering, permission gating beyond the
  `*_active` names, and id-entry usability. This file certifies counts only.

