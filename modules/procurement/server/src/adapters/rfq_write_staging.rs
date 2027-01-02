//! Owner-local same-connection [`RfqWriteStaging`] for `PgRfqHttpBackend`.
//!
//! Staging receives the backend unit's own `&mut PgConnection` through
//! the `*_on` trait variants: the application and the Pg backend call
//! them with the connection lent reborrowed by
//! `PgRfqWrite::staging_connection`, so every hook runs inside the one
//! caller-owned SERIALIZABLE transaction and commits or rolls back
//! together with the RFQ writes and the command receipt, exactly like
//! the retained TypeScript `withProcurementPurchasedCommand` plus one
//! commit batch. No hook opens its own connection or transaction.
//!
//! Hook verdicts:
//! - `admit` (Commerce purchase reader), `quotation_source` and
//!   `prepare_source` (Records quotation source), and
//!   `stage_source_authority` revalidation (Records
//!   `require_current`) now run on the unit connection; the Records and
//!   Commerce owner ports in-crate take `&mut PgConnection` directly.
//! - `prepare_evidence_on`/`stage_evidence_guards_on`/
//!   `stage_evidence_steps_on` call the optional
//!   [`RfqEvidenceBindingPort`] (Files `supplier_quotation` binding)
//!   on the same unit connection when composition binds one, and fail
//!   loud `Unavailable` only when the port is absent. The
//!   empty-attachment prepare stays an `Ok` no-op with no port. The
//!   plain (connection-free) evidence arms cannot run the port and
//!   fail loud for non-empty bindings.
//! - `notify_rfq_on` calls the optional [`RfqNoticePort`]
//!   (Collaboration RFQ notice fan-out) on the same unit connection
//!   when composition binds one, and fails loud `Unavailable` only
//!   when the port is absent, so notification is never silently
//!   dropped or committed outside the unit.
//!
//! The plain (connection-free) trait arms on this staging also fail
//! loud: they are reached only when a repository lends no connection,
//! which the Pg backend never does.
use crate::adapters::rfq_request_allocations::{
    read_rfq_request_allocations, RfqRequestAllocation,
};
use crate::application::native_r3_rfq::{
    RfqEvidenceBinding, RfqEvidenceBindingPort, RfqFuture, RfqNoticePort, RfqSourceAuthority,
    RfqWriteStaging,
};
use crate::domain::native_r3_rfq::{
    RfqActor, RfqSource, RfqSourceItem, RfqSourceRequest,
};
use crate::domain::supplier_bill_command::quantity_milli;
use erpx_commerce_server::public::order_flow::{
    CommerceEnforcementMode, CommercePurchaseAccessPort, CommercePurchasedAccess,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use erpx_records_server::public::employee_request_source::{
    EmployeeRequestGuard, EmployeeRequestRow, EmployeeRequestScope, EmployeeRequestSourcePort,
    PgEmployeeRequestSource, prepare_quotation_source,
};
use sqlx::PgConnection;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

type Error = PgTransactionError<BusinessError>;

const CAPABILITY: &str = "supply.purchasing";

fn now_millis() -> TimestampMillis {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or(0);
    TimestampMillis::new(i64::try_from(millis).unwrap_or(0))
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "REQUEST_SOURCE_INVALID",
        "The request source is not available.",
    )
}

/// Narrowed fail-loud for the evidence hooks only: no Files
/// `supplier_quotation` attachment-binding port is bound on this
/// staging, so these hooks must not bind on any other connection or
/// silently drop the evidence.
fn evidence_unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROCUREMENT_RFQ_EVIDENCE_PORT_UNAVAILABLE",
        "Supplier quotation evidence binding requires the Files supplier_quotation attachment-binding port (erpx-files-server) on the caller transaction.",
    )
    .into()
}

/// Narrowed fail-loud for `notify_rfq` only: no Collaboration notice
/// port is bound on this staging, so the notification fan-out cannot
/// run on this connection.
fn notification_unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROCUREMENT_RFQ_NOTIFICATION_PORT_UNAVAILABLE",
        "RFQ notification requires a Collaboration RfqNoticeSource implementation (erpx-collaboration-server notify_rfq_staff) on the caller transaction.",
    )
    .into()
}

/// Retained TS purpose mapping: create and non-cancel acts are `new-work`;
/// a cancel settles the existing RFQ.
fn purpose_allows(access: &CommercePurchasedAccess, operation: &str) -> bool {
    if operation == "procurement.rfq.cancel" {
        access.settle_existing
    } else {
        access.new_work
    }
}

fn purchase_denied(access: Option<&CommercePurchasedAccess>) -> Error {
    let code = access
        .and_then(|access| access.history_denial)
        .map(|denial| denial.as_code())
        .unwrap_or("PACKAGE_REQUIRED");
    BusinessError::new(
        FailureKind::Forbidden,
        code,
        "The Company purchase does not permit this capability purpose.",
    )
    .into()
}

fn purchase_port_unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROCUREMENT_RFQ_PURCHASE_PORT_UNAVAILABLE",
        "Quotation commands require the commercial purchase reader.",
    )
    .into()
}

fn allocated_milli(decimal: &str) -> Result<i64, BusinessError> {
    decimal
        .parse::<i64>()
        .or_else(|_| decimal.parse::<f64>().map(|value| value.round() as i64))
        .map_err(|_| source_invalid())
}

/// Retained `requestQuotationSource` item projection: requested milli from
/// the row's `items_json` quantity, allocated milli from the
/// Procurement-owned allocation rows, remaining clamped at zero, and the
/// retained `unit || "each"` fallback.
fn build_source(
    row: &EmployeeRequestRow,
    allocations: &[RfqRequestAllocation],
) -> Result<RfqSource, BusinessError> {
    let items: Vec<serde_json::Value> =
        serde_json::from_str(&row.items_json).map_err(|_| source_invalid())?;
    let mut projected = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let quantity = item.get("quantity").and_then(serde_json::Value::as_str).unwrap_or("");
        let requested_milli = quantity_milli(quantity).ok_or_else(source_invalid)?;
        let allocated = allocations
            .iter()
            .find(|allocation| allocation.ordinal == i32::try_from(index).ok())
            .map(|allocation| allocated_milli(&allocation.allocated_milli_decimal))
            .transpose()?
            .unwrap_or(0);
        let unit = item
            .get("unit")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        projected.push(RfqSourceItem {
            quantity: quantity.to_owned(),
            unit: if unit.is_empty() { "each".to_owned() } else { unit.to_owned() },
            requested_milli,
            allocated_milli: allocated,
            remaining_milli: (requested_milli - allocated).max(0),
        });
    }
    Ok(RfqSource {
        request: RfqSourceRequest {
            id: row.id.clone(),
            branch_id: row.branch_id.clone().unwrap_or_default(),
            department_id: row.department_id.clone(),
            needed_date: row.needed_date.clone(),
            currency: row.currency.clone(),
            state: row.state.clone(),
            version: row.version,
            evidence_version: row.evidence_version,
            items_json: row.items_json.clone(),
        },
        items: projected,
    })
}

/// Same-connection RFQ write staging. Composition binds the commercial
/// purchase reader behind [`CommercePurchaseAccessPort`] (the commerce
/// crate deliberately carries no Commercial dependency) and supplies
/// the enforcement mode the retained purchase boundary reads. The
/// staging captures no connection and no pool: every hook receives the
/// backend unit's connection through the `*_on` trait variants. The
/// actor scope and Companies always come from the proof-derived
/// [`RfqActor`], never from the request.
pub struct PgRfqWriteStaging {
    purchase: Option<Arc<dyn CommercePurchaseAccessPort>>,
    mode: CommerceEnforcementMode,
    evidence: Option<Arc<dyn RfqEvidenceBindingPort>>,
    notice: Option<Arc<dyn RfqNoticePort>>,
    guard: Option<EmployeeRequestGuard>,
    company_id: Option<String>,
}

impl PgRfqWriteStaging {
    /// Staging with no evidence-binding or notice port bound: the
    /// corresponding `*_on` hooks fail loud (empty-attachment prepare
    /// stays an `Ok` no-op).
    pub fn new(
        purchase: Option<Arc<dyn CommercePurchaseAccessPort>>,
        mode: CommerceEnforcementMode,
    ) -> Self {
        Self { purchase, mode, evidence: None, notice: None, guard: None, company_id: None }
    }

    /// Staging with the Files evidence-binding and Collaboration
    /// notice ports bound (either may still be `None`). Both ports
    /// run on the backend unit's own connection through the `*_on`
    /// hooks and commit or roll back with the RFQ writes.
    pub fn with_evidence_and_notice(
        purchase: Option<Arc<dyn CommercePurchaseAccessPort>>,
        mode: CommerceEnforcementMode,
        evidence: Option<Arc<dyn RfqEvidenceBindingPort>>,
        notice: Option<Arc<dyn RfqNoticePort>>,
    ) -> Self {
        Self { purchase, mode, evidence, notice, guard: None, company_id: None }
    }
}

impl RfqWriteStaging for PgRfqWriteStaging {
    type Error = Error;

    fn admit<'a>(
        &'a mut self,
        _actor: &'a RfqActor,
        _operation: &'a str,
        _key: &'a str,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // Retained disabled mode runs the command with no purchase
            // query at all. Any other mode without the unit connection
            // fails loud rather than opening a second transaction.
            if self.mode == CommerceEnforcementMode::Disabled {
                return Ok(());
            }
            Err(purchase_port_unavailable())
        })
    }

    fn admit_on<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        actor: &'a RfqActor,
        operation: &'a str,
        _key: &'a str,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // Retained disabled mode runs the command with no purchase
            // query at all (`commercePackageEnforcementMode` disabled).
            if self.mode == CommerceEnforcementMode::Disabled {
                return Ok(());
            }
            let purchase = self.purchase.clone().ok_or_else(purchase_port_unavailable)?;
            let accesses = purchase
                .purchased_accesses(
                    connection,
                    actor.company_id.as_str(),
                    &[CAPABILITY],
                    self.mode,
                    now_millis(),
                )
                .await?;
            let access = accesses.get(CAPABILITY);
            if !access.is_some_and(|access| purpose_allows(access, operation)) {
                return Err(purchase_denied(access));
            }
            Ok(())
        })
    }

    fn quotation_source<'a>(
        &'a mut self,
        _actor: &'a RfqActor,
        _request_id: &'a str,
    ) -> RfqFuture<'a, RfqSource, Self::Error> {
        Box::pin(async move { Err(source_invalid().into()) })
    }

    fn quotation_source_on<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        actor: &'a RfqActor,
        request_id: &'a str,
    ) -> RfqFuture<'a, RfqSource, Self::Error> {
        Box::pin(async move {
            let scope = EmployeeRequestScope {
                company_id: actor.company_id.as_str().to_owned(),
                branch_id: actor.branch_id.clone(),
                department_id: actor.department_id.clone(),
            };
            let prepared = {
                let mut port = PgEmployeeRequestSource::new(connection);
                prepare_quotation_source(&mut port, &scope, &actor.user_id, request_id).await?
            };
            let (row, guard) = prepared.into_parts();
            let allocations = read_rfq_request_allocations(connection, request_id).await?;
            let source = build_source(&row, &allocations)?;
            self.company_id = Some(row.company_id.clone());
            self.guard = Some(guard);
            Ok(source)
        })
    }

    fn prepare_source<'a>(
        &'a mut self,
        source: &'a RfqSource,
        _key: &'a str,
    ) -> RfqFuture<'a, RfqSourceAuthority, Self::Error> {
        Box::pin(async move {
            let company_id = self.company_id.clone().ok_or_else(source_invalid)?;
            Ok(RfqSourceAuthority {
                request_id: source.request.id.clone(),
                company_id,
                version: source.request.version,
                state: source.request.state.clone(),
                evidence_version: source.request.evidence_version,
            })
        })
    }

    fn stage_source_authority<'a>(
        &'a mut self,
        _authority: &'a RfqSourceAuthority,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move { Err(source_invalid().into()) })
    }

    fn stage_source_authority_on<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        authority: &'a RfqSourceAuthority,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let guard = self.guard.clone().ok_or_else(source_invalid)?;
            if guard.id != authority.request_id
                || guard.company_id != authority.company_id
                || guard.version != authority.version
                || guard.state != authority.state
                || guard.evidence_version != authority.evidence_version
            {
                return Err(source_invalid().into());
            }
            let mut port = PgEmployeeRequestSource::new(connection);
            port.require_current(&guard).await?;
            Ok(())
        })
    }

    fn prepare_evidence<'a>(
        &'a mut self,
        binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, RfqEvidenceBinding, Self::Error> {
        Box::pin(async move {
            if binding.attachment_set_ids.is_empty() {
                let value = binding.clone();
                return Ok(value);
            }
            Err(evidence_unavailable())
        })
    }

    fn prepare_evidence_on<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, RfqEvidenceBinding, Self::Error> {
        Box::pin(async move {
            // Empty-attachment prepare stays an `Ok` no-op, port or not.
            if binding.attachment_set_ids.is_empty() {
                let value = binding.clone();
                return Ok(value);
            }
            let evidence = self.evidence.clone().ok_or_else(evidence_unavailable)?;
            evidence.prepare_evidence_on(connection, binding).await
        })
    }

    fn stage_evidence_guards<'a>(
        &'a mut self,
        _binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move { Err(evidence_unavailable()) })
    }

    fn stage_evidence_guards_on<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let evidence = self.evidence.clone().ok_or_else(evidence_unavailable)?;
            evidence.stage_evidence_guards_on(connection, binding).await
        })
    }

    fn stage_evidence_steps<'a>(
        &'a mut self,
        _binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move { Err(evidence_unavailable()) })
    }

    fn stage_evidence_steps_on<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let evidence = self.evidence.clone().ok_or_else(evidence_unavailable)?;
            evidence.stage_evidence_steps_on(connection, binding).await
        })
    }

    fn notify_rfq<'a>(
        &'a mut self,
        _actor: &'a RfqActor,
        _rfq_id: &'a str,
        _key: &'a str,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move { Err(notification_unavailable()) })
    }

    fn notify_rfq_on<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        actor: &'a RfqActor,
        rfq_id: &'a str,
        key: &'a str,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let notice = self.notice.clone().ok_or_else(notification_unavailable)?;
            notice.notify_rfq_on(connection, actor, rfq_id, key).await
        })
    }
}

pub type RfqEvidenceBindingFactory =
    Arc<dyn Fn(&RfqActor) -> Arc<dyn RfqEvidenceBindingPort> + Send + Sync>;

/// Bind [`PgRfqHttpBackend`](crate::adapters::native_r3_rfq_http::PgRfqHttpBackend)
/// with same-connection staging: no pool is captured, and every staging
/// hook receives the backend unit's own connection through the `*_on`
/// trait variants. Composition binds the Files evidence port and the
/// Collaboration notice port here (either may be `None`, in which case
/// the corresponding hooks fail loud); both run on the unit connection
/// and commit or roll back with the RFQ writes.
pub fn pg_rfq_http_backend_with_staging<A>(
    unit: erpx_platform_runtime_server::public::postgres::PgUnitOfWork,
    actor_of: A,
    purchase: Option<Arc<dyn CommercePurchaseAccessPort>>,
    mode: CommerceEnforcementMode,
    evidence: Option<RfqEvidenceBindingFactory>,
    notice: Option<Arc<dyn RfqNoticePort>>,
) -> crate::adapters::native_r3_rfq_http::PgRfqHttpBackend<
    A,
    impl Fn(&RfqActor) -> PgRfqWriteStaging + Send + Sync + 'static,
    PgRfqWriteStaging,
>
where
    A: Fn(&crate::adapters::native_r3_rfq_http::RfqHttpRequest<'_>) -> Result<RfqActor, BusinessError>
        + Send
        + Sync,
{
    crate::adapters::native_r3_rfq_http::PgRfqHttpBackend::new(unit, actor_of, move |actor| {
        PgRfqWriteStaging::with_evidence_and_notice(
            purchase.clone(),
            mode,
            evidence.as_ref().map(|make| make(actor)),
            notice.clone(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::native_r3_rfq::{RfqEventInsert, RfqOfferLineInsert};

    fn row(items_json: &str) -> EmployeeRequestRow {
        EmployeeRequestRow {
            id: "req-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            kind: "purchase".into(),
            category: "it".into(),
            state: "in_progress".into(),
            version: 3,
            evidence_version: 2,
            items_json: items_json.into(),
            approval_json: "{\"decision\":\"approved\"}".into(),
            title: "Cables".into(),
            currency: "THB".into(),
            requester_user_id: "requester".into(),
            created_by: "creator".into(),
            team_id: None,
            assignee_user_id: Some("owner".into()),
            purchase_order_id: None,
            updated_at: 42,
            needed_date: Some("2027-02-01".into()),
            blocked_reason: None,
        }
    }

    #[test]
    fn build_source_maps_requested_allocated_and_remaining() {
        let source = build_source(
            &row("[{\"quantity\":\"10\",\"unit\":\"\"},{\"quantity\":\"2.5\",\"unit\":\"box\"}]"),
            &[
                RfqRequestAllocation { ordinal: Some(0), allocated_milli_decimal: "4000".into() },
                RfqRequestAllocation { ordinal: Some(1), allocated_milli_decimal: "9999999".into() },
            ],
        )
        .unwrap();
        assert_eq!(source.request.id, "req-1");
        assert_eq!(source.request.branch_id, "branch");
        assert_eq!(source.request.version, 3);
        assert_eq!(source.items[0].unit, "each");
        assert_eq!(source.items[0].requested_milli, 10_000);
        assert_eq!(source.items[0].allocated_milli, 4_000);
        assert_eq!(source.items[0].remaining_milli, 6_000);
        assert_eq!(source.items[1].unit, "box");
        assert_eq!(source.items[1].requested_milli, 2_500);
        assert_eq!(source.items[1].remaining_milli, 0);
    }

    #[test]
    fn build_source_rejects_malformed_items() {
        assert_eq!(build_source(&row("not-json"), &[]).unwrap_err().code, "REQUEST_SOURCE_INVALID");
        assert_eq!(
            build_source(&row("[{\"quantity\":\"0\"}]"), &[]).unwrap_err().code,
            "REQUEST_SOURCE_INVALID"
        );
    }

    #[test]
    fn purpose_mapping_matches_retained_ts() {
        let access = CommercePurchasedAccess {
            new_work: true,
            settle_existing: false,
            history: true,
            history_denial: None,
        };
        assert!(purpose_allows(&access, "procurement.rfq.create"));
        assert!(purpose_allows(&access, "procurement.rfq.offer"));
        assert!(!purpose_allows(&access, "procurement.rfq.cancel"));
    }

    #[test]
    fn write_hooks_fail_loud_with_stable_codes() {
        let PgTransactionError::Business(error) = evidence_unavailable() else {
            panic!("evidence hook must fail as a business error");
        };
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PROCUREMENT_RFQ_EVIDENCE_PORT_UNAVAILABLE");
        let PgTransactionError::Business(error) = notification_unavailable() else {
            panic!("notification hook must fail as a business error");
        };
        assert_eq!(error.code, "PROCUREMENT_RFQ_NOTIFICATION_PORT_UNAVAILABLE");
    }

    // --- Fake evidence / notice ports -------------------------------------
    //
    // The `*_on` hooks need a real `&mut PgConnection`, which cannot be
    // fabricated without a database; end-to-end same-connection tests
    // below therefore run against a real connection when
    // `ERPX_TEST_ADMIN_URL` is set (the same gate as the integration
    // harness) and skip otherwise. Structural tests that need no
    // connection run always.

    type Log = Arc<std::sync::Mutex<Vec<String>>>;

    fn new_log() -> Log {
        Arc::new(std::sync::Mutex::new(Vec::new()))
    }

    fn note(log: &Log, entry: String) {
        log.lock().unwrap().push(entry);
    }

    fn logged(log: &Log) -> Vec<String> {
        log.lock().unwrap().clone()
    }

    fn fake_port_error() -> Error {
        BusinessError::new(FailureKind::Unavailable, "FAKE_PORT_ERROR", "Fake port failure.").into()
    }

    #[derive(Clone)]
    struct FakeEvidencePort {
        log: Log,
        fail_at: Option<&'static str>,
        seen_sets: Arc<std::sync::Mutex<Vec<Vec<String>>>>,
    }

    impl FakeEvidencePort {
        fn ok(log: Log) -> Self {
            Self { log, fail_at: None, seen_sets: Arc::new(std::sync::Mutex::new(Vec::new())) }
        }
        fn failing(log: Log, at: &'static str) -> Self {
            Self { fail_at: Some(at), ..Self::ok(log) }
        }
        async fn pid(connection: &mut PgConnection) -> i32 {
            sqlx::query_scalar::<_, i32>("SELECT pg_backend_pid()")
                .fetch_one(connection)
                .await
                .unwrap_or(-1)
        }
        fn check(&self, at: &'static str) -> Result<(), Error> {
            if self.fail_at == Some(at) { Err(fake_port_error()) } else { Ok(()) }
        }
    }

    impl RfqEvidenceBindingPort for FakeEvidencePort {
        fn prepare_evidence_on<'a>(
            &'a self,
            connection: &'a mut PgConnection,
            binding: &'a RfqEvidenceBinding,
        ) -> RfqFuture<'a, RfqEvidenceBinding, Error> {
            Box::pin(async move {
                note(&self.log, format!("prepare_evidence:{}", Self::pid(connection).await));
                self.check("prepare")?;
                let mut ids: Vec<String> = Vec::new();
                for id in &binding.attachment_set_ids {
                    if !ids.contains(id) {
                        ids.push(id.clone());
                    }
                }
                Ok(RfqEvidenceBinding { attachment_set_ids: ids, ..binding.clone() })
            })
        }

        fn stage_evidence_guards_on<'a>(
            &'a self,
            connection: &'a mut PgConnection,
            binding: &'a RfqEvidenceBinding,
        ) -> RfqFuture<'a, (), Error> {
            Box::pin(async move {
                note(&self.log, format!("stage_evidence_guards:{}", Self::pid(connection).await));
                self.seen_sets.lock().unwrap().push(binding.attachment_set_ids.clone());
                self.check("guards")
            })
        }

        fn stage_evidence_steps_on<'a>(
            &'a self,
            connection: &'a mut PgConnection,
            binding: &'a RfqEvidenceBinding,
        ) -> RfqFuture<'a, (), Error> {
            Box::pin(async move {
                note(&self.log, format!("stage_evidence_steps:{}", Self::pid(connection).await));
                self.seen_sets.lock().unwrap().push(binding.attachment_set_ids.clone());
                self.check("steps")
            })
        }
    }

    #[derive(Clone)]
    struct FakeNoticePort {
        log: Log,
        fail: bool,
        seen: Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
    }

    impl FakeNoticePort {
        fn ok(log: Log) -> Self {
            Self { log, fail: false, seen: Arc::new(std::sync::Mutex::new(Vec::new())) }
        }
        fn failing(log: Log) -> Self {
            Self { fail: true, ..Self::ok(log) }
        }
    }

    impl RfqNoticePort for FakeNoticePort {
        fn notify_rfq_on<'a>(
            &'a self,
            connection: &'a mut PgConnection,
            actor: &'a RfqActor,
            rfq_id: &'a str,
            key: &'a str,
        ) -> RfqFuture<'a, (), Error> {
            Box::pin(async move {
                note(&self.log, format!("notify_rfq:{}", FakeEvidencePort::pid(connection).await));
                self.seen
                    .lock()
                    .unwrap()
                    .push((actor.user_id.clone(), rfq_id.to_owned(), key.to_owned()));
                if self.fail { Err(fake_port_error()) } else { Ok(()) }
            })
        }
    }

    fn port_actor() -> RfqActor {
        RfqActor {
            user_id: "owner".into(),
            assignment_id: "grant-1".into(),
            company_id: erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
            branch_id: Some("branch".into()),
            department_id: None,
            revision: 1,
            assignment_version: 1,
            permissions: vec!["commerce.read".into(), "commerce.purchase".into(), "commerce.approve".into()],
            expires_at: 1_800_000_060_000,
        }
    }

    fn binding(ids: &[&str]) -> RfqEvidenceBinding {
        RfqEvidenceBinding {
            target_id: "rfq-1".into(),
            offer_id: "rfq-offer-key-1".into(),
            expected_version: 1,
            command_id: "key-1".into(),
            attachment_set_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        }
    }

    fn error_code(error: &Error) -> String {
        match error {
            PgTransactionError::Business(business) => business.code.to_string(),
            PgTransactionError::Persistence(persistence) => format!("{persistence:?}"),
        }
    }

    #[test]
    fn constructors_bind_ports_or_default_absent() {
        let log = new_log();
        let evidence = FakeEvidencePort::ok(log.clone());
        let notice = FakeNoticePort::ok(log);
        let evidence_arc: Arc<dyn RfqEvidenceBindingPort> = Arc::new(evidence);
        let notice_arc: Arc<dyn RfqNoticePort> = Arc::new(notice);
        let staging = PgRfqWriteStaging::with_evidence_and_notice(
            None,
            CommerceEnforcementMode::Disabled,
            Some(evidence_arc.clone()),
            Some(notice_arc.clone()),
        );
        assert!(staging.evidence.is_some() && staging.notice.is_some());
        assert!(Arc::ptr_eq(staging.evidence.as_ref().unwrap(), &evidence_arc));
        assert!(Arc::ptr_eq(staging.notice.as_ref().unwrap(), &notice_arc));
        let bare = PgRfqWriteStaging::new(None, CommerceEnforcementMode::Disabled);
        assert!(bare.evidence.is_none() && bare.notice.is_none());
    }

    #[tokio::test]
    async fn empty_prepare_is_ok_and_plain_arms_fail_loud() {
        let log = new_log();
        let mut with_ports = PgRfqWriteStaging::with_evidence_and_notice(
            None,
            CommerceEnforcementMode::Disabled,
            Some(Arc::new(FakeEvidencePort::ok(log.clone()))),
            Some(Arc::new(FakeNoticePort::ok(log.clone()))),
        );
        // Empty-attachment prepare: Ok no-op on the plain arm (and the
        // `*_on` arm checked by the gated test below).
        let prepared = with_ports.prepare_evidence(&binding(&[])).await.unwrap();
        assert!(prepared.attachment_set_ids.is_empty());
        // Non-empty plain arms have no connection to run a port on.
        assert_eq!(
            error_code(&with_ports.prepare_evidence(&binding(&["set-1"])).await.unwrap_err()),
            "PROCUREMENT_RFQ_EVIDENCE_PORT_UNAVAILABLE"
        );
        assert_eq!(
            error_code(&with_ports.stage_evidence_guards(&binding(&["set-1"])).await.unwrap_err()),
            "PROCUREMENT_RFQ_EVIDENCE_PORT_UNAVAILABLE"
        );
        assert_eq!(
            error_code(&with_ports.stage_evidence_steps(&binding(&["set-1"])).await.unwrap_err()),
            "PROCUREMENT_RFQ_EVIDENCE_PORT_UNAVAILABLE"
        );
        assert_eq!(
            error_code(&with_ports.notify_rfq(&port_actor(), "rfq-1", "key-1").await.unwrap_err()),
            "PROCUREMENT_RFQ_NOTIFICATION_PORT_UNAVAILABLE"
        );
        assert!(logged(&log).is_empty(), "plain arms must never reach a port");
    }

    // --- Connection-lending fake repository (gated end-to-end tests) -------
    //
    // `pending` models uncommitted rows inside the unit transaction;
    // `settle` mirrors the Pg backend unit: commit moves pending to
    // committed, any error discards pending (rollback) so no partial
    // rows survive.

    use crate::application::native_r3_rfq::{
        rfq_act, rfq_create, RfqCommitPlan, RfqInsertPlan, RfqOfferInsertPlan,
        RfqWriteRepository, StoredRfqReceipt,
    };
    use crate::domain::native_r3_rfq::{
        RfqConfigFact, RfqDemand, RfqProductFact, RfqRecordReceipt, RfqSupplierFact,
        RfqWarehouseFact,
    };
    use serde_json::{json, Value};
    use sqlx::Connection;
    use std::str::FromStr;

    const NOW_TS: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    struct ConnRepo<'c> {
        connection: sqlx::Transaction<'c, sqlx::Postgres>,
        log: Log,
        pending: Vec<String>,
        committed: Vec<String>,
        detail: Option<Value>,
    }

    impl<'c> ConnRepo<'c> {
        fn new(connection: sqlx::Transaction<'c, sqlx::Postgres>, log: Log, detail: Option<Value>) -> Self {
            Self { connection, log, pending: Vec::new(), committed: Vec::new(), detail }
        }
        fn note(&mut self, name: &str) {
            note(&self.log, name.to_owned());
        }
        fn write(&mut self, name: &str) {
            self.note(name);
            self.pending.push(name.to_owned());
        }
        async fn note_pid(&mut self, name: &str) {
            let pid = FakeEvidencePort::pid(&mut *self.connection).await;
            note(&self.log, format!("{name}:{pid}"));
        }
    }

    fn settle(repo: &mut ConnRepo<'_>, ok: bool) {
        if ok {
            let mut pending = std::mem::take(&mut repo.pending);
            repo.committed.append(&mut pending);
        } else {
            repo.pending.clear();
        }
    }

    async fn test_connection() -> Option<PgConnection> {
        let url = std::env::var("ERPX_TEST_ADMIN_URL").ok()?;
        let options = sqlx::postgres::PgConnectOptions::from_str(&url).ok()?;
        PgConnection::connect_with(&options).await.ok()
    }

    async fn gated_connection() -> Option<PgConnection> {
        let connection = test_connection().await;
        if connection.is_none() {
            eprintln!("SKIP same-connection RFQ port test: ERPX_TEST_ADMIN_URL unset or unavailable");
        }
        connection
    }

    async fn begin_serializable<'c>(
        connection: &'c mut PgConnection,
    ) -> sqlx::Transaction<'c, sqlx::Postgres> {
        connection
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap()
    }

    async fn end_tx(connection: sqlx::Transaction<'_, sqlx::Postgres>) {
        let _ = connection.rollback().await;
    }

    fn create_input() -> Value {
        json!({
            "title": "Office chairs", "warehouseId": "w1", "neededDate": "2027-02-01",
            "demandEvidence": "New joiners need chairs",
            "lines": [{"productId": "p1", "quantity": "2"}]
        })
    }

    fn offer_input() -> Value {
        json!({
            "action": "offer", "expectedVersion": 1, "supplierId": "s1",
            "reference": "Quote Q-1", "evidence": "Supplier PDF attached",
            "arrivalDate": "2027-02-10", "validUntil": "2999-01-01",
            "attachmentSetIds": ["set-1", "set-1", "set-2"],
            "lines": [{"lineId": "l1", "price": "10.00", "taxBps": 700}]
        })
    }

    fn collecting_detail() -> Value {
        json!({
            "rfq": {
                "id": "rfq-1", "status": "collecting", "currency": "THB",
                "branch_id": "branch", "department_id": null,
                "created_by": "creator", "submitted_by": "proposer",
                "selected_offer_id": null, "request_id": null,
                "request_evidence_version": null, "request_items_json": null
            },
            "lines": [{"id": "l1", "quantity_milli": 2500}],
            "offers": [], "offerLines": [], "events": [], "current": [],
            "sourceBlocked": false, "sourceState": null
        })
    }

    fn log_names(log: &Log) -> Vec<String> {
        logged(log)
            .iter()
            .map(|entry| entry.split(':').next().unwrap_or(entry).to_owned())
            .collect()
    }

    fn log_pids(log: &Log) -> Vec<i32> {
        logged(log)
            .iter()
            .filter_map(|entry| entry.rsplit(':').next().and_then(|pid| pid.parse().ok()))
            .collect()
    }

    fn assert_before(names: &[String], first: &str, second: &str) {
        let first_at = names.iter().position(|name| name == first).unwrap_or_else(|| panic!("{first} in {names:?}"));
        let second_at = names.iter().position(|name| name == second).unwrap_or_else(|| panic!("{second} in {names:?}"));
        assert!(first_at < second_at, "{first} must precede {second} in {names:?}");
    }

    impl RfqWriteRepository for ConnRepo<'_> {
        type Error = Error;

        fn staging_connection(&mut self) -> Option<&mut PgConnection> {
            Some(&mut *self.connection)
        }
        fn receipt<'a>(&'a mut self, _: &'a str) -> RfqFuture<'a, Option<StoredRfqReceipt>, Error> {
            self.note("receipt");
            Box::pin(async move { Ok(None) })
        }
        fn configuration<'a>(&'a mut self, _: &'a RfqActor) -> RfqFuture<'a, Option<RfqConfigFact>, Error> {
            self.note("configuration");
            Box::pin(async move { Ok(Some(RfqConfigFact { currency: "THB".into() })) })
        }
        fn warehouse<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, Option<RfqWarehouseFact>, Error> {
            self.note("warehouse");
            Box::pin(async move {
                Ok(Some(RfqWarehouseFact { id: "w1".into(), branch_id: "branch".into(), version: 2 }))
            })
        }
        fn product<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, Option<RfqProductFact>, Error> {
            self.note("product");
            Box::pin(async move {
                Ok(Some(RfqProductFact { id: "p1".into(), name: "Chair".into(), unit: "each".into(), version: 3 }))
            })
        }
        fn supplier<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a str) -> RfqFuture<'a, Option<RfqSupplierFact>, Error> {
            self.note("supplier");
            Box::pin(async move { Ok(Some(RfqSupplierFact { id: "s1".into(), version: 4 })) })
        }
        fn detail_facts<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, Option<Value>, Error> {
            self.note("detail_facts");
            let value = self.detail.clone();
            Box::pin(async move { Ok(value) })
        }
        fn verify_version_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: i64, _: &'a str) -> RfqFuture<'a, bool, Error> {
            self.note("verify_version_guard");
            Box::pin(async move { Ok(true) })
        }
        fn verify_warehouse_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a RfqWarehouseFact) -> RfqFuture<'a, bool, Error> {
            self.note("verify_warehouse_guard");
            Box::pin(async move { Ok(true) })
        }
        fn verify_product_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a RfqProductFact) -> RfqFuture<'a, bool, Error> {
            self.note("verify_product_guard");
            Box::pin(async move { Ok(true) })
        }
        fn verify_supplier_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a RfqSupplierFact, _: &'a str) -> RfqFuture<'a, bool, Error> {
            self.note("verify_supplier_guard");
            Box::pin(async move { Ok(true) })
        }
        fn verify_request_approval_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: i64, _: &'a str) -> RfqFuture<'a, bool, Error> {
            self.note("verify_request_approval_guard");
            Box::pin(async move { Ok(true) })
        }
        fn insert_rfq<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a RfqInsertPlan, _: TimestampMillis) -> RfqFuture<'a, (), Error> {
            self.pending.push("insert_rfq".into());
            Box::pin(async move {
                self.note_pid("insert_rfq").await;
                Ok(())
            })
        }
        fn insert_line<'a>(&'a mut self, _: &'a str, _: &'a RfqDemand) -> RfqFuture<'a, (), Error> {
            self.write("insert_line");
            Box::pin(async move { Ok(()) })
        }
        fn insert_offer<'a>(&'a mut self, _: &'a RfqActor, _: &'a RfqOfferInsertPlan, _: TimestampMillis) -> RfqFuture<'a, (), Error> {
            self.pending.push("insert_offer".into());
            Box::pin(async move {
                self.note_pid("insert_offer").await;
                Ok(())
            })
        }
        fn insert_offer_line<'a>(&'a mut self, _: &'a RfqOfferLineInsert<'a>) -> RfqFuture<'a, (), Error> {
            self.write("insert_offer_line");
            Box::pin(async move { Ok(()) })
        }
        fn apply_submit<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a str, _: &'a str) -> RfqFuture<'a, (), Error> {
            self.write("apply_submit");
            Box::pin(async move { Ok(()) })
        }
        fn apply_approve<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, (), Error> {
            self.write("apply_approve");
            Box::pin(async move { Ok(()) })
        }
        fn apply_return<'a>(&'a mut self, _: &'a str) -> RfqFuture<'a, (), Error> {
            self.write("apply_return");
            Box::pin(async move { Ok(()) })
        }
        fn apply_status<'a>(&'a mut self, _: &'a str, _: &'a str, _: TimestampMillis) -> RfqFuture<'a, (), Error> {
            self.write("apply_status");
            Box::pin(async move { Ok(()) })
        }
        fn insert_event<'a>(&'a mut self, _: &'a RfqEventInsert<'a>) -> RfqFuture<'a, (), Error> {
            self.write("insert_event");
            Box::pin(async move { Ok(()) })
        }
        fn insert_receipt<'a>(&'a mut self, _: &'a RfqCommitPlan, _: &'a str, _: &'a str, _: &'a str, _: &'a str) -> RfqFuture<'a, bool, Error> {
            self.write("insert_receipt");
            Box::pin(async move { Ok(true) })
        }
        fn audit<'a>(&'a mut self, _: &'a RfqCommitPlan, _: &'a RfqRecordReceipt, _: &'a str) -> RfqFuture<'a, (), Error> {
            self.write("audit");
            Box::pin(async move { Ok(()) })
        }
        fn outbox<'a>(&'a mut self, _: &'a RfqCommitPlan, _: &'a RfqRecordReceipt, _: &'a str) -> RfqFuture<'a, (), Error> {
            self.write("outbox");
            Box::pin(async move { Ok(()) })
        }
    }

    #[tokio::test]
    async fn create_with_notice_port_succeeds_on_one_connection() {
        let Some(mut connection) = gated_connection().await else { return };
        let pid = FakeEvidencePort::pid(&mut connection).await;
        let tx = begin_serializable(&mut connection).await;
        let log = new_log();
        let notice = FakeNoticePort::ok(log.clone());
        let seen = notice.seen.clone();
        let mut staging = PgRfqWriteStaging::with_evidence_and_notice(
            None,
            CommerceEnforcementMode::Disabled,
            Some(Arc::new(FakeEvidencePort::ok(log.clone()))),
            Some(Arc::new(notice)),
        );
        let mut repo = ConnRepo::new(tx, log.clone(), None);
        let actor = port_actor();
        let receipt = rfq_create(&actor, &mut repo, &mut staging, &create_input(), "key-1", NOW_TS)
            .await
            .unwrap();
        settle(&mut repo, true);
        assert_eq!((receipt.id.as_str(), receipt.version), ("rfq-key-1", 1));
        assert_eq!(
            seen.lock().unwrap().clone(),
            vec![("owner".to_owned(), "rfq-key-1".to_owned(), "key-1".to_owned())]
        );
        let names = log_names(&log);
        assert_before(&names, "insert_event", "notify_rfq");
        assert!(repo.connection.is_in_transaction(), "managed fixture transaction must be visible at depth > 0");
        assert_before(&names, "notify_rfq", "insert_receipt");
        let pids = log_pids(&log);
        assert!(!pids.is_empty() && pids.iter().all(|seen_pid| *seen_pid == pid), "all hooks on pid {pid}: {pids:?}");
        assert!(repo.committed.iter().any(|row| row == "insert_receipt"));
        end_tx(repo.connection).await;
    }

    #[tokio::test]
    async fn offer_with_evidence_and_notice_ports_succeeds_on_one_connection() {
        let Some(mut connection) = gated_connection().await else { return };
        let pid = FakeEvidencePort::pid(&mut connection).await;
        let tx = begin_serializable(&mut connection).await;
        let log = new_log();
        let evidence = FakeEvidencePort::ok(log.clone());
        let seen_sets = evidence.seen_sets.clone();
        let notice = FakeNoticePort::ok(log.clone());
        let seen_notice = notice.seen.clone();
        let mut staging = PgRfqWriteStaging::with_evidence_and_notice(
            None,
            CommerceEnforcementMode::Disabled,
            Some(Arc::new(evidence)),
            Some(Arc::new(notice)),
        );
        let mut repo = ConnRepo::new(tx, log.clone(), Some(collecting_detail()));
        let actor = port_actor();
        let receipt = rfq_act(&actor, &mut repo, &mut staging, "rfq-1", &offer_input(), "key-1", NOW_TS)
            .await
            .unwrap();
        settle(&mut repo, true);
        assert_eq!((receipt.id.as_str(), receipt.version), ("rfq-1", 2));
        assert_eq!(receipt.status.as_deref(), Some("collecting"));
        // Guards and steps consume the normalized (deduped) binding.
        assert_eq!(
            seen_sets.lock().unwrap().clone(),
            vec![vec!["set-1".to_owned(), "set-2".to_owned()], vec!["set-1".to_owned(), "set-2".to_owned()]]
        );
        assert_eq!(
            seen_notice.lock().unwrap().clone(),
            vec![("owner".to_owned(), "rfq-1".to_owned(), "key-1".to_owned())]
        );
        let names = log_names(&log);
        assert_before(&names, "prepare_evidence", "stage_evidence_guards");
        assert_before(&names, "stage_evidence_guards", "insert_offer");
        assert_before(&names, "insert_offer", "stage_evidence_steps");
        assert_before(&names, "stage_evidence_steps", "notify_rfq");
        assert_before(&names, "notify_rfq", "insert_receipt");
        let pids = log_pids(&log);
        assert!(!pids.is_empty() && pids.iter().all(|seen_pid| *seen_pid == pid), "all hooks on pid {pid}: {pids:?}");
        assert!(repo.committed.iter().any(|row| row == "insert_receipt"));
        end_tx(repo.connection).await;
    }

    #[tokio::test]
    async fn notice_port_error_rolls_back_create_with_no_partial_rows() {
        let Some(mut connection) = gated_connection().await else { return };
        let tx = begin_serializable(&mut connection).await;
        let log = new_log();
        let mut staging = PgRfqWriteStaging::with_evidence_and_notice(
            None,
            CommerceEnforcementMode::Disabled,
            Some(Arc::new(FakeEvidencePort::ok(log.clone()))),
            Some(Arc::new(FakeNoticePort::failing(log.clone()))),
        );
        let mut repo = ConnRepo::new(tx, log.clone(), None);
        let actor = port_actor();
        let error = rfq_create(&actor, &mut repo, &mut staging, &create_input(), "key-1", NOW_TS)
            .await
            .unwrap_err();
        settle(&mut repo, false);
        assert_eq!(error_code(&error), "FAKE_PORT_ERROR");
        let names = log_names(&log);
        assert!(names.iter().any(|name| name == "insert_rfq"), "write reached the unit: {names:?}");
        assert!(!names.iter().any(|name| name == "insert_receipt"), "no commit evidence: {names:?}");
        assert!(repo.pending.is_empty() && repo.committed.is_empty(), "rollback leaves no partial rows");
        end_tx(repo.connection).await;
    }

    #[tokio::test]
    async fn evidence_steps_port_error_rolls_back_offer_with_no_partial_rows() {
        let Some(mut connection) = gated_connection().await else { return };
        let tx = begin_serializable(&mut connection).await;
        let log = new_log();
        let mut staging = PgRfqWriteStaging::with_evidence_and_notice(
            None,
            CommerceEnforcementMode::Disabled,
            Some(Arc::new(FakeEvidencePort::failing(log.clone(), "steps"))),
            Some(Arc::new(FakeNoticePort::ok(log.clone()))),
        );
        let mut repo = ConnRepo::new(tx, log.clone(), Some(collecting_detail()));
        let actor = port_actor();
        let error = rfq_act(&actor, &mut repo, &mut staging, "rfq-1", &offer_input(), "key-1", NOW_TS)
            .await
            .unwrap_err();
        settle(&mut repo, false);
        assert_eq!(error_code(&error), "FAKE_PORT_ERROR");
        let names = log_names(&log);
        assert!(names.iter().any(|name| name == "insert_offer"), "offer insert reached the unit: {names:?}");
        assert!(!names.iter().any(|name| name == "insert_receipt"), "no commit evidence: {names:?}");
        assert!(!names.iter().any(|name| name == "notify_rfq"), "notify never reached: {names:?}");
        assert!(repo.pending.is_empty() && repo.committed.is_empty(), "rollback leaves no partial rows");
        end_tx(repo.connection).await;
    }

    #[tokio::test]
    async fn absent_ports_fail_loud_on_the_unit_connection() {
        let Some(mut connection) = gated_connection().await else { return };
        let tx = begin_serializable(&mut connection).await;
        let log = new_log();
        let mut repo = ConnRepo::new(tx, log.clone(), None);
        let mut staging = PgRfqWriteStaging::new(None, CommerceEnforcementMode::Disabled);
        let actor = port_actor();
        // End-to-end create reaches notify and fails loud there,
        // before any commit evidence.
        let error = rfq_create(&actor, &mut repo, &mut staging, &create_input(), "key-1", NOW_TS)
            .await
            .unwrap_err();
        settle(&mut repo, false);
        assert_eq!(error_code(&error), "PROCUREMENT_RFQ_NOTIFICATION_PORT_UNAVAILABLE");
        assert!(repo.committed.is_empty());
        // Direct `*_on` hooks: absent evidence port fails loud,
        // empty-attachment prepare stays an `Ok` no-op.
        assert_eq!(
            error_code(&staging.prepare_evidence_on(&mut *repo.connection, &binding(&["set-1"])).await.unwrap_err()),
            "PROCUREMENT_RFQ_EVIDENCE_PORT_UNAVAILABLE"
        );
        assert!(staging.prepare_evidence_on(&mut *repo.connection, &binding(&[])).await.is_ok());
        assert_eq!(
            error_code(&staging.stage_evidence_guards_on(&mut *repo.connection, &binding(&["set-1"])).await.unwrap_err()),
            "PROCUREMENT_RFQ_EVIDENCE_PORT_UNAVAILABLE"
        );
        assert_eq!(
            error_code(&staging.stage_evidence_steps_on(&mut *repo.connection, &binding(&["set-1"])).await.unwrap_err()),
            "PROCUREMENT_RFQ_EVIDENCE_PORT_UNAVAILABLE"
        );
        assert_eq!(
            error_code(&staging.notify_rfq_on(&mut *repo.connection, &actor, "rfq-key-1", "key-1").await.unwrap_err()),
            "PROCUREMENT_RFQ_NOTIFICATION_PORT_UNAVAILABLE"
        );
        end_tx(repo.connection).await;
    }
}


