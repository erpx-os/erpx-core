//! Composition backend for the Manufacturing production posting-setup
//! subtree (`production/posting-setup/{...path}`, register entry [42]).
//!
//! Session/purchase binds are reused as-is from the landed posting
//! prerequisites/setup backends (D1 precedent, posting_prereq_bind).
//! Profiles shaping, create guards and existing-confirm orchestration
//! delegate to the landed owner cores in
//! `erpx_manufacturing_server::public::posting_setup_family`
//! (posting_profiles_view / guard_before_create /
//! created_reference_matches / unchanged_before_creation /
//! confirm_existing over ExistingConfirmRepository); finance writes go
//! through the landed finance_setup writers and the P5-exported
//! confirm_rate_writer; existing-mapping reads/commits go through the
//! commerce/finance owner read registries and the commerce owner-write
//! executor. Purchase-boundary prime/run assertions and the deferred-
//! constraint flush have no Rust counterpart (recorded G3 acceptance,
//! r55w11 ANALYSIS): units take the landed lock sets + verdicts +
//! drift re-reads exactly like the landed sibling units.
use erpx_commerce_server::public::native_commerce_lock_sql::lock_plan;
use erpx_commerce_server::public::native_commerce_read_sql::{
    RD_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE, RD_MFG_EXISTING_POSTING_SCHEMA,
    RD_MFG_EXISTING_RECEIPT_IMAGE, RD_MFG_EXISTING_SETTINGS_IMAGE, RD_MFG_INITIALIZED_RECEIPT,
    read_statement as commerce_read_statement,
};
use erpx_commerce_server::public::owner_write::{
    OwnerWriteRepository, PgOwnerWrite, execute_owner_write,
};
use erpx_commerce_server::public::posting_setup::{PostingSetupInput, current_mapping};
use erpx_finance_server::public::finance_setup::{
    CreateAccountInput, CreateChartInput, CreatePeriodInput, create_account, create_chart,
    create_period, lock_finance_setup_sources,
};
use erpx_finance_server::public::native_finance_read::{
    RD_MANUFACTURING_EXISTING_POSTING_IMAGE, read_statement as finance_read_statement,
};
use erpx_finance_server::public::native_r3_posting_prereq::{
    ConfirmRateInput, PostingAccountInput, PostingChartInput, PostingPeriodInput,
    PostingPrereqPurchasePort, PostingPrereqSession, PostingPrereqSessionPort, PostingRateInput,
    parse_posting_envelope,
};
use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
use erpx_identity_access_server::public::AccountPolicy;
use erpx_manufacturing_server::public::accounting_profile_wave3_http::{
    ProfileHttpBackend, ProfileHttpKind, ProfileHttpRequest,
};
use erpx_manufacturing_server::public::native_lane_28::{
    POSTING_REFERENCES_SQL, PostingRow, project as project_posting_references,
};
use erpx_manufacturing_server::public::posting_setup_family::{
    ExistingConfirmFacts, ExistingConfirmRepository, ExistingConfirmRequest,
    FamilyFuture, FamilyReferences,
    FamilySnapshot, FamilyState, PostingKind as FamilyKind, ProfilesFacts, confirm_existing,
    created_reference_matches, existing_source_changed, guard_before_create, guard_existing_confirm,
    posting_profiles_view,
    schema_required, unchanged_before_creation, validate_existing_confirm, validate_family_request,
};
use erpx_manufacturing_server::public::production_subtrees::{
    PostingSubtreeBackend, PostingSubtreeFuture, PostingSubtreeHttpRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, FailureKind, HoldingId, TimestampMillis,
};
use erpx_pms_server::public::feature_availability::assert_production_module_enabled_pg;
use serde_json::Value;
use sqlx::PgConnection;
use sqlx::Row;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;
type PgResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// TS Manufacturing capabilities (manufacturing-posting-prerequisites.ts:29).
const MFG_CAPABILITIES: [&str; 4] = [
    "manufacturing.materials",
    "manufacturing.costs",
    "inventory.stock-core",
    "finance.production-costing",
];
const MFG_MODULES: [&str; 3] = ["manufacturing", "inventory", "finance"];
// NOTE: prereq/setup/receipt helpers, posting_unavailable /
// posting_business / posting_conflict / permission_required /
// require_post_authority / assert_modules / RECEIPT_SQL /
// receipt_exists / envelope_bytes / the backend struct+new+resolve and
// the wave3 forward are kept VERBATIM from r54w06 [42] half (its
// :681-761, :1209-1212, :1390-1424). r54w06 `profiles_unavailable_view`
// is DELETED (domain profiles_unavailable replaces it, see B3).
// `PurchaseVerdict` import (r54w06 header) is dropped: verdicts are
// consumed via .require() on the prereq purchase_verdict result type.


// ---------------------------------------------------------------------------
// Entry [42] PostingSubtreeBackend
// ---------------------------------------------------------------------------

fn posting_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANUFACTURING_POSTING_SETUP_UNAVAILABLE",
        "The Manufacturing posting setup is unavailable.",
    )
}

fn posting_business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => posting_unavailable(),
    }
}

fn posting_conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "This action requires a Finance assignment.",
    )
}

/// TS POST authority throw order (`require_post_authority_manufacturing`
/// precedent in `manufacturing_posting_setup.rs`), permission parameterized
/// (`finance.write` for chart/account/period, `finance.approve` for rate).
fn require_post_authority(
    session: &PostingPrereqSession,
    permission: &str,
) -> Result<(), BusinessError> {
    if !session.has_permission("finance.read") || !session.has_permission(permission) {
        return Err(permission_required());
    }
    let actor = &session.actor;
    if actor.scope_kind != "holding" || actor.branch_id.is_some() || actor.department_id.is_some()
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_FINANCE_REQUIRED",
            "Use a current Company Finance assignment for initial production posting configuration.",
        ));
    }
    Ok(())
}

async fn assert_modules(connection: &mut PgConnection, company_id: &str) -> PgResult<()> {
    for module in MFG_MODULES {
        assert_production_module_enabled_pg(connection, company_id, module)
            .await
            .map_err(posting_business)?;
    }
    Ok(())
}

/// Receipt probe mirroring `RECEIPT_SQL` in
/// `manufacturing_posting_setup.rs` (same five predicates, `$n` binds).
const RECEIPT_SQL: &str = "SELECT record_id FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4";

async fn receipt_exists(
    connection: &mut PgConnection,
    session: &PostingPrereqSession,
    operation: &str,
    key: &str,
) -> PgResult<bool> {
    let row = sqlx::query(RECEIPT_SQL)
        .bind(key)
        .bind(operation)
        .bind(&session.actor.user_id)
        .bind(&session.actor.company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(posting_unavailable()))?;
    Ok(row.is_some())
}



/// Postgres Manufacturing posting-subtree backend for one Holding pool.
/// Session/purchase binds reused as-is (D1 precedent); `wave3` is the
/// mounted accounting-profile writer (`ManufacturingProfileBackend`),
/// `None` only when the deployment has no wave-3 target (fail-closed 503
/// parity with TS `nativeManufacturingWave3Available()`).
pub(crate) struct ManufacturingPostingSubtreeBackend {
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    sessions: Arc<dyn PostingPrereqSessionPort>,
    purchases: Arc<dyn PostingPrereqPurchasePort>,
    wave3: Option<Arc<dyn ProfileHttpBackend>>,
}

impl ManufacturingPostingSubtreeBackend {
    pub(crate) fn new(
        pool: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        sessions: Arc<dyn PostingPrereqSessionPort>,
        purchases: Arc<dyn PostingPrereqPurchasePort>,
        wave3: Option<Arc<dyn ProfileHttpBackend>>,
    ) -> Self {
        Self {
            pool,
            clock,
            sessions,
            purchases,
            wave3,
        }
    }

    async fn resolve(
        &self,
        request: &PostingSubtreeHttpRequest<'_>,
    ) -> Result<PostingPrereqSession, BusinessError> {
        self.sessions
            .resolve(request.host, request.holding_slug, request.headers)
            .await
    }

}

fn envelope_bytes(input: &Value) -> Result<Vec<u8>, BusinessError> {
    serde_json::to_vec(input).map_err(|_| posting_unavailable())
}

impl PostingSubtreeBackend for ManufacturingPostingSubtreeBackend {
    fn profiles<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
    ) -> PostingSubtreeFuture<'a, Value> {
        Box::pin(async move { self.profiles_unit(request).await })
    }

    /// GAP [42]-G1 (REPORT): no Rust existing-mapping read/confirm port at
    /// HEAD. TS owners `manufacturing-existing-posting-setup.ts`
    /// (commerce read/confirm + snapshot over mapping/finance/documents/
    /// production/stock/financial-history, `contextKey`, receipt image
    /// `commerce_rd_mfg_existing_receipt_image`, owner-write statement
    /// `mfg_existing_posting_confirmation` — statement kind already exists
    /// in `modules/commerce/server/src/domain/owner_write.rs:60`) must be
    /// ported behind P3 first. Fail closed until then.
fn existing<'a>(
    &'a self,
    request: PostingSubtreeHttpRequest<'a>,
) -> PostingSubtreeFuture<'a, Value> {
    Box::pin(async move { self.existing_view_unit(request).await })
}

    fn confirm_existing<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        let key = key.to_owned();
        Box::pin(async move {
            self.existing_confirm_unit(request, input, &key).await
        })
    }

    fn create_chart<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        let key = key.to_owned();
        Box::pin(async move {
            let bytes = envelope_bytes(&input)?;
            let envelope = parse_posting_envelope::<PostingChartInput>(&bytes)?;
            let setup = envelope.input.into_setup()?;
            if setup.base_currency != "THB" {
                return Err(BusinessError::invalid(
                    "VALIDATION_FAILED",
                    "The original production adapter requires a THB functional chart.",
                ));
            }
            let family = validate_family_request(FamilyKind::Chart, &input)?;
            self.create_prereq(
                request,
                FamilyKind::Chart,
                family.input,
                family.context_key,
                key,
                Some(setup),
                None,
                None,
                None,
            )
            .await
        })
    }

    fn create_account<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        let key = key.to_owned();
        Box::pin(async move {
            let bytes = envelope_bytes(&input)?;
            let envelope = parse_posting_envelope::<PostingAccountInput>(&bytes)?;
            let setup = envelope.input.into_setup()?;
            let family = validate_family_request(FamilyKind::Account, &input)?;
            self.create_prereq(
                request,
                FamilyKind::Account,
                family.input,
                family.context_key,
                key,
                None,
                Some(setup),
                None,
                None,
            )
            .await
        })
    }

    fn create_period<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        let key = key.to_owned();
        Box::pin(async move {
            let bytes = envelope_bytes(&input)?;
            let envelope = parse_posting_envelope::<PostingPeriodInput>(&bytes)?;
            let setup = envelope.input.into_setup()?;
            let family = validate_family_request(FamilyKind::Period, &input)?;
            self.create_prereq(
                request,
                FamilyKind::Period,
                family.input,
                family.context_key,
                key,
                None,
                None,
                Some(setup),
                None,
            )
            .await
        })
    }

    fn confirm_rate<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        let key = key.to_owned();
        Box::pin(async move {
            let bytes = envelope_bytes(&input)?;
            let envelope = parse_posting_envelope::<PostingRateInput>(&bytes)?;
            let setup = envelope.input.into_setup()?;
            let family = validate_family_request(FamilyKind::Rate, &input)?;
            self.create_prereq(
                request,
                FamilyKind::Rate,
                family.input,
                family.context_key,
                key,
                None,
                None,
                None,
                Some(setup),
            )
            .await
        })
    }

    fn accounting_available(&self) -> bool {
        self.wave3.is_some()
    }

    /// Wave-3 forward mirroring `ProductionRootBackendImpl::
    /// accounting_command` (`manufacturing.rs`): kind map from
    /// `review_id`, `CommandKey::new(key)`, `ProfileHttpBackend::command`.
    /// `Ok(None)` only when no wave-3 backend is bound (router 503).
    fn accounting_profile<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        review_id: Option<&'a str>,
        input: &'a Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Option<Value>> {
        let review_id = review_id.map(str::to_owned);
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let Some(wave3) = self.wave3.clone() else {
                return Ok(None);
            };
            let kind = match &review_id {
                Some(id) => ProfileHttpKind::Review {
                    profile_id: id.clone(),
                },
                None => ProfileHttpKind::Create,
            };
            let command_key = CommandKey::new(key)?;
            let response = wave3
                .command(ProfileHttpRequest {
                    host: request.host,
                    holding_slug: request.holding_slug,
                    headers: request.headers,
                    kind,
                    body: &input,
                    key: Some(&command_key),
                })
                .await?;
            Ok(Some(response.data))
        })
    }
}

/// PDA constructor for entry [42]; session/purchase binds follow the
/// `manufacturing_posting_setup_backend` D1 precedent exactly.
pub(crate) fn posting_subtree_backend(
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
    wave3: Option<Arc<dyn ProfileHttpBackend>>,
) -> Arc<ManufacturingPostingSubtreeBackend> {
    Arc::new(ManufacturingPostingSubtreeBackend::new(
        pool,
        clock,
        Arc::new(crate::posting_prereq_bind::PostingPrereqSessionAdapter::new(authorizer, policy)),
        Arc::new(crate::posting_prereq_bind::PostingPrereqPurchaseAdapter::new(holding)),
        wave3,
    ))
}

fn family_snapshot(
    refs: &crate::manufacturing_posting_prereq::Refs,
    state: &crate::manufacturing_posting_prereq::PostingState,
    context_key: &str,
) -> FamilySnapshot {
    FamilySnapshot {
        references: FamilyReferences {
            chart: refs
                .charts
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.id, "name": row.name,
                        "base_currency": row.base_currency, "status": row.status,
                        "version": row.version, "source": row.source,
                    })
                })
                .collect(),
            account: refs
                .accounts
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.id, "chart_id": row.chart_id, "code": row.code,
                        "name": row.name, "category": row.category,
                        "currency": row.currency, "control_kind": row.control_kind,
                        "status": row.status, "version": row.version,
                        "source": row.source,
                    })
                })
                .collect(),
            period: refs
                .periods
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.id, "name": row.name, "start_date": row.start_date,
                        "end_date": row.end_date, "state": row.state,
                        "version": row.version, "source": row.source,
                    })
                })
                .collect(),
            rate: refs
                .rates
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.id, "currency": row.currency,
                        "effective_date": row.effective_date,
                        "currency_per_usd": row.currency_per_usd,
                        "confirmed_at": row.confirmed_at, "source": row.source,
                    })
                })
                .collect(),
            money: refs
                .money
                .iter()
                .map(|row| serde_json::json!({"kind": row.kind, "source": row.source}))
                .collect(),
        },
        state: FamilyState {
            configured: state.configured,
            history: state.history,
            chart_id: state.chart_id.clone(),
            context_key: context_key.to_owned(),
        },
    }
}


const PROFILES_SQL: &str = "SELECT p.id,p.company_id,p.chart_id,p.currency,p.inventory_account_id,p.wip_account_id,p.labor_account_id,p.overhead_account_id,p.scrap_account_id,p.status,p.version,p.created_by,to_jsonb(p)::text source FROM manufacturing_accounting_profiles p WHERE p.company_id=$1 ORDER BY p.updated_at DESC";

impl ManufacturingPostingSubtreeBackend {
    async fn profiles_unit(
        &self,
        request: PostingSubtreeHttpRequest<'_>,
    ) -> Result<Value, BusinessError> {
        let session = self.resolve(&request).await?;
        let actor = &session.actor;
        if actor.scope_kind != "holding"
            || actor.branch_id.is_some()
            || actor.department_id.is_some()
            || !session.has_permission("finance.read")
        {
            return Ok(erpx_manufacturing_server::public::posting_setup_family::profiles_unavailable(
                &actor.company_id.clone(),
                "authority-required",
            ));
        }
        let purchases = self.purchases.clone();
        let sessions = self.sessions.clone();
        let host = request.host.to_owned();
        let holding_slug = request.holding_slug.to_owned();
        let headers = request.headers.clone();
        let company_id = actor.company_id.clone();
        let company_for_unit = company_id.clone();
        let session_for_unit = session.clone();
        let view = PgUnitOfWork::new(self.pool.clone())
            .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let purchases = purchases.clone();
                let sessions = sessions.clone();
                let host = host.clone();
                let holding_slug = holding_slug.clone();
                let headers = headers.clone();
                let company_id = company_for_unit.clone();
                let session = session_for_unit.clone();
                Box::pin(async move {
                    lock_finance_setup_sources(&mut *connection)
                        .await
                        .map_err(posting_business)?;
                    assert_modules(&mut *connection, &company_id).await?;
                    let accesses = purchases
                        .read_purchased_accesses(
                            &mut *connection,
                            erpx_finance_server::public::document_history::FinanceEnforcementMode::Enforced,
                            &company_id,
                            &MFG_CAPABILITIES,
                        )
                        .await
                        .map_err(|error| match error {
                            PgTransactionError::Business(error) => error,
                            PgTransactionError::Persistence(_) => posting_unavailable(),
                        })?;
                    let every = |axis: fn(&erpx_finance_server::public::document_history::FinancePurchasedAccess) -> bool| {
                        MFG_CAPABILITIES.iter().all(|capability| {
                            accesses
                                .get(*capability)
                                .is_some_and(|access| axis(access))
                        })
                    };
                    if !every(|access| access.history) {
                        return Ok(erpx_manufacturing_server::public::posting_setup_family::profiles_unavailable(
                            &company_id,
                            "purchase-required",
                        ));
                    }
                    let refs =
                        crate::manufacturing_posting_prereq::read_refs(&mut *connection, &company_id)
                            .await?;
                    let state = crate::manufacturing_posting_prereq::read_posting_state(
                        &mut *connection,
                        &session,
                        &refs,
                    )
                    .await?;
                    let rows = sqlx::query(PROFILES_SQL)
                        .bind(&company_id)
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| PgTransactionError::Business(posting_unavailable()))?;
                    // NativeProfile rows: parsed column object + the
                    // verbatim `source` text field (domain preimage
                    // sources + snake_case shaping both read them).
                    let mut profile_rows: Vec<Value> = Vec::new();
                    for row in &rows {
                        use sqlx::Row;
                        let source: String = row
                            .try_get("source")
                            .map_err(|_| PgTransactionError::Business(posting_unavailable()))?;
                        let mut parsed: Value = serde_json::from_str(&source)
                            .map_err(|_| PgTransactionError::Business(posting_unavailable()))?;
                        parsed
                            .as_object_mut()
                            .ok_or_else(|| PgTransactionError::Business(posting_unavailable()))?
                            .insert("source".to_owned(), Value::String(source));
                        profile_rows.push(parsed);
                    }
                    // Final authority compare on the commerce tuple
                    // (TS authorityImage(current/final)); can* flags
                    // derive from the re-resolved current (C3).
                    let current = crate::manufacturing_posting_prereq::resolve_drift(
                        &sessions,
                        &host,
                        &holding_slug,
                        &headers,
                    )
                    .await?;
                    if existing_authority_image(&session) != existing_authority_image(&current) {
                        return Err(posting_conflict(
                            "MANUFACTURING_POSTING_CONTEXT_CHANGED",
                            "Current Company Finance authority changed.",
                        )
                        .into());
                    }
                    crate::manufacturing_posting_prereq::purchase_verdict(
                        &accesses,
                        &MFG_CAPABILITIES,
                        erpx_finance_server::public::document_history::FinanceCapabilityPurpose::History,
                    )?
                    .require()?;
                    let snapshot_image = format!(
                        "[{},{}]",
                        refs.rows_json(),
                        crate::manufacturing_posting_prereq::state_json(&state)
                    );
                    let facts = ProfilesFacts {
                        company_id: company_id.clone(),
                        user_id: session.actor.user_id.clone(),
                        // Outer gate above is the TS actor gate; inside
                        // the unit both landed gates are already passed
                        // (history checked with TS short-circuit order).
                        authority_ok: true,
                        purchase_history_ok: true,
                        can_review: current.has_permission("finance.approve"),
                        can_write: current.has_permission("finance.write"),
                        active: every(|access| access.new_work),
                        settle: every(|access| access.settle_existing),
                        authority_image: existing_authority_image(&current),
                        refs_image: snapshot_image,
                        configured: state.configured,
                        unsupported_existing_mapping: state.unsupported_existing_mapping,
                        chart_id: state.chart_id.clone(),
                        inventory_account_id: state.inventory_account_id.clone(),
                        charts: refs
                            .charts
                            .iter()
                            .map(|chart| {
                                serde_json::json!({
                                    "id": chart.id, "name": chart.name,
                                    "base_currency": chart.base_currency,
                                    "status": chart.status,
                                })
                            })
                            .collect(),
                        accounts: refs
                            .accounts
                            .iter()
                            .map(|account| {
                                serde_json::json!({
                                    "id": account.id, "chart_id": account.chart_id,
                                    "code": account.code, "name": account.name,
                                    "category": account.category,
                                    "currency": account.currency,
                                    "control_kind": account.control_kind,
                                    "status": account.status,
                                })
                            })
                            .collect(),
                        profiles: profile_rows,
                    };
                    Ok(posting_profiles_view(
                        &facts,
                        &|preimage| crate::manufacturing_posting_prereq::sha256_hex(preimage),
                    ))
                })
            })
            .await
            .map_err(posting_business)?;
        Ok(view)
    }
}


// Section 1 — planned-read helpers (owner registries, `?` -> $n)
// -------------------------------------------------------------------

const EXISTING_OPERATION: &str = "commerce.manufacturing-posting-setup.confirm-existing";
const EXISTING_MARKER: &str = "_manufacturingExistingPostingSetup";
const EXISTING_MAPPING_FIELDS: [&str; 11] = [
    "chartId", "currency", "receivableAccountId", "payableAccountId",
    "revenueAccountId", "inventoryAccountId", "clearingAccountId",
    "cogsAccountId", "inputTaxAccountId", "outputTaxAccountId", "cashAccountId",
];

/// Registry SQL uses `?` placeholders (owner contract); sqlx on this
/// pool binds `$n`. Convert sequentially — `?::text` casts survive.
fn pg_placeholders(template: &str) -> String {
    let mut out = String::with_capacity(template.len() + 8);
    let mut n = 0usize;
    for ch in template.chars() {
        if ch == '?' {
            n += 1;
            out.push('$');
            out.push_str(&n.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn planned_unavailable() -> PgTransactionError<BusinessError> {
    PgTransactionError::Business(posting_unavailable())
}

/// First `image` text column of a planned read, or None (no row).
/// Statements: commerce_rd_mfg_existing_settings_image /
/// _receipt_image / _posting_confirmation_image (each `... image`,
/// LIMIT 1 or single settings row).
async fn planned_image(
    connection: &mut PgConnection,
    template: &'static str,
    binds: &[Option<&str>],
) -> PgResult<Option<String>> {
    let mut query = { let sql = pg_placeholders(template); sqlx::query(sqlx::AssertSqlSafe(sql.as_str())) };
    for bind in binds {
        query = query.bind(*bind);
    }
    let row = query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| planned_unavailable())?;
    match row {
        None => Ok(None),
        Some(row) => row
            .try_get::<String, _>("image")
            .map(Some)
            .map_err(|_| planned_unavailable()),
    }
}

async fn existing_settings_image(
    connection: &mut PgConnection,
    company_id: &str,
) -> PgResult<Option<String>> {
    let statement = commerce_read_statement(RD_MFG_EXISTING_SETTINGS_IMAGE)
        .ok_or_else(planned_unavailable)?;
    planned_image(connection, statement.sql, &[Some(company_id)]).await
}

/// TS `receiptImage(database, companyId, key?)`: binds
/// [operation, companyId, companyId, key?, key?] over
/// commerce_rd_mfg_existing_receipt_image (activity-ordered LIMIT 1).
async fn existing_receipt_image(
    connection: &mut PgConnection,
    company_id: &str,
    key: Option<&str>,
) -> PgResult<Option<String>> {
    let statement = commerce_read_statement(RD_MFG_EXISTING_RECEIPT_IMAGE)
        .ok_or_else(planned_unavailable)?;
    planned_image(
        connection,
        statement.sql,
        &[Some(EXISTING_OPERATION), Some(company_id), Some(company_id), key, key],
    )
    .await
}

async fn existing_confirmation_image(
    connection: &mut PgConnection,
    company_id: &str,
) -> PgResult<Option<String>> {
    let statement = commerce_read_statement(RD_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE)
        .ok_or_else(planned_unavailable)?;
    planned_image(connection, statement.sql, &[Some(company_id)]).await
}

/// TS `schema(database)`: commerce_rd_mfg_existing_posting_schema
/// (`to_regclass('commerce_mfg_existing_posting_confirmations')`).
async fn existing_schema_ready(connection: &mut PgConnection) -> PgResult<bool> {
    let statement = commerce_read_statement(RD_MFG_EXISTING_POSTING_SCHEMA)
        .ok_or_else(planned_unavailable)?;
    let row = { let sql = pg_placeholders(statement.sql); sqlx::query(sqlx::AssertSqlSafe(sql.as_str())) }
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| planned_unavailable())?;
    row.try_get::<bool, _>("ready")
        .map_err(|_| planned_unavailable())
}

/// TS initialized probe: commerce_rd_mfg_initialized_receipt
/// (initialize-operation receipt for this company).
async fn existing_initialized(
    connection: &mut PgConnection,
    company_id: &str,
) -> PgResult<bool> {
    let statement = commerce_read_statement(RD_MFG_INITIALIZED_RECEIPT)
        .ok_or_else(planned_unavailable)?;
    let mut query = { let sql = pg_placeholders(statement.sql); sqlx::query(sqlx::AssertSqlSafe(sql.as_str())) };
    query = query.bind(company_id).bind(company_id);
    let row = query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| planned_unavailable())?;
    Ok(row.is_some())
}

/// TS `manufacturingExistingPostingFinancialHistory` finance half:
/// finance_rd_manufacturing_existing_posting_image over the lane-28
/// journal/order id lists. Binds [journalsJson, ordersJson, company x3]
/// (money scope + two invalid witnesses), returns (image, invalid).
/// TS throws 503 MANUFACTURING_POSTING_SOURCE_UNAVAILABLE on no row;
/// the aggregate statement always returns one row, kept as fetch_one.
async fn existing_finance_history_image(
    connection: &mut PgConnection,
    company_id: &str,
    journal_ids_json: &str,
    order_ids_json: &str,
) -> PgResult<(String, bool)> {
    let statement = finance_read_statement(RD_MANUFACTURING_EXISTING_POSTING_IMAGE)
        .ok_or_else(planned_unavailable)?;
    let row = { let sql = pg_placeholders(statement.sql); sqlx::query(sqlx::AssertSqlSafe(sql.as_str())) }
        .bind(journal_ids_json)
        .bind(order_ids_json)
        .bind(company_id)
        .bind(company_id)
        .bind(company_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| planned_unavailable())?;
    let image = row
        .try_get::<String, _>("image")
        .map_err(|_| planned_unavailable())?;
    let invalid = row
        .try_get::<bool, _>("invalid")
        .map_err(|_| planned_unavailable())?;
    Ok((image, invalid))
}

/// TS `manufacturingExistingPostingFinancialHistory` whole:
/// lane-28 economic references on this unit (same SQL the landed
/// lane-28 axum owner runs; composition executes it directly here
/// instead of the TS HTTP transport) + finance image above.
/// image = JSON([sourceImage, financeImage]); invalid = either.
async fn read_existing_financial_history(
    connection: &mut PgConnection,
    company_id: &str,
) -> PgResult<(String, bool)> {
    let rows = sqlx::query(POSTING_REFERENCES_SQL)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| planned_unavailable())?;
    let mut postings: Vec<PostingRow> = Vec::with_capacity(rows.len());
    for row in &rows {
        postings.push(PostingRow {
            id: row.try_get("id").map_err(|_| planned_unavailable())?,
            order_id: row.try_get("order_id").map_err(|_| planned_unavailable())?,
            journal_id: row.try_get("journal_id").map_err(|_| planned_unavailable())?,
            amount_minor: row.try_get("amount_minor").map_err(|_| planned_unavailable())?,
            image: row.try_get("image").map_err(|_| planned_unavailable())?,
            proven: row.try_get("proven").map_err(|_| planned_unavailable())?,
        });
    }
    let facts = project_posting_references(postings);
    let journals = serde_json::to_string(&facts.journal_ids)
        .map_err(|_| planned_unavailable())?;
    let orders = serde_json::to_string(&facts.order_ids)
        .map_err(|_| planned_unavailable())?;
    let (finance_image, finance_invalid) =
        existing_finance_history_image(connection, company_id, &journals, &orders).await?;
    let image = format!(
        "[{},{}]",
        crate::manufacturing_posting_prereq::json_str(&facts.image),
        crate::manufacturing_posting_prereq::json_str(&finance_image)
    );
    Ok((image, facts.invalid || finance_invalid))
}

// -------------------------------------------------------------------
// Section 2 — existing snapshot + contextKey (TS snapshot/contextKey)
// -------------------------------------------------------------------

/// TS `snapshot()` bundle. `finance` is the landed root clone
/// (manufacturing_posting_setup::FinanceState, P1c) whose `image` is
/// byte-identical to TS `salesGoodsPostingFinanceState().image`:
/// JSON([references.image, editionSources, moneyResults,
/// historyResults]) — verified at HEAD read_finance_state tail.
/// `image` is TS snapshot image:
/// JSON([mapping, finance.image, documents.image, production.image,
/// stock.image, financialHistory.image]) with mapping null-able.
struct ExistingSnapshot {
    configuration: Option<Value>,
    mapping: Option<String>,
    finance: crate::manufacturing_posting_setup::FinanceState,
    financial_history_invalid: bool,
    image: String,
}

async fn read_existing_snapshot(
    connection: &mut PgConnection,
    company_id: &str,
) -> PgResult<ExistingSnapshot> {
    let configuration = current_mapping(connection, company_id)
        .await
        .map_err(|_| planned_unavailable())?;
    let mapping = existing_settings_image(connection, company_id).await?;
    let finance = crate::manufacturing_posting_setup::read_finance_state(
        connection, company_id,
    )
    .await?;
    let documents = crate::manufacturing_posting_setup::read_document_state(
        connection, company_id,
    )
    .await?;
    let production = crate::manufacturing_posting_setup::read_production_state(
        connection, company_id,
    )
    .await?;
    let stock = crate::manufacturing_posting_setup::read_stock_state(connection, company_id)
        .await?;
    let (financial_image, financial_invalid) =
        read_existing_financial_history(connection, company_id).await?;
    let mapping_json = match &mapping {
        Some(text) => crate::manufacturing_posting_prereq::json_str(text),
        None => "null".to_owned(),
    };
    let image = format!(
        "[{},{},{},{},{},{}]",
        mapping_json,
        crate::manufacturing_posting_prereq::json_str(&finance.image),
        crate::manufacturing_posting_prereq::json_str(&documents.image),
        crate::manufacturing_posting_prereq::json_str(&production.image),
        crate::manufacturing_posting_prereq::json_str(&stock.image),
        crate::manufacturing_posting_prereq::json_str(&financial_image)
    );
    Ok(ExistingSnapshot {
        configuration,
        mapping,
        finance,
        financial_history_invalid: financial_invalid,
        image,
    })
}

/// TS commerce-adapter `authorityImage(actor)` (existing file only;
/// differs from the prereq tuple): JSON([holdingId, companyId,
/// branchId, departmentId, userId, assignmentId, role,
/// authority ?? null, iam]). `iam` embeds actor.iam_json verbatim.
fn existing_authority_image(session: &PostingPrereqSession) -> String {
    let actor = &session.actor;
    format!(
        "[{},{},{},{},{},{},{},{},{}]",
        crate::manufacturing_posting_prereq::json_str(&session.holding_id),
        crate::manufacturing_posting_prereq::json_str(&actor.company_id),
        crate::manufacturing_posting_prereq::json_opt_str(&actor.branch_id),
        crate::manufacturing_posting_prereq::json_opt_str(&actor.department_id),
        crate::manufacturing_posting_prereq::json_str(&actor.user_id),
        crate::manufacturing_posting_prereq::json_str(&actor.assignment_id),
        crate::manufacturing_posting_prereq::json_str(&actor.role),
        crate::manufacturing_posting_prereq::json_authority(&session.authority),
        actor.iam_json
    )
}

/// TS `contextKey(actor, state, confirmation)`:
/// sha256(JSON([authorityImage, state.image, confirmation])).
fn existing_context_key(
    session: &PostingPrereqSession,
    snapshot: &ExistingSnapshot,
    confirmation: &Option<String>,
) -> String {
    let confirmation_json = match confirmation {
        Some(text) => crate::manufacturing_posting_prereq::json_str(text),
        None => "null".to_owned(),
    };
    crate::manufacturing_posting_prereq::sha256_hex(&format!(
        "[{},{},{}]",
        crate::manufacturing_posting_prereq::json_str(&existing_authority_image(session)),
        crate::manufacturing_posting_prereq::json_str(&snapshot.image),
        confirmation_json
    ))
}

// -------------------------------------------------------------------
// Section 3 — finance-state validation (TS validate...FinanceState)
// -------------------------------------------------------------------

/// Build the landed validator input from a mapping Value (11 fields;
/// missing/non-string -> "" so the role check fails 422, as TS).
/// context_key/reason are unused by validate_references (get() only).
fn existing_mapping_input(configuration: &Value) -> PostingSetupInput {
    let values = EXISTING_MAPPING_FIELDS
        .iter()
        .map(|field| {
            (
                (*field).to_owned(),
                configuration
                    .get(*field)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            )
        })
        .collect();
    PostingSetupInput {
        context_key: String::new(),
        values,
        reason: String::new(),
    }
}

/// TS `validateManufacturingExistingPostingFinanceState` over an
/// already-read snapshot + financial-history verdict:
/// references (chart active + 9 roles + both money scales, landed
/// posting_setup::validate_references) -> THB chart (422) ->
/// history/defaults gate (409) -> defaults chart/currency pin (409)
/// -> references re-validated with defaults account overrides.
async fn validate_existing_finance_state(
    connection: &mut PgConnection,
    session: &PostingPrereqSession,
    finance: &crate::manufacturing_posting_setup::FinanceState,
    financial_history_invalid: bool,
    configuration: &Value,
) -> PgResult<()> {
    let company_id = &session.actor.company_id;
    crate::manufacturing_posting_setup::validate_references(
        connection,
        company_id,
        &finance.refs,
        &existing_mapping_input(configuration),
    )
    .await?;
    let chart_id = configuration.get("chartId").and_then(Value::as_str).unwrap_or_default();
    let chart = finance.refs.charts.iter().find(|row| row.id == chart_id);
    if chart.map(|row| row.base_currency.as_str()) != Some("THB") {
        return Err(PgTransactionError::Business(BusinessError::invalid(
            "MANUFACTURING_CURRENCY_ADAPTER",
            "The original production accounting adapter requires a THB functional chart.",
        )));
    }
    if finance.history_invalid || finance.defaults_blocked || financial_history_invalid {
        return Err(PgTransactionError::Business(posting_conflict(
            "MANUFACTURING_POSTING_HISTORY_REQUIRES_REVIEW",
            "Reconcile the original financial source before confirming this unchanged mapping.",
        )));
    }
    if let Some(defaults) = &finance.defaults {
        if defaults.chart_id != chart_id
            || Some(defaults.currency.as_str()) != configuration.get("currency").and_then(Value::as_str)
        {
            return Err(PgTransactionError::Business(posting_conflict(
                "MANUFACTURING_POSTING_SOURCE_CHANGED",
                "Retain the actual reviewed Sales chart and document currency.",
            )));
        }
        let mut overridden = configuration.clone();
        if let Some(object) = overridden.as_object_mut() {
            object.insert(
                "receivableAccountId".to_owned(),
                Value::String(defaults.receivable_account_id.clone()),
            );
            object.insert(
                "revenueAccountId".to_owned(),
                Value::String(defaults.revenue_account_id.clone()),
            );
            let tax = defaults
                .tax_account_id
                .clone()
                .or_else(|| configuration.get("outputTaxAccountId").and_then(Value::as_str).map(str::to_owned));
            match tax {
                Some(value) => {
                    object.insert("outputTaxAccountId".to_owned(), Value::String(value));
                }
                None => {
                    object.remove("outputTaxAccountId");
                }
            }
        }
        crate::manufacturing_posting_setup::validate_references(
            connection,
            company_id,
            &finance.refs,
            &existing_mapping_input(&overridden),
        )
        .await?;
    }
    Ok(())
}

// -------------------------------------------------------------------
// Section 4 — locks (owner lock-plan registries; landed precedent)
// -------------------------------------------------------------------

/// Execute one Commerce lock-plan statement by closed kind
/// (public/native_commerce_lock_sql::lock_plan; SQL uses `?`).
/// Verified kinds: commerce_lock_posting_sources_share,
/// commerce_lock_receipts_writer,
/// commerce_lock_mfg_confirmation_writer — all 0 binds, LOCK TABLE
/// SHARE / SHARE ROW EXCLUSIVE (commerce-lock-plans.json at HEAD).
async fn exec_commerce_lock_plan(
    connection: &mut PgConnection,
    kind: &str,
) -> PgResult<()> {
    let sql = lock_plan(kind).ok_or_else(planned_unavailable)?;
    { let sql = pg_placeholders(sql); sqlx::query(sqlx::AssertSqlSafe(sql.as_str())) }
        .execute(&mut *connection)
        .await
        .map_err(|_| planned_unavailable())?;
    Ok(())
}

// TS `leases()` parity note (see ANALYSIS §locks): landed prereq
// units take only lock_finance_setup_sources; TS leases() also takes
// purchase-fence, queued-authority, scheduled-feature and per-owner
// read locks. This draft takes the finance setup lock (all units) +
// commerce posting-share plan (all units) + receipts-writer and
// mfg-confirmation-writer plans (write unit, TS positions). The
// remaining TS lease kinds resolve through the same owner lock-plan
// registries (finance/mfg/inventory/commercial/pms) — wire them at
// landing behind this helper; drift re-reads + serializable units
// bound the race window exactly as in the landed prereq units.

// -------------------------------------------------------------------
// Section 5 — confirmation commit + replay (commerce owner-write)
// -------------------------------------------------------------------

/// TS `commandFingerprint` shape (native-owner-write.ts), hand-formatted
/// in TS key order; `input` is the normalized confirm JSON text.
/// Authority fragment = session.authority Value (TS actor.authority).
fn existing_request_hash(
    session: &PostingPrereqSession,
    normalized_input_json: &str,
) -> String {
    let actor = &session.actor;
    crate::manufacturing_posting_prereq::sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{},\"authority\":{},\"company\":{},\"branch\":{},\"department\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        crate::manufacturing_posting_prereq::json_str(&actor.user_id),
        crate::manufacturing_posting_prereq::json_str(&actor.assignment_id),
        crate::manufacturing_posting_prereq::json_str(&actor.role),
        crate::manufacturing_posting_prereq::json_authority(&session.authority),
        crate::manufacturing_posting_prereq::json_str(&actor.company_id),
        crate::manufacturing_posting_prereq::json_opt_str(&actor.branch_id),
        crate::manufacturing_posting_prereq::json_opt_str(&actor.department_id),
        crate::manufacturing_posting_prereq::json_str(EXISTING_OPERATION),
        crate::manufacturing_posting_prereq::json_str(&actor.company_id),
        normalized_input_json
    ))
}

/// TS envelope authority {role, assignmentId, iam, ...authority,
/// companyId, branchId, departmentId} (authority spread = sessionId /
/// revision / assignmentVersion from the actor).
fn existing_authority_value(session: &PostingPrereqSession) -> Value {
    let actor = &session.actor;
    let iam: Value = serde_json::from_str(&actor.iam_json).unwrap_or(Value::Null);
    serde_json::json!({
        "role": actor.role,
        "assignmentId": actor.assignment_id,
        "iam": iam,
        "sessionId": actor.session_id,
        "revision": actor.revision,
        "assignmentVersion": actor.assignment_version,
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
    })
}

/// Normalized confirm input JSON in zod field order (fingerprint input).
fn existing_normalized_input(context_key: &str, reason: &str) -> String {
    format!(
        "{{\"expectedVersion\":0,\"contextKey\":{},\"reason\":{}}}",
        crate::manufacturing_posting_prereq::json_str(context_key),
        crate::manufacturing_posting_prereq::json_str(reason)
    )
}

/// TS `nativePostingCommit` non-replay arm over the landed Commerce
/// owner-write executor: ledger receipt (operation-scoped, TS
/// fingerprint + authority envelope + marker result) then the
/// `mfg_existing_posting_confirmation` INSERT...SELECT in the same
/// serializable unit (PgOwnerWrite::ready enforces it). Values are
/// the exact TS 10-tuple: [companyId, chartId, inventoryAccountId,
/// mappingText, proofJsonText, userId, now, key, operation, companyId].
/// Caller has already run guard_existing_confirm + (inside here,
/// TS order) finance-state validation.
async fn existing_commit(
    connection: &mut PgConnection,
    session: &PostingPrereqSession,
    snapshot: &ExistingSnapshot,
    request: &ExistingConfirmRequest,
    key: &str,
    now: i64,
) -> PgResult<Value> {
    let configuration = snapshot
        .configuration
        .as_ref()
        .ok_or_else(|| PgTransactionError::Business(posting_unavailable()))?;
    validate_existing_finance_state(
        connection,
        session,
        &snapshot.finance,
        snapshot.financial_history_invalid,
        configuration,
    )
    .await?;
    let company_id = &session.actor.company_id;
    let mapping_text = snapshot
        .mapping
        .clone()
        .ok_or_else(|| PgTransactionError::Business(posting_unavailable()))?;
    let mapping_value: Value = serde_json::from_str(&mapping_text)
        .map_err(|_| PgTransactionError::Business(posting_unavailable()))?;
    let expected_defaults = match &snapshot.finance.expected_sales_defaults {
        Some((id, version)) => serde_json::json!({"id": id, "version": version}),
        None => Value::Null,
    };
    let effective_service: Value = serde_json::from_str(&snapshot.finance.service)
        .unwrap_or(Value::Null);
    let proof = serde_json::json!({
        "kind": "manufacturing-existing-posting-setup",
        "companyId": company_id,
        "confirmationCommandId": key,
        "mapping": mapping_value,
        "expectedSalesDefaults": expected_defaults,
        "effectiveService": effective_service,
    });
    let proof_text = serde_json::to_string(&proof)
        .map_err(|_| PgTransactionError::Business(posting_unavailable()))?;
    let mut result = serde_json::json!({
        "id": company_id,
        "status": "confirmed-existing",
        "version": 1,
    });
    result
        .as_object_mut()
        .ok_or_else(|| PgTransactionError::Business(posting_unavailable()))?
        .insert(EXISTING_MARKER.to_owned(), proof);
    let normalized = existing_normalized_input(&request.context_key, &request.reason);
    let chart_id = configuration
        .get("chartId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let inventory_account_id = configuration
        .get("inventoryAccountId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let raw = serde_json::json!({
        "kind": "mfg-existing-posting-confirmation",
        "values": [
            company_id, chart_id, inventory_account_id, mapping_text, proof_text,
            session.actor.user_id, now, key, EXISTING_OPERATION, company_id,
        ],
        "recordId": company_id,
        "operation": EXISTING_OPERATION,
        "requestHash": existing_request_hash(session, &normalized),
        "result": result,
        "authority": existing_authority_value(session),
    });
    let command_key = CommandKey::new(key.to_owned())
        .map_err(PgTransactionError::Business)?;
    let mut repository = PgOwnerWrite::new(&mut *connection, company_id);
    execute_owner_write(
        &session.actor.user_id,
        &raw,
        Some(&command_key),
        &mut repository,
        TimestampMillis::new(now),
    )
    .await
}

/// TS `replayCommand` read-only arm: stored receipt result for this
/// key when the fingerprint matches; hash mismatch or absent receipt
/// -> None here, caller maps to existing_source_changed (TS
/// `if (!replay) throw changed()`). Cross-version note: receipts
/// written by TS pre-cutover replay only if the authority fragment
/// matches (see ANALYSIS §replay-hash); post-cutover all Rust.
async fn existing_replay(
    connection: &mut PgConnection,
    session: &PostingPrereqSession,
    request: &ExistingConfirmRequest,
    key: &str,
) -> PgResult<Option<Value>> {
    let normalized = existing_normalized_input(&request.context_key, &request.reason);
    let expected = existing_request_hash(session, &normalized);
    let mut repository = PgOwnerWrite::new(&mut *connection, &session.actor.company_id);
    let stored = repository
        .command_receipt(key)
        .await
        .map_err(posting_business)?;
    let Some(stored) = stored else {
        return Ok(None);
    };
    if stored.request_hash != expected {
        return Ok(None);
    }
    Ok(stored.result)
}

// -------------------------------------------------------------------
// Section 6 — GET existing unit (TS manufacturingExistingPostingSetup)
// -------------------------------------------------------------------

fn existing_unavailable_view(company_id: &str, reason: &str) -> Value {
    serde_json::json!({
        "companyId": company_id, "available": false, "schemaAvailable": false,
        "configured": Value::Null, "confirmed": Value::Null, "version": Value::Null,
        "canConfirm": false, "contextKey": Value::Null, "configuration": Value::Null,
        "previewChart": Value::Null, "previewAccounts": [],
        "effectiveSalesConfiguration": Value::Null,
        "expectedSalesDefaults": Value::Null, "unavailableReason": reason,
    })
}

impl ManufacturingPostingSubtreeBackend {
    /// TS `manufacturingExistingPostingSetup`: outer authority view
    /// gate, then one serializable unit — locks, finance authority
    /// (session resolve + module gate; queued re-check is the drift
    /// re-resolve below), history verdict, snapshot + schema +
    /// receipt + initialized reads, reason derivation with the
    /// finance-validation probe (409/422 -> invalid-existing-mapping),
    /// snapshot/receipt drift re-reads, history verdict require.
    /// Beta clause: session port exposes no beta fact (landed prereq
    /// recorded gap, carried unchanged).
    async fn existing_view_unit(
        &self,
        request: PostingSubtreeHttpRequest<'_>,
    ) -> Result<Value, BusinessError> {
        let session = self.resolve(&request).await?;
        let actor = &session.actor;
        if actor.scope_kind != "holding"
            || actor.branch_id.is_some()
            || actor.department_id.is_some()
            || !session.has_permission("finance.read")
            || !session.has_permission("finance.write")
        {
            return Ok(existing_unavailable_view(&actor.company_id.clone(), "authority-required"));
        }
        let purchases = self.purchases.clone();
        let company_id = actor.company_id.clone();
        let company_for_unit = company_id.clone();
        let session_for_unit = session.clone();
        let view = PgUnitOfWork::new(self.pool.clone())
            .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let purchases = purchases.clone();
                let company_id = company_for_unit.clone();
                let session = session_for_unit.clone();
                Box::pin(async move {
                    lock_finance_setup_sources(&mut *connection)
                        .await
                        .map_err(posting_business)?;
                    exec_commerce_lock_plan(&mut *connection, "commerce_lock_posting_sources_share").await?;
                    assert_modules(&mut *connection, &company_id).await?;
                    let accesses = purchases
                        .read_purchased_accesses(
                            &mut *connection,
                            erpx_finance_server::public::document_history::FinanceEnforcementMode::Enforced,
                            &company_id,
                            &MFG_CAPABILITIES,
                        )
                        .await
                        .map_err(|error| match error {
                            PgTransactionError::Business(error) => error,
                            PgTransactionError::Persistence(_) => posting_unavailable(),
                        })?;
                    let every = |axis: fn(&erpx_finance_server::public::document_history::FinancePurchasedAccess) -> bool| {
                        MFG_CAPABILITIES.iter().all(|capability| {
                            accesses.get(*capability).is_some_and(|access| axis(access))
                        })
                    };
                    if !every(|access| access.history) {
                        return Ok(existing_unavailable_view(&company_id, "purchase-required"));
                    }
                    let ready = existing_schema_ready(&mut *connection).await?;
                    let snapshot = read_existing_snapshot(&mut *connection, &company_id).await?;
                    let confirmation = existing_receipt_image(&mut *connection, &company_id, None).await?;
                    let initialized = existing_initialized(&mut *connection, &company_id).await?;
                    let mut reason: Option<&'static str> = if !ready {
                        Some("schema-required")
                    } else if snapshot.configuration.is_none() {
                        Some("mapping-required")
                    } else if initialized {
                        Some("already-manufacturing-configured")
                    } else {
                        None
                    };
                    if let Some(configuration) = &snapshot.configuration {
                        if confirmation.is_none() && reason.is_none() {
                            match validate_existing_finance_state(
                                &mut *connection,
                                &session,
                                &snapshot.finance,
                                snapshot.financial_history_invalid,
                                configuration,
                            )
                            .await
                            {
                                Ok(()) => {}
                                Err(PgTransactionError::Business(error))
                                    if matches!(error.kind, FailureKind::InvalidInput | FailureKind::Conflict) => {
                                        reason = Some("invalid-existing-mapping");
                                    }
                                Err(error) => return Err(error),
                            }
                        }
                    }
                    let snapshot_after = read_existing_snapshot(&mut *connection, &company_id).await?;
                    if snapshot.image != snapshot_after.image
                        || confirmation != existing_receipt_image(&mut *connection, &company_id, None).await?
                    {
                        return Err(PgTransactionError::Business(existing_source_changed()));
                    }
                    crate::manufacturing_posting_prereq::purchase_verdict(
                        &accesses,
                        &MFG_CAPABILITIES,
                        erpx_finance_server::public::document_history::FinanceCapabilityPurpose::History,
                    )?
                    .require()?;
                    let chart_id = snapshot
                        .configuration
                        .as_ref()
                        .and_then(|c| c.get("chartId"))
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let chart = chart_id.as_ref().and_then(|id| {
                        snapshot.finance.refs.charts.iter().find(|row| row.id == *id)
                    });
                    let preview_chart = chart.map(|row| {
                        serde_json::json!({"id": row.id, "name": row.name, "baseCurrency": row.base_currency})
                    });
                    let selected: Vec<String> = snapshot
                        .configuration
                        .as_ref()
                        .and_then(Value::as_object)
                        .map(|object| {
                            object
                                .iter()
                                .filter(|(field, _)| field.ends_with("AccountId"))
                                .filter_map(|(_, value)| value.as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default();
                    let preview_accounts: Vec<Value> = snapshot
                        .finance
                        .refs
                        .accounts
                        .iter()
                        .filter(|row| selected.contains(&row.id))
                        .map(|row| {
                            serde_json::json!({
                                "id": row.id, "code": row.code, "name": row.name,
                                "currency": row.currency.clone().unwrap_or_default(),
                            })
                        })
                        .collect();
                    let service: Value = serde_json::from_str(&snapshot.finance.service)
                        .unwrap_or(Value::Null);
                    let effective = if service.is_null() {
                        Value::Null
                    } else {
                        serde_json::json!({
                            "chartId": service.get("chart_id").and_then(Value::as_str).unwrap_or_default(),
                            "currency": service.get("currency").and_then(Value::as_str).unwrap_or_default(),
                            "receivableAccountId": service.get("receivable_account_id").and_then(Value::as_str).unwrap_or_default(),
                            "revenueAccountId": service.get("revenue_account_id").and_then(Value::as_str).unwrap_or_default(),
                            "outputTaxAccountId": service.get("output_tax_account_id").cloned().unwrap_or(Value::Null),
                        })
                    };
                    let expected = match &snapshot.finance.expected_sales_defaults {
                        Some((id, version)) => serde_json::json!({"id": id, "version": version}),
                        None => Value::Null,
                    };
                    Ok(serde_json::json!({
                        "companyId": company_id,
                        "available": true,
                        "schemaAvailable": ready,
                        "configured": snapshot.configuration.is_some(),
                        "confirmed": confirmation.is_some(),
                        "version": if confirmation.is_some() { 1 } else { 0 },
                        "canConfirm": confirmation.is_none() && reason.is_none() && every(|access| access.new_work),
                        "contextKey": existing_context_key(&session, &snapshot, &confirmation),
                        "configuration": snapshot.configuration.clone(),
                        "previewChart": preview_chart,
                        "previewAccounts": preview_accounts,
                        "effectiveSalesConfiguration": effective,
                        "expectedSalesDefaults": expected,
                        "unavailableReason": reason,
                    }))
                })
            })
            .await
            .map_err(posting_business)?;
        let current = self.resolve(&request).await?;
        if crate::manufacturing_posting_prereq::authority_drifted(&session, &current) {
            return Err(existing_source_changed());
        }
        Ok(view)
    }
}

impl ManufacturingPostingSubtreeBackend {
    #[allow(clippy::too_many_arguments)]
    async fn create_prereq(
        &self,
        request: PostingSubtreeHttpRequest<'_>,
        kind: FamilyKind,
        family_input: Value,
        context_key: String,
        key: String,
        chart_input: Option<CreateChartInput>,
        account_input: Option<CreateAccountInput>,
        period_input: Option<CreatePeriodInput>,
        rate_input: Option<ConfirmRateInput>,
    ) -> Result<Value, BusinessError> {
        let session = self.resolve(&request).await?;
        require_post_authority(&session, kind.permission())?;
        let purchases = self.purchases.clone();
        let company_id = session.actor.company_id.clone();
        let company_for_unit = company_id.clone();
        let session_for_unit = session.clone();
        let now = self.clock.now().get();
        let result = PgUnitOfWork::new(self.pool.clone())
            .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let purchases = purchases.clone();
                let company_id = company_for_unit.clone();
                let session = session_for_unit.clone();
                let context_key = context_key.clone();
                let family_input = family_input.clone();
                let key = key.clone();
                let chart_input = chart_input.clone();
                let account_input = account_input.clone();
                let period_input = period_input.clone();
                let rate_input = rate_input.clone();
                Box::pin(async move {
                    lock_finance_setup_sources(&mut *connection)
                        .await
                        .map_err(posting_business)?;
                    if kind == FamilyKind::Rate {
                        // Sibling parity (native_r3_posting_prereq_pg
                        // RATE_WRITER_LOCK_SQL): serialize same-key
                        // rate confirms so the loser replays instead
                        // of failing the fx-{key} PK insert.
                        sqlx::query("LOCK TABLE company_fx_rates IN ROW EXCLUSIVE MODE")
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| PgTransactionError::Business(posting_unavailable()))?;
                    }
                    assert_modules(&mut *connection, &company_id).await?;
                    let accesses = purchases
                        .read_purchased_accesses(
                            &mut *connection,
                            erpx_finance_server::public::document_history::FinanceEnforcementMode::Enforced,
                            &company_id,
                            &MFG_CAPABILITIES,
                        )
                        .await
                        .map_err(|error| match error {
                            PgTransactionError::Business(error) => error,
                            PgTransactionError::Persistence(_) => posting_unavailable(),
                        })?;
                    let replay = receipt_exists(&mut *connection, &session, kind.operation(), &key).await?;
                    let purpose = if replay {
                        erpx_finance_server::public::document_history::FinanceCapabilityPurpose::History
                    } else {
                        erpx_finance_server::public::document_history::FinanceCapabilityPurpose::NewWork
                    };
                    let verdict = crate::manufacturing_posting_prereq::purchase_verdict(
                        &accesses,
                        &MFG_CAPABILITIES,
                        purpose,
                    )?;
                    verdict.require()?;
                    let command_key = CommandKey::new(key.clone())?;
                    if replay {
                        // Writers replay their own receipt internally
                        // (finance_setup / confirm_rate_writer precedent).
                        return match kind {
                            FamilyKind::Chart => {
                                let input = chart_input.expect("chart arm");
                                let result = create_chart(&mut *connection, &session.actor, &command_key, &input, now).await.map_err(posting_business)?;
                                Ok(serde_json::json!({"id": result.id, "name": result.name, "baseCurrency": result.base_currency, "accountingBasis": result.accounting_basis, "companyId": result.company_id, "version": result.version}))
                            }
                            FamilyKind::Account => {
                                let input = account_input.expect("account arm");
                                let result = create_account(&mut *connection, &session.actor, &command_key, &input, now).await.map_err(posting_business)?;
                                Ok(serde_json::json!({"id": result.id, "chartId": result.chart_id, "code": result.code, "name": result.name, "category": result.category, "currency": result.currency, "isControl": result.is_control, "controlKind": result.control_kind, "companyId": result.company_id, "version": result.version}))
                            }
                            FamilyKind::Period => {
                                let input = period_input.expect("period arm");
                                let result = create_period(&mut *connection, &session.actor, &command_key, &input, now).await.map_err(posting_business)?;
                                Ok(serde_json::json!({"id": result.id, "name": result.name, "startDate": result.start_date, "endDate": result.end_date, "state": result.state, "companyId": result.company_id, "version": result.version}))
                            }
                            FamilyKind::Rate => {
                                let input = rate_input.expect("rate arm");
                                let result = erpx_finance_server::public::native_r3_posting_prereq::confirm_rate_writer(&mut *connection, &session.actor, &command_key, &input, now).await.map_err(posting_business)?;
                                serde_json::to_value(&result).map_err(|_| PgTransactionError::Business(posting_unavailable()))
                            }
                        };
                    }
                    let refs =
                        crate::manufacturing_posting_prereq::read_refs(&mut *connection, &company_id)
                            .await?;
                    let state = crate::manufacturing_posting_prereq::read_posting_state(
                        &mut *connection,
                        &session,
                        &refs,
                    )
                    .await?;
                    let expected = crate::manufacturing_posting_prereq::context_key(
                        &session,
                        &refs.image(),
                        &state,
                    );
                    let before = family_snapshot(&refs, &state, &expected);
                    guard_before_create(kind, &before.references, &before.state, &family_input)
                        .map_err(PgTransactionError::Business)?;
                    if expected != context_key {
                        return Err(posting_conflict(
                            "MANUFACTURING_POSTING_CONTEXT_CHANGED",
                            "The selected work context or posting references changed. Keep the draft and review the current prerequisites.",
                        )
                        .into());
                    }
                    let created = match kind {
                        FamilyKind::Chart => {
                            let input = chart_input.expect("chart arm");
                            let result = create_chart(&mut *connection, &session.actor, &command_key, &input, now).await.map_err(posting_business)?;
                            serde_json::json!({"id": result.id, "name": result.name, "baseCurrency": result.base_currency, "accountingBasis": result.accounting_basis, "companyId": result.company_id, "version": result.version})
                        }
                        FamilyKind::Account => {
                            let input = account_input.expect("account arm");
                            let result = create_account(&mut *connection, &session.actor, &command_key, &input, now).await.map_err(posting_business)?;
                            serde_json::json!({"id": result.id, "chartId": result.chart_id, "code": result.code, "name": result.name, "category": result.category, "currency": result.currency, "isControl": result.is_control, "controlKind": result.control_kind, "companyId": result.company_id, "version": result.version})
                        }
                        FamilyKind::Period => {
                            let input = period_input.expect("period arm");
                            let result = create_period(&mut *connection, &session.actor, &command_key, &input, now).await.map_err(posting_business)?;
                            serde_json::json!({"id": result.id, "name": result.name, "startDate": result.start_date, "endDate": result.end_date, "state": result.state, "companyId": result.company_id, "version": result.version})
                        }
                        FamilyKind::Rate => {
                            let input = rate_input.expect("rate arm");
                            let result = erpx_finance_server::public::native_r3_posting_prereq::confirm_rate_writer(&mut *connection, &session.actor, &command_key, &input, now).await.map_err(posting_business)?;
                            serde_json::to_value(&result).map_err(|_| PgTransactionError::Business(posting_unavailable()))?
                        }
                    };
                    // Created-row verification (TS createdReferenceMatches
                    // + unchangedBeforeCreation; landed domain cores).
                    let created_id = created
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let refs_after =
                        crate::manufacturing_posting_prereq::read_refs(&mut *connection, &company_id)
                            .await?;
                    let state_after = crate::manufacturing_posting_prereq::read_posting_state(
                        &mut *connection,
                        &session,
                        &refs_after,
                    )
                    .await?;
                    let after = family_snapshot(&refs_after, &state_after, &expected);
                    if !created_reference_matches(
                        kind,
                        &after.references,
                        &created_id,
                        &company_id,
                        &session.actor.user_id,
                        &family_input,
                    ) || !unchanged_before_creation(
                        &before.references,
                        &after.references,
                        kind,
                        &created_id,
                    ) {
                        return Err(posting_conflict(
                            "MANUFACTURING_POSTING_SOURCE_CHANGED",
                            "The original posting references changed while creating a prerequisite.",
                        )
                        .into());
                    }
                    if crate::manufacturing_posting_prereq::state_json(&state)
                        != crate::manufacturing_posting_prereq::state_json(&state_after)
                    {
                        return Err(posting_conflict(
                            "MANUFACTURING_POSTING_SOURCE_CHANGED",
                            "The original posting references changed before prerequisite completion.",
                        )
                        .into());
                    }
                    Ok(created)
                })
            })
            .await
            .map_err(posting_business)?;
        let current = self.resolve(&request).await?;
        if crate::manufacturing_posting_prereq::authority_drifted(&session, &current) {
            return Err(posting_conflict(
                "MANUFACTURING_POSTING_CONTEXT_CHANGED",
                "The selected Finance authority changed before prerequisite completion.",
            ));
        }
        Ok(result)
    }
}

struct ExistingConfirmRepo<'a> {
    connection: &'a mut PgConnection,
    session: &'a PostingPrereqSession,
    before: ExistingSnapshot,
    prior: Option<String>,
    now: i64,
}

impl ExistingConfirmRepository for ExistingConfirmRepo<'_> {
    type Error = PgTransactionError<BusinessError>;

    fn facts<'a>(
        &'a mut self,
    ) -> FamilyFuture<'a, ExistingConfirmFacts, Self::Error> {
        Box::pin(async move {
            let company_id = self.session.actor.company_id.clone();
            let confirmation =
                existing_receipt_image(&mut *self.connection, &company_id, None).await?;
            let initialized =
                existing_initialized(&mut *self.connection, &company_id).await?;
            let schema_available =
                existing_schema_ready(&mut *self.connection).await?;
            Ok(ExistingConfirmFacts {
                schema_available,
                configuration_present: self.before.configuration.is_some(),
                mapping_present: self.before.mapping.is_some(),
                confirmation_present: confirmation.is_some(),
                initialized,
                prior_receipt: self.prior.is_some(),
                context_key: existing_context_key(self.session, &self.before, &confirmation),
            })
        })
    }

    fn replay<'a>(
        &'a mut self,
        key: &'a str,
        request: &'a erpx_manufacturing_server::public::posting_setup_family::ExistingConfirmRequest,
    ) -> FamilyFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move {
            existing_replay(&mut *self.connection, self.session, request, key).await
        })
    }

    fn commit<'a>(
        &'a mut self,
        request: &'a erpx_manufacturing_server::public::posting_setup_family::ExistingConfirmRequest,
        key: &'a str,
    ) -> FamilyFuture<'a, Value, Self::Error> {
        Box::pin(async move {
            // existing_commit opens with validate_existing_finance_state
            // (TS validate placement: after guards, before commit).
            existing_commit(
                &mut *self.connection,
                self.session,
                &self.before,
                request,
                key,
                self.now,
            )
            .await
        })
    }
}

impl ManufacturingPostingSubtreeBackend {
    async fn existing_confirm_unit(
        &self,
        request: PostingSubtreeHttpRequest<'_>,
        input: Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let session = self.resolve(&request).await?;
        let parsed = validate_existing_confirm(&input)?;
        require_post_authority(&session, "finance.write")?;
        let purchases = self.purchases.clone();
        let key_owned = key.to_owned();
        let company_id = session.actor.company_id.clone();
        let company_for_unit = company_id.clone();
        let session_for_unit = session.clone();
        let clock = self.clock.clone();
        let result = PgUnitOfWork::new(self.pool.clone())
            .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let purchases = purchases.clone();
                let company_id = company_for_unit.clone();
                let key = key_owned.clone();
                let session = session_for_unit.clone();
                let parsed = parsed.clone();
                let raw = input.clone();
                let now = clock.now().get();
                Box::pin(async move {
                    lock_finance_setup_sources(&mut *connection)
                        .await
                        .map_err(posting_business)?;
                    exec_commerce_lock_plan(&mut *connection, "commerce_lock_posting_sources_share").await?;
                    exec_commerce_lock_plan(&mut *connection, "commerce_lock_receipts_writer").await?;
                    assert_modules(&mut *connection, &company_id).await?;
                    if !existing_schema_ready(&mut *connection).await? {
                        return Err(PgTransactionError::Business(schema_required()));
                    }
                    exec_commerce_lock_plan(&mut *connection, "commerce_lock_mfg_confirmation_writer").await?;
                    let accesses = purchases
                        .read_purchased_accesses(
                            &mut *connection,
                            erpx_finance_server::public::document_history::FinanceEnforcementMode::Enforced,
                            &company_id,
                            &MFG_CAPABILITIES,
                        )
                        .await
                        .map_err(|error| match error {
                            PgTransactionError::Business(error) => error,
                            PgTransactionError::Persistence(_) => posting_unavailable(),
                        })?;
                    let prior = existing_receipt_image(&mut *connection, &company_id, Some(&key)).await?;
                    let purpose = if prior.is_some() {
                        erpx_finance_server::public::document_history::FinanceCapabilityPurpose::History
                    } else {
                        erpx_finance_server::public::document_history::FinanceCapabilityPurpose::NewWork
                    };
                    crate::manufacturing_posting_prereq::purchase_verdict(&accesses, &MFG_CAPABILITIES, purpose)?
                        .require()?;
                    // [G3] primePurchaseBoundary + runPurchaseBoundary(before)
                    // omitted (accepted; r55w11 ANALYSIS).
                    let before = read_existing_snapshot(&mut *connection, &company_id).await?;
                    let prior_present = prior.is_some();
                    let before_image = before.image.clone();
                    let before_configuration = before.configuration.clone();
                    let committed = {
                        let mut repo = ExistingConfirmRepo {
                            connection: &mut *connection,
                            session: &session,
                            before,
                            prior,
                            now,
                        };
                        confirm_existing(&raw, &key, &company_id, &mut repo).await?
                    };
                    let expected_receipt = existing_receipt_image(&mut *connection, &company_id, Some(&key)).await?;
                    let expected_native = existing_confirmation_image(&mut *connection, &company_id).await?;
                    if expected_receipt.is_none() || expected_native.is_none() {
                        return Err(PgTransactionError::Business(existing_source_changed()));
                    }
                    // [G3] runPurchaseBoundary(after) +
                    // flushFinanceDeferredEffects omitted (accepted).
                    let after = read_existing_snapshot(&mut *connection, &company_id).await?;
                    if before_image != after.image
                        || expected_receipt != existing_receipt_image(&mut *connection, &company_id, Some(&key)).await?
                        || expected_native != existing_confirmation_image(&mut *connection, &company_id).await?
                    {
                        return Err(PgTransactionError::Business(existing_source_changed()));
                    }
                    if !prior_present {
                        // TS post-commit validate re-reads finance state.
                        let fresh = crate::manufacturing_posting_setup::read_finance_state(
                            &mut *connection, &company_id,
                        )
                        .await?;
                        let (_, fresh_invalid) =
                            read_existing_financial_history(&mut *connection, &company_id).await?;
                        if let Some(configuration) = &before_configuration {
                            validate_existing_finance_state(
                                &mut *connection,
                                &session,
                                &fresh,
                                fresh_invalid,
                                configuration,
                            )
                            .await?;
                        }
                    }
                    crate::manufacturing_posting_prereq::purchase_verdict(&accesses, &MFG_CAPABILITIES, purpose)?
                        .require()?;
                    let _ = parsed;
                    Ok(committed)
                })
            })
            .await
            .map_err(posting_business)?;
        let current = self.resolve(&request).await?;
        if crate::manufacturing_posting_prereq::authority_drifted(&session, &current) {
            return Err(existing_source_changed());
        }
        Ok(result)
    }
}
// NOTE: `let _ = parsed;` above only silences the pre-validation
// handle (the application fn re-validates `raw`); lead may drop the
// outer binding and keep the call for precedence:
//   validate_existing_confirm(&input)?;
// (result used only for TS error precedence vs require_post_authority).

