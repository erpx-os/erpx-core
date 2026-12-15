//! Owner read ports for the native R3 payroll tail reads. No SQL here: the
//! Postgres adapter owns the statements, the domain owns access decisions
//! and DTOs. Wide rows (Thai profiles, posting options, cost assignments)
//! cross as JSON values because the retained statements project driver rows
//! unchanged. Exported file bytes cross through `PayrollFileRead`, the
//! composition-owned object store behind the retained `files.get` port.

use super::domain::{PostedRun, ScheduleDto};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type TailReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub type FileReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Retained object-store bytes (`files.get`) for one exported file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TailFile {
    pub body: String,
    pub checksum: Option<String>,
}

/// Object-store port mirroring `StreamedFileContent.get` (files owner).
/// Composition injects the private object-store implementation; `None` is
/// the retained missing-object outcome.
pub trait PayrollFileRead: Send + Sync {
    fn get<'a>(&'a self, key: &'a str) -> FileReadFuture<'a, Option<String>>;
}

/// Owner reader behind the axum router. Composition injects the Pg-backed
/// implementation; the HTTP layer transports only bounded identities. File
/// reads return `Ok(None)` for the retained row-level 404 and fail with the
/// retained 503 when the stored object is missing.
pub trait PayrollTailRead: Send + Sync {
    fn thai_profiles<'a>(
        &'a self,
        company: &'a str,
        engagement: Option<&'a str>,
    ) -> TailReadFuture<'a, Vec<Value>>;

    fn thai_employees<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>>;

    fn posting_charts<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>>;

    fn posting_periods<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>>;

    fn posting_mappings<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>>;

    fn posting_groups<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>>;

    fn posting_accounts<'a>(
        &'a self,
        company: &'a str,
        chart_ids: &'a [String],
    ) -> TailReadFuture<'a, Vec<Value>>;

    fn cost_engagement<'a>(
        &'a self,
        company: &'a str,
        engagement: &'a str,
    ) -> TailReadFuture<'a, bool>;

    fn cost_assignments<'a>(
        &'a self,
        company: &'a str,
        engagement: &'a str,
    ) -> TailReadFuture<'a, Vec<Value>>;

    fn schedule<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
    ) -> TailReadFuture<'a, Option<ScheduleDto>>;

    fn posted_run<'a>(
        &'a self,
        company: &'a str,
        run: &'a str,
    ) -> TailReadFuture<'a, Option<PostedRun>>;

    fn liability_credits<'a>(
        &'a self,
        journal: &'a str,
        description: &'a str,
    ) -> TailReadFuture<'a, Vec<(String, i64)>>;

    fn statutory_remitted<'a>(&'a self, run: &'a str, kind: &'a str) -> TailReadFuture<'a, i64>;

    fn review_file<'a>(
        &'a self,
        company: &'a str,
        run: &'a str,
        revision: i64,
    ) -> TailReadFuture<'a, Option<TailFile>>;

    fn payment_file<'a>(
        &'a self,
        company: &'a str,
        batch: &'a str,
    ) -> TailReadFuture<'a, Option<TailFile>>;

    /// `people_payroll_rd_payroll_summary_people` over the `scopeRead`
    /// triple (company, kind, id).
    fn summary_people<'a>(
        &'a self,
        company: &'a str,
        kind: &'a str,
        id: &'a str,
    ) -> TailReadFuture<'a, i64>;

    /// `people_payroll_rd_payroll_summary_active` over the scope triple.
    fn summary_active<'a>(
        &'a self,
        company: &'a str,
        kind: &'a str,
        id: &'a str,
    ) -> TailReadFuture<'a, i64>;

    /// `people_payroll_rd_payroll_summary_contractor` over the scope triple.
    fn summary_contractor<'a>(
        &'a self,
        company: &'a str,
        kind: &'a str,
        id: &'a str,
    ) -> TailReadFuture<'a, i64>;

    /// `people_payroll_rd_payroll_runs_open_count` (company only). Called
    /// only when the runs count is visible; otherwise the retained
    /// application substitutes zero without reading.
    fn summary_runs<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, i64>;

    /// `people_payroll_rd_payroll_summary_pending_leave`: scope triple plus
    /// the `canManagePeople ? 1 : 0` flag and the actor user id.
    fn summary_pending_leave<'a>(
        &'a self,
        company: &'a str,
        kind: &'a str,
        id: &'a str,
        manage: bool,
        user: &'a str,
    ) -> TailReadFuture<'a, i64>;
}
