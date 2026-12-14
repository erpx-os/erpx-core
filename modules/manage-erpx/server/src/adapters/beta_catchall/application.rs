//! Application ports for the retained beta settings/feedback paths.
//!
//! No SQL lives here. The Postgres adapter owns the manage_erpx facts;
//! files/reports/billing stay behind composition-supplied ports because
//! those rows are owned by the files, collaboration and billing crates.
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type BetaCatchallFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;
pub type BetaFilesPortFuture<'a> = BetaCatchallFuture<'a, Value>;
pub type BetaReportsPortFuture<'a> = BetaCatchallFuture<'a, Value>;
pub type BetaBillingPortFuture<'a> = BetaCatchallFuture<'a, Value>;

/// Files-owner storage fact (`{bytes}` row or null), Company-scoped.
pub trait BetaFilesPort: Send + Sync {
    fn storage<'a>(&'a self, company: &'a str) -> BetaFilesPortFuture<'a>;
}

/// Collaboration-owner moderation reports fact, Company-scoped.
pub trait BetaReportsPort: Send + Sync {
    fn reports<'a>(&'a self, company: &'a str) -> BetaReportsPortFuture<'a>;
}

/// Billing-owner status fact, Holding-scoped (`null` when no row exists).
pub trait BetaBillingPort: Send + Sync {
    fn billing_status<'a>(&'a self, holding_id: &'a str) -> BetaBillingPortFuture<'a>;
}

/// Owner backend for the two browser paths. `settings` returns the fully
/// assembled TS `data` object; `insert_feedback` stores one feedback row
/// under the idempotency key and returns the key (`{id}` on the wire).
pub trait BetaCatchallBackend: Send + Sync {
    fn settings<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        holding_id: &'a str,
        month: &'a str,
    ) -> BetaCatchallFuture<'a, Value>;
    fn insert_feedback<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        key: &'a str,
        body: &'a str,
        now_ms: i64,
    ) -> BetaCatchallFuture<'a, String>;
}
