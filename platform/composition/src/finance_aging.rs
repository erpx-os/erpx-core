//! Draft (r19-finance-f3b, NOT merged): composition backend for
//! `finance_aging_http` (`GET finance/aging`).
//!
//! Adaptation (same class as charts): the owner read is pool-bound
//! (`PgInvoiceReadQuery` via native_lane_2 `load_aging`, own unit per
//! call, no `lock_*_sources` fn) and the TS arm (`nativeFinanceAging`,
//! route.ts:244) has no purchased-read gate, so this backend resolves
//! the context through `HoldingWorkContextInspector`, rechecks
//! Holding/Company/`finance.read`, defaults a missing `as_of` from
//! the clock (UTC civil date, TS `toISOString().slice(0, 10)`
//! precedent) and runs `load_aging`. Binding this router requires
//! the lead's aging pin decision (r18 prep §5): pin + bind
//! `finance_aging_http` together, delete route.ts:244 in the same
//! commit; the lane-2 private mount (`holding_route_mounts.rs:1058`)
//! stays for its other routes.
use crate::http_scope::BusinessScopeSlugs;
use erpx_finance_server::public::native_lane_2::{AgingRequest, InvoiceReadQuery, load_aging};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    work_context::{HoldingWorkContextInspector, HoldingWorkspaceRequest},
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use serde_json::Value;
use std::sync::Arc;

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_FINANCE_REQUIRED",
        "Use a current Company Finance assignment.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_AGING_UNAVAILABLE",
            "The Finance aging read is unavailable.",
        ),
    }
}

/// UTC civil date (`YYYY-MM-DD`) for an epoch-millis instant
/// (civil-from-days; copied from
/// `inventory_initial_physical_reads::today_utc`).
fn today_utc(now: TimestampMillis) -> String {
    let days = now.get().div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}")
}

pub struct FinanceAgingBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub inspector: Arc<HoldingWorkContextInspector>,
    pub holding: HoldingId,
    pub reader: Arc<dyn InvoiceReadQuery>,
    pub clock: Arc<dyn Clock + Send + Sync>,
}

impl erpx_finance_server::public::finance_aging_http::FinanceAgingHttpBackend
    for FinanceAgingBackend
{
    fn aging<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_aging_http::FinanceAgingHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_aging_http::FinanceAgingHttpFuture<'a, Vec<Value>>
    {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let company = unique_request_header(request.headers, "x-erpx-context-company")?
                .filter(|value| !value.is_empty() && value.len() <= 200)
                .ok_or_else(scope)?;
            let company = CompanyId::new(company)?;
            let aging_request = AgingRequest {
                kind: request.kind.to_owned(),
                as_of: request
                    .as_of
                    .map(str::to_owned)
                    .unwrap_or_else(|| today_utc(self.clock.now())),
                chart_id: request.chart_id.map(str::to_owned),
            };
            let selection = HoldingWorkspaceRequest {
                company_id: company.clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            };
            let current = self
                .inspector
                .inspect(request.host, inbound.into_proof(), selection)
                .await
                .map_err(business)?;
            if current.workspace().company_id != company {
                return Err(scope());
            }
            load_aging(self.reader.as_ref(), company.as_str(), &aging_request).await
        })
    }
}
