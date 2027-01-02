//! Owner read port for the native R3 payroll money reads. No SQL here: the
//! Postgres adapter owns the statements, the domain owns access decisions
//! and DTOs. Wide page rows (advances, recoveries) cross as JSON values
//! because the retained statements are `SELECT *` projections.

use super::domain::{PayslipDetail, PayslipListItem};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type MoneyReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Retained export bytes for one issued slip.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayslipExport {
    pub html: String,
    pub checksum: String,
}

/// Owner reader behind the axum router. Composition injects the Pg-backed
/// implementation; the HTTP layer transports only the bounded Company,
/// user, run and slip identities.
pub trait PayrollMoneyRead: Send + Sync {
    fn payslips<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        run: Option<&'a str>,
        broad: bool,
    ) -> MoneyReadFuture<'a, Vec<PayslipListItem>>;

    fn payslip<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        id: &'a str,
        broad: bool,
    ) -> MoneyReadFuture<'a, Option<PayslipDetail>>;

    fn payslip_export<'a>(
        &'a self,
        company: &'a str,
        id: &'a str,
    ) -> MoneyReadFuture<'a, Option<PayslipExport>>;

    fn advance_rows<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        privileged: bool,
    ) -> MoneyReadFuture<'a, Vec<Value>>;

    fn advance_options<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        privileged: bool,
    ) -> MoneyReadFuture<'a, Vec<Value>>;

    fn recovery_items<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        broad: bool,
    ) -> MoneyReadFuture<'a, Vec<Value>>;

    fn recovery_item<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        id: &'a str,
        broad: bool,
    ) -> MoneyReadFuture<'a, Option<Value>>;

    fn recovery_events<'a>(
        &'a self,
        company: &'a str,
        recovery_ids: &'a [String],
    ) -> MoneyReadFuture<'a, Vec<Value>>;
}
