//! Native Talent owner.
//!
//! Qualified native slices:
//!
//! - requisition draft/approve/reject/open/close/cancel plus workspace/detail;
//! - candidate creation with consent/retention evidence and privacy
//!   hold/release/withdraw/erase plus the privacy workspace read;
//! - application interview/select/reject/withdraw/reassign and proposal
//!   submission/accept/reject with pinned requisition/candidate versions and
//!   owner eligibility;
//! - offer draft/approve/send/accept/decline/withdraw with the
//!   monthly-compensation Money snapshot port and the accepted-offer hire
//!   handoff contract consumed by People intake;
//! - application detail read (application, history, proposal, offer and hire
//!   handoff) executed by a native sqlx adapter behind an axum owner route;
//! - executive-evidence point read (open requisition and bounded application
//!   row) executed by a native sqlx adapter behind an axum owner route;
//! - executive evidence search and metric rows (enforced/open variants with
//!   the metric authority/history gate) on the same mounted evidence router;
//! - owner-read execution of the allow-listed W1 read kinds (product
//!   entry, assignment version, candidate/offer file images, scope
//!   authority) on one owner unit, with a caller-unit
//!   connection executor for Rust callers holding an open transaction;
//! - talent work-queue rows (`talent_rd_work_applications` plan) exposed as
//!   a bounded public port on a caller `PgConnection` for Work Projection
//!   binding, with the retained presentation and purchase redaction.
//!
//! Interview material, attachments, package obligations, the talent workspace
//! merge, offer documents and the People hire intake itself remain with their
#[path = "attachment-lease/mod.rs"]
mod attachment_lease;
mod candidate;
#[path = "native-lane-38/mod.rs"]
mod native_lane_38;
#[path = "native-talent-detail/mod.rs"]
mod native_talent_detail;
#[path = "native-talent-evidence/mod.rs"]
mod native_talent_evidence;
#[path = "native-talent-owner-read/mod.rs"]
mod native_talent_owner_read;
#[path = "native-talent-read-sql/mod.rs"]
mod native_talent_read_sql;
mod offer;
#[path = "plan-execute/mod.rs"]
mod plan_execute;
mod requisition;
#[path = "talent-application/mod.rs"]
mod talent_application;
#[path = "talent-http/mod.rs"]
mod talent_http;
#[path = "talent-purchase/mod.rs"]
mod talent_purchase;
#[path = "talent-work/mod.rs"]
mod talent_work;
#[path = "talent-workspace/mod.rs"]
mod talent_workspace;
pub mod public;
