# Marketing
## Purpose
Owns campaigns/attribution, lead candidates, engagement, marketing assets, public-form submission/presentation and CRM lead handoff for a Company.
## Business owner
`modules/marketing/server/` (`erpx-marketing-server`); UI in `modules/marketing/ui/src/`. Files readiness, Finance cost linking and HTTP mounting stay outside (see `modules/marketing/server/src/lib.rs`).
## Feature map
- Campaign/attribution reads: `modules/marketing/server/src/application/campaign_attribution.rs`, `.../domain/campaign_attribution.rs`.
- Lead candidates/assets/engagement/CRM handoff: `.../domain/lead_candidate.rs`, `.../adapters/lead_candidate_use_cases/mod.rs`, `.../adapters/lead_candidate_use_cases/create_campaign.rs`, `.../adapters/crm_handoff.rs`.
- Public form/submission/presentation: `.../domain/public-submission.ts` (legacy), `modules/marketing/server/src/public/public_submission.rs`, `modules/marketing/server/src/public/public_presentation.rs`, `.../adapters/native_public_form/`, `.../adapters/native_public_marketing/`, `.../adapters/native_public_presentation/`, `.../adapters/native_public_submission/`; UI `modules/marketing/ui/src/components/public-marketing-form.tsx`.
- Native command/read/commit: `.../domain/native_command.rs` (allow-listed kind, bounded values), `.../application/native_command.rs`.
- Feature engagement/cost link/workspace: `.../public/feature_engagement.rs`, `.../public/link_cost.rs`, `.../public/marketing_workspace.rs`.
## Public interfaces
Surface is `modules/marketing/server/src/public/mod.rs` (`campaign_attribution`, `lead_candidate`, `native_command`, `native_read`, `public_submission`, HTTP routers). Callers (production; tests under Relevant tests excluded): `platform/composition/src/marketing.rs`, `platform/composition/src/marketing_read.rs`, `platform/composition/src/marketing_wave2.rs`, `platform/composition/src/marketing_wave2_native.rs`, `platform/composition/src/native_lane_mounts.rs`, `platform/composition/src/work_probe.rs`, `platform/composition/src/records_search.rs`, `platform/composition/src/records.rs`, `platform/composition/src/attachment_dispatcher_ports.rs`, `platform/composition/src/private_development_api.rs`, `modules/work-projection/server/src/adapters/work_snapshot_read.rs`, `modules/work-projection/server/src/adapters/work_snapshot_sources.rs`.
## Dependencies
Cargo: commercial, crm, platform-shared/runtime, workflow, serde, serde_json, sha2, sqlx (`modules/marketing/server/Cargo.toml`). Package history via Commercial public boundary; CRM lead creation via composition-built port. Marketing never writes Files/CRM/Commerce/Finance tables (`.../domain/lead_candidate.rs`).
## Business invariants
Actor gates: unexpired context, `marketing` module, `records.read` for reads, `records.write` for campaign/candidate/asset/handoff (`.../domain/lead_candidate.rs`, `.../domain/campaign_attribution.rs`); attribution additionally enforces package-history entitlement. Bounded rows/limits (candidate 200, asset/history 500) validated before presentation.
## Transaction boundaries
Caller owns one serializable Holding transaction; Marketing locks its rows and runs CRM port on same connection for handoff, so candidate+handoff commit atomically when composition uses that port (`.../adapters/lead_candidate_use_cases/mod.rs`, `.../adapters/crm_handoff.rs`). Native-command adapter executes on caller's connection and never opens a transaction (`.../adapters/native_command_postgres.rs`).
## Relevant tests
Registered in `modules/marketing/server/Cargo.toml` (lead-http, work-context in `platform/composition/Cargo.toml`): `tests/unit/marketing/rust-marketing-campaigns.test.rs`, `rust-public-form-source.test.rs`; `tests/integration/marketing/rust-marketing-campaign-http.test.rs`, `rust-marketing-campaign-postgres.test.rs`, `rust-marketing-crm-handoff-postgres.test.rs`, `rust-native-read-parity-postgres.test.rs`, `rust-marketing-work-context-postgres.test.rs`, `rust-marketing-public-submission-http.test.rs`, `rust-marketing-lead-http-postgres.test.rs`.
## How to extend
Add use case in `domain/`+`application/` (candidate flows: `adapters/lead_candidate_use_cases/mod.rs`, create campaign: `adapters/lead_candidate_use_cases/create_campaign.rs`, shared trait/kernel — change serially, one use case at a time; split pending for remaining use cases — reconcile before extending), adapter/port beside it, export via `public/mod.rs`, mount in `platform/composition/src/marketing.rs`, register test in Cargo.toml; UI under `modules/marketing/ui/src/components/` with public entries in `ui/src/public/`.
