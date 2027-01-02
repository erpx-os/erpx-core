//! Owner-local Rust routes for retained TS `betaHandler("beta")` paths:
//! `GET /beta/settings`, `POST /beta/feedback` (wave 1),
//! `POST /beta/branches`, `POST /beta/invitations`, `POST /beta/revoke`
//! (wave 3), and `POST /beta/billing` plus the GET/POST dispatch
//! fallthrough 404s (wave 4).
//!
//! The TS application (`application/api.ts`) still serves both on the
//! catch-all. This module implements the same browser paths without editing
//! composition or gateway: registered-target routing, the `betaBody`
//! transport order (origin-if-present, 24000-byte cap, `INVALID_JSON`,
//! then the Idempotency-Key rule), and Postgres execution for the
//! manage_erpx-owned facts. `policy`/`usage`, `invites` and `feedback`
//! reuse the same-crate owner readers (`beta_settings`, `native_lane_34`);
//! `files`, `reports` and `billing` stay behind composition-supplied ports
//! and fail closed when a port is absent instead of inventing facts.
//! The TS `holding_owner` authority gate has no context header in the
//! owner-router pattern, so each owner-gated handler enforces it through
//! the backend authority read (`ensure_holding_owner` over the active
//! holding-scoped `holding_owner` assignment) before any read or write;
//! `feedback` stays open to any authenticated actor, as in TS.
//! Wave 3 executes the manage-owned writes and reads owner-locally
//! (branch-capacity guard, branch/department inserts, team-capacity /
//! branch-active / existing-member reads, invitation insert, assignment
//! revoke + membership delete) with the byte-identical registry
//! literals from the organization, identity and people-payroll owners.
//! It does not reproduce the TS workflow commit (`nativeManageCommit`
//! replay fingerprint, work-context/IAM/assignment guard assertions,
//! receipt/audit/outbox `me_command_receipt`) or the identity
//! `iamCommand` transaction: branch replay short-circuits on the
//! existing branch row, invitation grant validation/review and token
//! material stay behind composition ports and fail closed when absent.
//! Wave 4 adds the billing branch behind a composition billing-link
//! port (`checkout` is refused owner-locally with
//! `LEGACY_CHECKOUT_DISABLED`, mirroring the billing owner's first
//! statement; `portal` results are host-validated owner-locally) and
//! the TS method-first dispatch fallthrough: unknown GET sub-paths
//! answer 404 `Resource unavailable.`, unknown POST sub-paths answer
//! 404 `Action unavailable.` after the `betaBody` + key-rule sequence,
//! including the wrong method on a known sub-path. The remaining
//! collaboration-owned branches (`home` already has a collaboration
//! router, `meta`, `suggestions`, `drafts*`, `agent-replies/{id}`) are
//! not duplicated here.

pub mod application;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{
    BetaBillingLinkPort, BetaBillingPort, BetaBillingPortFuture, BetaCatchallBackend,
    BetaCatchallFuture, BetaFilesPort, BetaFilesPortFuture, BetaInvitationIamPort,
    BetaInvitationMailPort, BetaInvitationMaterial, BetaInvitationRequest, BetaReportsPort,
    BetaReportsPortFuture,
};
pub use http::{BetaCatchallTarget, beta_catchall_router};
pub use postgres::{
    PgBetaBillingStatus, PgBetaCatchallBackend, PgBetaReports, PgBetaStorage,
};
