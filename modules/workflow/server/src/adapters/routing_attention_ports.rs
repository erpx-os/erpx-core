//! Production PostgreSQL binding for [`RoutingAttentionPorts`].
//!
//! Replaces the test-fake-only state behind `PgRoutingBackend`: `rows`
//! runs the pinned per-owner document-page SQL on the Holding pool,
//! `company_authority` binds [`PgCompanyAuthority`], `flow_access`
//! delegates to the composition-bound per-kind detail-reader port
//! (the retained `flow-access.ts` map), and `resolve_flow` delegates
//! to the combined resolver's authority-finalized
//! `resolve_attention_flow`, which pairs the enriched fact with its
//! `FlowViewFacts` versions. Each port call acquires its own
//! connection, so snapshot consistency is per-read, not per-scan.
//! Pool and persistence failures surface as
//! `ROUTING_ATTENTION_UNAVAILABLE`; business refusals pass through
//! verbatim so the scan's Forbidden/NotFound skip keeps working.
use crate::adapters::flow_resolution::{PgCombinedFlowResolver, PgCompanyAuthority};
use crate::application::flow_resolution::{
    CommerceFlowPurchaseGuard, CommerceOrderFlowFactsPort, CompanyAuthorityReader,
    ExpenseFlowFactsPort, ExpenseFlowGuard, InventoryFlowPurchaseGuard, InvoiceFlowFactsPort,
    InvoiceFlowGuard, JournalFlowGuard, MarkedCountAuthorityPort, RequestFlowFactsPort,
    WorkforceFlowPurchaseGuard,
};
use crate::application::routing_attention::{
    RoutingAttentionActor, RoutingAttentionPorts, RoutingFuture,
};
use crate::domain::flow_resolution::FlowResolutionActor;
use crate::domain::routing_attention::{
    FlowKind, RoutingAttentionFlow, RoutingAttentionRow, RoutingQuery,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{Column, PgPool, Row};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ROUTING_ATTENTION_UNAVAILABLE",
        "The native routing-attention owner is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn now() -> TimestampMillis {
    TimestampMillis::new(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or(0),
    )
}

/// The retained `requireFlowAccess` port: per-kind owner detail
/// readers (`getExpense`, `getLeave`, `taskDetail`, …) raising
/// Forbidden/NotFound for rows the actor may not read. Composition
/// binds the owner readers; the workflow crate cannot import them.
pub trait RoutingFlowAccessPort: Send + Sync {
    fn require_flow_access<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

/// Unbound default: fails loud per row (a non-skip Unavailable, so
/// the scan fails instead of silently dropping every row).
impl RoutingFlowAccessPort for () {
    fn require_flow_access<'a>(
        &'a self,
        _connection: &'a mut sqlx::PgConnection,
        _actor: &'a FlowResolutionActor,
        _kind: FlowKind,
        _id: &'a str,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "ROUTING_FLOW_ACCESS_PORT_UNAVAILABLE",
                "The routing flow-access port is not bound.",
            )
            .into())
        })
    }
}

/// One authority-finalized attention resolve: the enriched fact
/// paired with its record/route versions on the caller's connection.
pub trait RoutingFlowResolverPort: Send + Sync {
    fn resolve_attention<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, RoutingAttentionFlow, BusinessError>;
}

impl<
    I: InventoryFlowPurchaseGuard,
    W: WorkforceFlowPurchaseGuard,
    J: JournalFlowGuard,
    G: CommerceFlowPurchaseGuard,
    F: CommerceOrderFlowFactsPort,
    V: InvoiceFlowGuard,
    S: InvoiceFlowFactsPort,
    E: ExpenseFlowGuard,
    FE: ExpenseFlowFactsPort,
    RF: RequestFlowFactsPort,
    A: MarkedCountAuthorityPort,
> RoutingFlowResolverPort for PgCombinedFlowResolver<I, W, J, G, F, V, S, E, FE, RF, A>
{
    fn resolve_attention<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, RoutingAttentionFlow, BusinessError> {
        Box::pin(async move {
            self.resolve_attention_flow(connection, actor, kind, id, now)
                .await
        })
    }
}

/// Retained `peoplePackageEnforcementMode` mirror (same env contract
/// as the People Payroll flow guards): only `enforced` selects the
/// scoped expense page; shadow keeps the open page (its observation
/// read never changes the rows).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PeopleEnforcement {
    Disabled,
    Shadow,
    Enforced,
}

fn enforcement_from(
    mode: Option<&str>,
    environment: Option<&str>,
) -> Result<PeopleEnforcement, BusinessError> {
    let mode = match mode.unwrap_or("disabled") {
        "disabled" => PeopleEnforcement::Disabled,
        "shadow" => PeopleEnforcement::Shadow,
        "enforced" => PeopleEnforcement::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PeopleEnforcement::Disabled && environment != Some("local") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

fn people_enforcement() -> Result<PeopleEnforcement, BusinessError> {
    enforcement_from(
        std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT").ok().as_deref(),
        std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
    )
}

/// Pinned per-owner document-page SQL (`$1`=company, `$2`=after),
/// C-collation pinned for byte-wise cursor continuation: people-payroll
/// `native_read_sql`, operations `native_operations_read_sql`,
/// records `native_records_read_sql`, inventory `native_command_sql`,
/// finance `native_finance_read_sql`, commerce lane-14 `postgres`.
fn page_sql(kind: FlowKind, expense_enforced: bool) -> &'static str {
    match kind {
        FlowKind::Expense if expense_enforced => {
            "SELECT * FROM finance_expenses WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" AND EXISTS(WITH expense_company_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM expense_company_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=finance_expenses.company_id AND starts_at<=expense_company_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=finance_expenses.company_id AND retained_at<=expense_company_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='people-expenses' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=finance_expenses.company_id AND starts_at<=expense_company_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=finance_expenses.company_id AND retained_at<=expense_company_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='people' AND parent.package_version IN (1))))) ORDER BY id COLLATE \"C\" LIMIT 100"
        }
        FlowKind::Expense => {
            "SELECT * FROM finance_expenses WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" AND TRUE ORDER BY id COLLATE \"C\" LIMIT 100"
        }
        FlowKind::Leave => {
            "SELECT * FROM leave_requests WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" AND TRUE ORDER BY id COLLATE \"C\" LIMIT 100"
        }
        FlowKind::Payroll => {
            "SELECT * FROM hr_payroll_runs WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" AND TRUE ORDER BY id COLLATE \"C\" LIMIT 100"
        }
        FlowKind::StaffTask => {
            "SELECT * FROM staff_tasks WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        }
        FlowKind::Request => {
            "SELECT * FROM employee_requests WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        }
        FlowKind::Record => {
            "SELECT * FROM workspace_records WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        }
        FlowKind::StockCount => {
            "SELECT * FROM inventory_counts WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        }
        FlowKind::Transfer => {
            "SELECT * FROM inventory_transfers WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        }
        FlowKind::Order => {
            "SELECT * FROM commerce_orders WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        }
        FlowKind::Invoice => {
            "SELECT * FROM finance_invoices WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        }
        FlowKind::Journal => {
            "SELECT * FROM finance_journals WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        }
    }
}

/// Retained `Row` access: `str()` of a missing/null/non-text value is
/// the empty string; JSON scalars stringify like JS `String(value)`.
fn text_of(row: &sqlx::postgres::PgRow, name: &str) -> String {
    if let Ok(Some(value)) = row.try_get::<Option<String>, _>(name) {
        return value;
    }
    if let Ok(Some(value)) = row.try_get::<Option<serde_json::Value>, _>(name) {
        return match value {
            serde_json::Value::String(text) => text,
            other => other.to_string(),
        };
    }
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(name) {
        return value.to_string();
    }
    if let Ok(Some(value)) = row.try_get::<Option<bool>, _>(name) {
        return value.to_string();
    }
    String::new()
}

/// JS truthiness of `row.archived_at` over the text projection:
/// null (empty), `0` and `false` are falsy.
fn archived_truthy(value: &str) -> bool {
    !value.is_empty() && value != "0" && !value.eq_ignore_ascii_case("false")
}

fn optional(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_owned())
}

/// Project retained `SELECT *` fields onto the scan row exactly as
/// the TS scan reads them (`id`, `archived_at`, `source_type`, and
/// the display-title fallback fields).
fn row_from_fields(fields: &BTreeMap<String, String>) -> RoutingAttentionRow {
    let get = |name: &str| fields.get(name).map(String::as_str).unwrap_or("");
    RoutingAttentionRow {
        id: get("id").to_owned(),
        archived: archived_truthy(get("archived_at")),
        source_type: optional(get("source_type")),
        title: optional(get("title")),
        number: optional(get("number")),
        invoice_number: optional(get("invoice_number")),
        journal_number: optional(get("journal_number")),
        merchant: optional(get("merchant")),
        pay_date: optional(get("pay_date")),
    }
}

fn row_from_pg(row: &sqlx::postgres::PgRow) -> RoutingAttentionRow {
    let fields: BTreeMap<String, String> = row
        .columns()
        .iter()
        .map(|column| {
            let name = column.name().to_owned();
            (name.clone(), text_of(row, &name))
        })
        .collect();
    row_from_fields(&fields)
}

/// Production [`RoutingAttentionPorts`] over the Holding pool: the
/// composition factory hands it a pool clone plus the resolved
/// `FlowResolutionActor` (the narrow scan actor is its subset), the
/// combined resolver behind [`RoutingFlowResolverPort`], and the
/// per-kind flow-access detail readers behind
/// [`RoutingFlowAccessPort`].
pub struct PgRoutingAttentionPorts<R, G> {
    pool: PgPool,
    actor: FlowResolutionActor,
    resolver: R,
    access: G,
}

impl<R, G> PgRoutingAttentionPorts<R, G> {
    pub fn new(pool: PgPool, actor: FlowResolutionActor, resolver: R, access: G) -> Self {
        Self {
            pool,
            actor,
            resolver,
            access,
        }
    }

    pub fn resolver(&self) -> &R {
        &self.resolver
    }

    pub fn access(&self) -> &G {
        &self.access
    }
}

impl<R: RoutingFlowResolverPort, G: RoutingFlowAccessPort> RoutingAttentionPorts
    for PgRoutingAttentionPorts<R, G>
{
    fn rows<'a>(
        &'a mut self,
        company_id: &'a str,
        after: &'a str,
        query: &'a RoutingQuery,
    ) -> RoutingFuture<'a, Vec<RoutingAttentionRow>> {
        Box::pin(async move {
            let enforced = if query.kind == FlowKind::Expense {
                people_enforcement()? == PeopleEnforcement::Enforced
            } else {
                false
            };
            let mut connection = self.pool.acquire().await.map_err(|_| unavailable())?;
            let rows = sqlx::query(page_sql(query.kind, enforced))
                .bind(company_id)
                .bind(after)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(rows.iter().map(row_from_pg).collect())
        })
    }

    fn company_authority<'a>(
        &'a mut self,
        _actor: &'a RoutingAttentionActor,
    ) -> RoutingFuture<'a, bool> {
        Box::pin(async move {
            let mut connection = self.pool.acquire().await.map_err(|_| unavailable())?;
            PgCompanyAuthority
                .company_authority(&mut connection, &self.actor, now())
                .await
                .map_err(business)
        })
    }

    fn flow_access<'a>(
        &'a mut self,
        _actor: &'a RoutingAttentionActor,
        kind: FlowKind,
        id: &'a str,
    ) -> RoutingFuture<'a, ()> {
        Box::pin(async move {
            let mut connection = self.pool.acquire().await.map_err(|_| unavailable())?;
            self.access
                .require_flow_access(&mut connection, &self.actor, kind, id, now())
                .await
                .map_err(business)
        })
    }

    fn resolve_flow<'a>(
        &'a mut self,
        _actor: &'a RoutingAttentionActor,
        kind: FlowKind,
        id: &'a str,
    ) -> RoutingFuture<'a, RoutingAttentionFlow> {
        Box::pin(async move {
            let mut connection = self.pool.acquire().await.map_err(|_| unavailable())?;
            self.resolver
                .resolve_attention(&mut connection, &self.actor, kind, id, now())
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ScriptedResolver;

    impl RoutingFlowResolverPort for ScriptedResolver {
        fn resolve_attention<'a>(
            &'a self,
            _connection: &'a mut sqlx::PgConnection,
            _actor: &'a FlowResolutionActor,
            _kind: FlowKind,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, RoutingAttentionFlow, BusinessError> {
            Box::pin(async {
                Ok(RoutingAttentionFlow {
                    state: "draft".into(),
                    blocker: "Choose primary".into(),
                    can_manage: true,
                    action: Some("Approve".into()),
                    team: Some("Company".into()),
                    record_version: 7,
                    route_version: 2,
                })
            })
        }
    }

    struct ScriptedAccess;

    impl RoutingFlowAccessPort for ScriptedAccess {
        fn require_flow_access<'a>(
            &'a self,
            _connection: &'a mut sqlx::PgConnection,
            _actor: &'a FlowResolutionActor,
            _kind: FlowKind,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async { Ok(()) })
        }
    }

    fn actor() -> FlowResolutionActor {
        FlowResolutionActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            assignment_id: "assignment".into(),
            role: "owner".into(),
            branch_id: None,
            department_id: None,
            has_inventory_read: false,
            has_commerce_read: false,
            has_leave_evidence_read: false,
            has_authority_context: false,
            session_id: None,
            authority_revision: None,
            assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
            permissions: None,
            display_name: None,
        }
    }

    fn dead_ports() -> PgRoutingAttentionPorts<ScriptedResolver, ScriptedAccess> {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/erpx").unwrap();
        PgRoutingAttentionPorts::new(pool, actor(), ScriptedResolver, ScriptedAccess)
    }

    #[test]
    fn routing_attention_page_sql_pins_the_owner_literals() {
        assert_eq!(
            page_sql(FlowKind::Expense, false),
            "SELECT * FROM finance_expenses WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" AND TRUE ORDER BY id COLLATE \"C\" LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Leave, false),
            "SELECT * FROM leave_requests WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" AND TRUE ORDER BY id COLLATE \"C\" LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Payroll, false),
            "SELECT * FROM hr_payroll_runs WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" AND TRUE ORDER BY id COLLATE \"C\" LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::StaffTask, false),
            "SELECT * FROM staff_tasks WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Request, false),
            "SELECT * FROM employee_requests WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Record, false),
            "SELECT * FROM workspace_records WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::StockCount, false),
            "SELECT * FROM inventory_counts WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Transfer, false),
            "SELECT * FROM inventory_transfers WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Order, false),
            "SELECT * FROM commerce_orders WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Invoice, false),
            "SELECT * FROM finance_invoices WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Journal, false),
            "SELECT * FROM finance_journals WHERE company_id=$1 AND id COLLATE \"C\" > $2 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 100"
        );
        let scoped = page_sql(FlowKind::Expense, true);
        assert!(scoped.contains("company_package_grants"));
        assert!(scoped.contains("purchase.package_id='people-expenses'"));
        assert!(scoped.contains("parent.package_id='people'"));
        assert!(scoped.ends_with("ORDER BY id COLLATE \"C\" LIMIT 100"));
        assert_ne!(scoped, page_sql(FlowKind::Expense, false));
    }

    #[test]
    fn routing_attention_page_sql_is_byte_wise_and_bounded_for_every_kind() {
        for kind in [
            FlowKind::Expense,
            FlowKind::Leave,
            FlowKind::Payroll,
            FlowKind::StaffTask,
            FlowKind::Request,
            FlowKind::Record,
            FlowKind::StockCount,
            FlowKind::Transfer,
            FlowKind::Order,
            FlowKind::Invoice,
            FlowKind::Journal,
        ] {
            for enforced in [false, true] {
                let sql = page_sql(kind, enforced);
                assert!(
                    sql.contains("id COLLATE \"C\" > $2 COLLATE \"C\""),
                    "{kind:?} enforced={enforced}"
                );
                assert!(
                    sql.contains("ORDER BY id COLLATE \"C\" LIMIT 100"),
                    "{kind:?} enforced={enforced}"
                );
                assert!(!sql.contains("id>$2"), "{kind:?} enforced={enforced}");
            }
        }
        let mut ids = ["a", "A", "b", "B"];
        ids.sort();
        assert_eq!(ids, ["A", "B", "a", "b"]);
    }

    #[test]
    fn routing_attention_enforcement_mode_matches_the_retained_contract() {
        assert_eq!(
            enforcement_from(None, None).unwrap(),
            PeopleEnforcement::Disabled
        );
        assert_eq!(
            enforcement_from(Some("disabled"), Some("production")).unwrap(),
            PeopleEnforcement::Disabled
        );
        assert_eq!(
            enforcement_from(Some("shadow"), Some("local")).unwrap(),
            PeopleEnforcement::Shadow
        );
        assert_eq!(
            enforcement_from(Some("enforced"), Some("local")).unwrap(),
            PeopleEnforcement::Enforced
        );
        let invalid = enforcement_from(Some("loud"), Some("local")).unwrap_err();
        assert_eq!(invalid.code, "PACKAGE_ENFORCEMENT_CONFIGURATION");
        let nonlocal = enforcement_from(Some("enforced"), Some("production")).unwrap_err();
        assert_eq!(nonlocal.code, "PACKAGE_ENFORCEMENT_ENVIRONMENT");
    }

    #[test]
    fn routing_attention_row_projection_matches_the_scan_fields() {
        let fields: BTreeMap<String, String> = [
            ("id", "doc-1"),
            ("archived_at", "1700000000000000"),
            ("source_type", "expense_claim"),
            ("title", ""),
            ("number", "EXP-1"),
            ("merchant", "Cafe"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
        let row = row_from_fields(&fields);
        assert_eq!(row.id, "doc-1");
        assert!(row.archived);
        assert_eq!(row.source_type.as_deref(), Some("expense_claim"));
        assert_eq!(row.title, None);
        assert_eq!(row.display_title(), "EXP-1");

        let live: BTreeMap<String, String> = [
            ("id", "doc-2"),
            ("archived_at", "0"),
            ("invoice_number", "INV-9"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
        let row = row_from_fields(&live);
        assert!(!row.archived);
        assert_eq!(row.display_title(), "INV-9");
        assert!(!archived_truthy(""));
        assert!(!archived_truthy("false"));
        assert!(archived_truthy("true"));
    }

    #[tokio::test]
    async fn routing_attention_ports_dead_pool_pins_unavailable() {
        let narrow = RoutingAttentionActor::new("owner", "company", None, None);
        let query = RoutingQuery {
            kind: FlowKind::Expense,
            after: String::new(),
            limit: 25,
        };
        let mut ports = dead_ports();
        let error = ports.rows("company", "", &query).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "ROUTING_ATTENTION_UNAVAILABLE");

        let mut ports = dead_ports();
        let error = ports.company_authority(&narrow).await.unwrap_err();
        assert_eq!(error.code, "ROUTING_ATTENTION_UNAVAILABLE");

        let mut ports = dead_ports();
        let error = ports
            .flow_access(&narrow, FlowKind::Expense, "doc-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ROUTING_ATTENTION_UNAVAILABLE");

        let mut ports = dead_ports();
        let error = ports
            .resolve_flow(&narrow, FlowKind::Expense, "doc-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ROUTING_ATTENTION_UNAVAILABLE");
    }
}
