//! Production [`PortalAttachmentAuthority`] over the Files dispatcher.
//!
//! Composition binds one [`PgPortalAttachmentAuthority`] per Holding and
//! hands it to `PgPortalAttachmentCommands::new(pool, authority, writer,
//! holding_id, environment)`. Every read/write/withdraw decision runs the
//! single dispatch site (`authorize_attachment_target`) on the caller's
//! connection inside its Holding unit — this adapter opens no pool and
//! commits nothing, exactly like the owner ports it composes.
//!
//! Only the two ports reachable for `target_type = customer_access_binding`
//! carry real reads: the portal-binding facts port (below) and the
//! current-assignment port. Verified synthetic external-customer actors
//! short-circuit before the current-assignment read (`is_synthetic_customer_actor`),
//! and the dispatcher reaches the portal-collaboration branch first, which
//! claims `customer_access_binding` before any other family port is called.
//! Every remaining dispatcher fact port is therefore an honest fail-closed
//! stub ([`UnavailableFacts`]): reached, it refuses instead of fabricating
//! facts. Portal commands only ever target `customer_access_binding`, so a
//! stub being reached always means a caller bug, never a silent grant.
//!
//! The portal-binding read mirrors the Customer Authority owner's
//! registered statements (`RD_PORTAL_BINDING_FACTS_EXTERNAL` /
//! `RD_PORTAL_BINDING_FACTS_STAFF`, `RD_PORTAL_PURCHASE_HISTORY`,
//! `RD_PORTAL_RELEASE_ALLOWED` in `customer-authority`'s `owner_read_sql`,
//! executed there by `PgPortalBinding`) byte-for-byte, including bind order
//! and the retained `customerPortalPurchaseAllowed` gate order (disabled
//! skips, closed release refuses, shadow keeps release only, enforced reads
//! the history entitlement). Files does not depend on the customer-authority
//! crate, so the statements are mirrored here and executed on the caller's
//! connection; bind counts are pinned by unit test against the constants.
//!
//! The current-assignment read mirrors identity-access's registered
//! `pc_current_assignment_policy` statement (`SQL_CURRENT_ASSIGNMENT_POLICY`,
//! `$n` form; `modules_json::text` is the only cast added so sqlx can decode
//! the JSON column as text). No `CurrentAssignmentFactsPort` PG
//! implementation exists in this crate's dependency graph — identity owns
//! the registered plan only — so this adapter is that implementation,
//! executed on the same caller connection with the retained bind order
//! `(assignment_id, company_id, user_id, role, now, now, branch_id,
//! department_id)`. Synthetic external actors never reach it (proven by
//! test); staff-shaped facts that fall through to it fail closed through
//! the dispatcher's portal precheck because the actor carries no
//! permissions here (see `authorize`).
//!
//! Intake readiness: the scanner/preview probes are composition-owned
//! (ClamAV ping/signature age, preview executables), so the constructor
//! takes the probe as a function parameter — the same posture as
//! `document_derivative_postgres` taking its env bools. The
//! `ERPX_ATTACHMENTS_V2` / read-only / upload-freeze env verdicts stay where
//! they already belong in Files: the caller's
//! `AttachmentCreateSetEnvironment` snapshot checks them before intake, and
//! `v2_enabled_effective` arrives as the trait argument. This port only
//! ANDs `enabled` with that argument so a probe can never claim enablement
//! the caller did not grant; with no probe (`unavailable_intake_probe`) the
//! answer is always not-ready.
use crate::adapters::attachment_create_set_use_cases::AttachmentIntakeReadiness;
use crate::application::attachment_dispatcher::{
    AttachmentDispatchActor, AttachmentDispatcherPorts, DispatchedAttachmentScope,
    authorize_attachment_target,
};
use crate::application::current_attachment_actor::CurrentAssignmentFactsPort;
use crate::application::portal_attachment_commands::{
    PORTAL_COMPONENT_KIND, PORTAL_PURPOSE_KEY, PORTAL_TARGET_TYPE, PortalAttachmentAuthority,
    PortalAttachmentTargetFacts, PortalAttachmentWorkActor, PortalWithdrawFacts, valid_work_actor,
};
use crate::application::portal_collaboration_policy::{PortalBindingFactsPort, PortalBindingQuery};
use crate::domain::attachment_read::AttachmentTargetScope;
use crate::domain::current_attachment_actor::{AttachmentActorView, CurrentAssignmentFacts};
use crate::domain::portal_collaboration_policy::PortalBindingFacts;
use crate::domain::quality_hold_policy::Operation;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::{Connection, PgConnection, Row};
use std::sync::Arc;

fn owner_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_PORTAL_BINDING_UNAVAILABLE",
        "The portal binding scope is not available.",
    )
}

fn facts_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PORTAL_ATTACHMENT_FACTS_UNAVAILABLE",
        "This attachment fact source is not bound for customer portal files.",
    )
}

fn backend_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE",
        "The customer file backend is unavailable.",
    )
}

/// Mirrors the Customer Authority `customer_portal_purchase_allowed` gate
/// order. Supplied by composition at construction, never by the wire.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PortalPurchaseMode {
    Disabled,
    Shadow,
    #[default]
    Enforced,
}

/// `RD_PORTAL_BINDING_FACTS_STAFF` binds `[bindingId, companyId]`.
/// The commerce-order projection is inlined verbatim from the owner
/// contract (`commerce_orders!()`), so this statement is byte-equal to
/// the owner's registered read.
const SQL_PORTAL_BINDING_FACTS_STAFF: &str = concat!(
    "SELECT b.company_id,o.branch_id,o.department_id,b.version\n",
    "    FROM customer_access_bindings b\n",
    "    JOIN (",
    "SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders",
    ") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id\n",
    "    WHERE b.id=$1 AND b.company_id=$2\n",
    "      AND o.kind IN ('sales','quote')",
);

/// `RD_PORTAL_BINDING_FACTS_EXTERNAL` binds `[userId, email, bindingId,
/// companyId, now]` with the email already lowercased by the query builder.
const SQL_PORTAL_BINDING_FACTS_EXTERNAL: &str = concat!(
    "SELECT b.company_id,o.branch_id,o.department_id,b.version\n",
    "    FROM customer_access_bindings b\n",
    "    JOIN (",
    "SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders",
    ") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id\n",
    "    JOIN customer_access_identities i ON i.binding_id=b.id AND i.user_id=$1 AND i.email=$2\n",
    "    WHERE b.id=$3 AND b.company_id=$4 AND b.status='approved' AND b.expires_at>$5\n",
    "      AND o.kind IN ('sales','quote') AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled')",
);

/// `RD_PORTAL_RELEASE_ALLOWED` binds `[companyId]`.
const SQL_PORTAL_RELEASE_ALLOWED: &str =
    "SELECT TRUE allowed FROM (SELECT $1::text company_id) portal_release_gate\n";

/// `RD_PORTAL_PURCHASE_HISTORY` binds `[companyId]`.
const SQL_PORTAL_PURCHASE_HISTORY: &str = concat!(
    "SELECT EXISTS(WITH portal_purchase_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms),portal_purchase_scope AS MATERIALIZED(SELECT $1::text company_id) SELECT 1 FROM portal_purchase_clock,portal_purchase_scope WHERE ",
    "((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=portal_purchase_scope.company_id AND starts_at<=portal_purchase_clock.now_ms AND state<>'inactive'\n",
    "      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=portal_purchase_scope.company_id AND retained_at<=portal_purchase_clock.now_ms\n",
    "        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-portal' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=portal_purchase_scope.company_id AND starts_at<=portal_purchase_clock.now_ms AND state<>'inactive'\n",
    "      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=portal_purchase_scope.company_id AND retained_at<=portal_purchase_clock.now_ms\n",
    "        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1))))) allowed",
);

/// Identity `pc_current_assignment_policy` in `$n` form. Binds retained
/// order `[assignmentId, companyId, userId, role, now, now, branchId,
/// departmentId]`; the NULL-able selector binds accept `None`.
const SQL_CURRENT_ASSIGNMENT: &str = "SELECT a.role,a.modules_json::text AS modules_json, COALESCE((SELECT v.permissions_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' ORDER BY (r.company_id=a.company_id) DESC LIMIT 1),'[]'::jsonb)::text role_permissions, COALESCE((SELECT jsonb_agg(p.id) FROM iam_permissions p WHERE iam_role_allows(a.role,a.company_id,p.id)),'[]'::jsonb)::text permissions FROM assignments a WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 AND a.role=$4 AND iam_assignment_active(a.id,$5) AND iam_principal_active(a.user_id,a.company_id,$6) AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=$7 OR a.scope_kind='department' AND a.scope_node_id=$8) FOR SHARE OF a";

/// Retained `customerPortalPurchaseAllowed` for the `history` purpose, in
/// exact owner order on the caller's connection: `disabled` allows without
/// a query, a closed release gate refuses, `shadow` keeps release only,
/// `enforced` additionally reads the history entitlement for the row's
/// own Company.
async fn portal_purchase_history_allowed(
    c: &mut PgConnection,
    mode: PortalPurchaseMode,
    company_id: &str,
) -> Result<bool, BusinessError> {
    if mode == PortalPurchaseMode::Disabled {
        return Ok(true);
    }
    let release = sqlx::query_scalar::<_, bool>(SQL_PORTAL_RELEASE_ALLOWED)
        .bind(company_id)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| owner_unavailable())?;
    if !release {
        return Ok(false);
    }
    if mode == PortalPurchaseMode::Shadow {
        return Ok(true);
    }
    sqlx::query_scalar::<_, bool>(SQL_PORTAL_PURCHASE_HISTORY)
        .bind(company_id)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| owner_unavailable())
}

/// Customer Authority binding facts over the caller's connection: the
/// mirrored owner statements plus the history purchase gate. A row is
/// data, not a grant — the Files domain policy still decides scope.
/// Requires the caller's transaction like the owner source
/// (`PgPortalBinding::ready`); portal commands always run inside their
/// serializable Holding unit.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgPortalBindingFacts {
    mode: PortalPurchaseMode,
}

impl PgPortalBindingFacts {
    pub fn new(mode: PortalPurchaseMode) -> Self {
        Self { mode }
    }

    fn ready(c: &PgConnection) -> Result<(), BusinessError> {
        if !sqlx::Connection::is_in_transaction(c) {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "CUSTOMER_PORTAL_BINDING_TRANSACTION_REQUIRED",
                "The portal binding read requires the caller's transaction.",
            ));
        }
        Ok(())
    }
}

impl PortalBindingFactsPort for PgPortalBindingFacts {
    fn read_portal_binding<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a PortalBindingQuery,
    ) -> PgWorkFuture<'a, Option<PortalBindingFacts>, BusinessError> {
        Box::pin(async move {
            Self::read(c, self.mode, query)
                .await
                .map_err(PgTransactionError::from)
        })
    }
}

impl PgPortalBindingFacts {
    async fn read(
        c: &mut PgConnection,
        mode: PortalPurchaseMode,
        query: &PortalBindingQuery,
    ) -> Result<Option<PortalBindingFacts>, BusinessError> {
        Self::ready(c)?;
        let row = if query.external {
            // External binds `[userId, email, bindingId, companyId, now]`.
            sqlx::query(SQL_PORTAL_BINDING_FACTS_EXTERNAL)
                .bind(query.user_id.as_deref().unwrap_or_default())
                .bind(query.email_lowercase.as_deref().unwrap_or_default())
                .bind(&query.target_id)
                .bind(&query.company_id)
                .bind(query.now)
                .fetch_optional(&mut *c)
                .await
        } else {
            // Staff binds `[bindingId, companyId]`.
            sqlx::query(SQL_PORTAL_BINDING_FACTS_STAFF)
                .bind(&query.target_id)
                .bind(&query.company_id)
                .fetch_optional(&mut *c)
                .await
        }
        .map_err(|_| owner_unavailable())?;
        let Some(row) = row else {
            return Ok(None);
        };
        let facts = PortalBindingFacts {
            company_id: row.try_get("company_id").map_err(|_| owner_unavailable())?,
            branch_id: row.try_get("branch_id").map_err(|_| owner_unavailable())?,
            department_id: row
                .try_get("department_id")
                .map_err(|_| owner_unavailable())?,
            version: row.try_get("version").map_err(|_| owner_unavailable())?,
        };
        if portal_purchase_history_allowed(c, mode, &facts.company_id).await? {
            Ok(Some(facts))
        } else {
            Ok(None)
        }
    }
}

fn string_list(text: &str) -> Result<Vec<String>, BusinessError> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| backend_unavailable())?;
    value
        .as_array()
        .ok_or_else(backend_unavailable)?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(backend_unavailable)
        })
        .collect()
}

/// Identity current-assignment read over the caller's connection (see the
/// module docs for the mirror provenance and bind order). Returns `None`
/// when no current assignment matches; JSON decode failures are backend
/// unavailability, never an empty grant.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgCurrentAssignmentFacts;

impl CurrentAssignmentFactsPort for PgCurrentAssignmentFacts {
    fn read_current_assignment<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentActorView,
        now: i64,
    ) -> PgWorkFuture<'a, Option<CurrentAssignmentFacts>, BusinessError> {
        Box::pin(async move {
            Self::read(c, actor, now)
                .await
                .map_err(PgTransactionError::from)
        })
    }
}

impl PgCurrentAssignmentFacts {
    async fn read(
        c: &mut PgConnection,
        actor: &AttachmentActorView,
        now: i64,
    ) -> Result<Option<CurrentAssignmentFacts>, BusinessError> {
        let row = sqlx::query(SQL_CURRENT_ASSIGNMENT)
            .bind(&actor.assignment_id)
            .bind(&actor.company_id)
            .bind(&actor.user_id)
            .bind(&actor.role)
            .bind(now)
            .bind(now)
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .fetch_optional(&mut *c)
            .await
            .map_err(|_| backend_unavailable())?;
        let Some(row) = row else {
            return Ok(None);
        };
        Ok(Some(CurrentAssignmentFacts {
            permissions: string_list(
                &row.try_get::<String, _>("permissions")
                    .map_err(|_| backend_unavailable())?,
            )?,
            assigned_modules: string_list(
                &row.try_get::<String, _>("modules_json")
                    .map_err(|_| backend_unavailable())?,
            )?,
            role_permissions: string_list(
                &row.try_get::<String, _>("role_permissions")
                    .map_err(|_| backend_unavailable())?,
            )?,
        }))
    }
}

fn tx_ready(c: &PgConnection) -> Result<(), BusinessError> {
    if !sqlx::Connection::is_in_transaction(c) {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "FILES_TRANSACTION_REQUIRED",
            "The portal attachment read requires the caller's transaction.",
        ));
    }
    Ok(())
}

pub trait DelegatedPortalBindingPort: Send + Sync {
    fn portal_binding<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a PortalBindingQuery,
    ) -> PgWorkFuture<'a, Option<PortalBindingFacts>, BusinessError>;
}

pub trait DelegatedCurrentAssignmentPort: Send + Sync {
    fn current_assignment<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentActorView,
        now: i64,
    ) -> PgWorkFuture<'a, Option<CurrentAssignmentFacts>, BusinessError>;
}

#[derive(Clone, Debug)]
pub struct DelegatedPortalBindingFacts<P: DelegatedPortalBindingPort> {
    port: P,
}

impl<P: DelegatedPortalBindingPort> DelegatedPortalBindingFacts<P> {
    pub fn new(port: P) -> Self {
        Self { port }
    }
}

impl<P: DelegatedPortalBindingPort> PortalBindingFactsPort for DelegatedPortalBindingFacts<P> {
    fn read_portal_binding<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a PortalBindingQuery,
    ) -> PgWorkFuture<'a, Option<PortalBindingFacts>, BusinessError> {
        Box::pin(async move {
            PgPortalBindingFacts::ready(c)?;
            self.port.portal_binding(c, query).await
        })
    }
}

#[derive(Clone, Debug)]
pub struct DelegatedCurrentAssignmentFacts<P: DelegatedCurrentAssignmentPort> {
    port: P,
}

impl<P: DelegatedCurrentAssignmentPort> DelegatedCurrentAssignmentFacts<P> {
    pub fn new(port: P) -> Self {
        Self { port }
    }
}

impl<P: DelegatedCurrentAssignmentPort> CurrentAssignmentFactsPort
    for DelegatedCurrentAssignmentFacts<P>
{
    fn read_current_assignment<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentActorView,
        now: i64,
    ) -> PgWorkFuture<'a, Option<CurrentAssignmentFacts>, BusinessError> {
        Box::pin(async move {
            tx_ready(c)?;
            self.port.current_assignment(c, actor, now).await
        })
    }
}

#[derive(Clone)]
pub struct PooledPortalBindingFacts {
    inner: PgPortalBindingFacts,
    pool: Option<DatabasePool>,
}

impl PooledPortalBindingFacts {
    pub fn shared(mode: PortalPurchaseMode) -> Self {
        Self {
            inner: PgPortalBindingFacts::new(mode),
            pool: None,
        }
    }

    pub fn independent(mode: PortalPurchaseMode, pool: DatabasePool) -> Self {
        Self {
            inner: PgPortalBindingFacts::new(mode),
            pool: Some(pool),
        }
    }

    pub fn select(
        holding: &DatabasePool,
        owner: DatabasePool,
        mode: PortalPurchaseMode,
    ) -> Self {
        let holding_options = holding.raw().connect_options();
        let owner_options = owner.raw().connect_options();
        if Arc::ptr_eq(&holding_options, &owner_options) {
            Self::shared(mode)
        } else {
            Self::independent(mode, owner)
        }
    }

    async fn pooled_connection(
        &self,
    ) -> Result<
        Option<sqlx::pool::PoolConnection<sqlx::Postgres>>,
        PgTransactionError<BusinessError>,
    > {
        match &self.pool {
            Some(pool) => pool
                .raw()
                .acquire()
                .await
                .map(Some)
                .map_err(|_| PgTransactionError::Business(owner_unavailable())),
            None => Ok(None),
        }
    }

    async fn pooled_transaction<'c>(
        connection: &'c mut sqlx::pool::PoolConnection<sqlx::Postgres>,
    ) -> Result<sqlx::Transaction<'c, sqlx::Postgres>, PgTransactionError<BusinessError>> {
        (**connection)
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .map_err(|_| PgTransactionError::Business(owner_unavailable()))
    }
}

impl DelegatedPortalBindingPort for PooledPortalBindingFacts {
    fn portal_binding<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a PortalBindingQuery,
    ) -> PgWorkFuture<'a, Option<PortalBindingFacts>, BusinessError> {
        Box::pin(async move {
            match self.pooled_connection().await? {
                Some(mut pooled) => {
                    let mut tx = Self::pooled_transaction(&mut pooled).await?;
                    let result = self.inner.read_portal_binding(&mut tx, query).await;
                    match result {
                        Ok(value) => {
                            tx.commit()
                                .await
                                .map_err(|_| PgTransactionError::Business(owner_unavailable()))?;
                            Ok(value)
                        }
                        Err(error) => {
                            let _ = tx.rollback().await;
                            Err(error)
                        }
                    }
                }
                None => self.inner.read_portal_binding(c, query).await,
            }
        })
    }
}

#[derive(Clone)]
pub struct PooledCurrentAssignmentFacts {
    inner: PgCurrentAssignmentFacts,
    pool: Option<DatabasePool>,
}

impl PooledCurrentAssignmentFacts {
    pub fn shared() -> Self {
        Self {
            inner: PgCurrentAssignmentFacts,
            pool: None,
        }
    }

    pub fn independent(pool: DatabasePool) -> Self {
        Self {
            inner: PgCurrentAssignmentFacts,
            pool: Some(pool),
        }
    }

    pub fn select(holding: &DatabasePool, identity: DatabasePool) -> Self {
        let holding_options = holding.raw().connect_options();
        let identity_options = identity.raw().connect_options();
        if Arc::ptr_eq(&holding_options, &identity_options) {
            Self::shared()
        } else {
            Self::independent(identity)
        }
    }

    async fn pooled_connection(
        &self,
    ) -> Result<
        Option<sqlx::pool::PoolConnection<sqlx::Postgres>>,
        PgTransactionError<BusinessError>,
    > {
        match &self.pool {
            Some(pool) => pool
                .raw()
                .acquire()
                .await
                .map(Some)
                .map_err(|_| PgTransactionError::Business(backend_unavailable())),
            None => Ok(None),
        }
    }

    async fn pooled_transaction<'c>(
        connection: &'c mut sqlx::pool::PoolConnection<sqlx::Postgres>,
    ) -> Result<sqlx::Transaction<'c, sqlx::Postgres>, PgTransactionError<BusinessError>> {
        (**connection)
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .map_err(|_| PgTransactionError::Business(backend_unavailable()))
    }
}

impl DelegatedCurrentAssignmentPort for PooledCurrentAssignmentFacts {
    fn current_assignment<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentActorView,
        now: i64,
    ) -> PgWorkFuture<'a, Option<CurrentAssignmentFacts>, BusinessError> {
        Box::pin(async move {
            match self.pooled_connection().await? {
                Some(mut pooled) => {
                    let mut tx = Self::pooled_transaction(&mut pooled).await?;
                    let result = self
                        .inner
                        .read_current_assignment(&mut tx, actor, now)
                        .await;
                    match result {
                        Ok(value) => {
                            tx.commit()
                                .await
                                .map_err(|_| PgTransactionError::Business(backend_unavailable()))?;
                            Ok(value)
                        }
                        Err(error) => {
                            let _ = tx.rollback().await;
                            Err(error)
                        }
                    }
                }
                None => self.inner.read_current_assignment(c, actor, now).await,
            }
        })
    }
}

/// Honest fail-closed stand-in for every dispatcher fact port this
/// authority does not bind. Reached only if a caller targets a non-portal
/// record through the portal authority; it refuses rather than returning
/// fabricated facts. See the generated impls below (one per family port).
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableFacts;

// Fail-closed impls for every non-portal family port: each refuses
// with `facts_unavailable()` and never returns fabricated facts.
impl crate::application::portal_collaboration_policy::ReadableSocialPostPort for UnavailableFacts {
    fn readable_post<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a crate::domain::portal_collaboration_policy::PortalCollaborationActor,
        _post_id: &'a str,
        _now: i64,
    ) -> PgWorkFuture<'a, crate::domain::portal_collaboration_policy::SocialPostFacts, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::portal_collaboration_policy::SupportIncidentFactsPort
    for UnavailableFacts
{
    fn support_incident<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a crate::domain::portal_collaboration_policy::PortalCollaborationActor,
        _target_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        crate::domain::portal_collaboration_policy::SupportIncidentFacts,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::sensitive_policy::PeoplePayrollSensitiveFactsPort for UnavailableFacts {
    fn read_employee_person<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<crate::domain::sensitive_policy::EmployeePersonFacts>, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn read_lifecycle_case<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<crate::domain::sensitive_policy::LifecycleCaseFacts>, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn read_clearance_task<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<crate::domain::sensitive_policy::ClearanceTaskFacts>, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn read_payroll_run<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<crate::domain::sensitive_policy::PayrollRunFacts>, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn read_payroll_advance<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<crate::domain::sensitive_policy::PayrollAdvanceFacts>, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn read_final_pay<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<crate::domain::sensitive_policy::ClearanceTaskFacts>, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn read_benefit_plan<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<crate::domain::sensitive_policy::BenefitPlanFacts>, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::sensitive_policy::TalentSensitiveFactsPort for UnavailableFacts {
    fn read_talent_candidate<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::sensitive_policy::TalentCandidateFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn read_talent_offer<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<crate::domain::sensitive_policy::TalentOfferFacts>, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::sensitive_policy::LearningSensitiveFactsPort for UnavailableFacts {
    fn read_learning_course<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<crate::domain::sensitive_policy::LearningCourseFacts>, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn read_learning_assignment<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::sensitive_policy::LearningAssignmentFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::sensitive_policy::BenefitsSensitiveFactsPort for UnavailableFacts {
    fn read_benefit_dependent<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::sensitive_policy::BenefitDependentFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn read_benefit_election<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::sensitive_policy::BenefitElectionFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::sensitive_policy::EvaluationSensitiveFactsPort for UnavailableFacts {
    fn evaluation_authority<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a crate::domain::sensitive_policy::SensitiveActor,
        _permission: &'a str,
    ) -> PgWorkFuture<'a, crate::domain::sensitive_policy::SensitiveActor, BusinessError> {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn evaluation_assessment<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a crate::domain::sensitive_policy::SensitiveActor,
        _target_id: &'a str,
    ) -> PgWorkFuture<'a, crate::domain::sensitive_policy::EvaluationAssessmentFacts, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn evaluation_definition<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a crate::domain::sensitive_policy::SensitiveActor,
        _definition_id: &'a str,
        _kind: &'a str,
    ) -> PgWorkFuture<'a, crate::domain::sensitive_policy::EvaluationDefinitionFacts, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::finance_operations_policy::FinanceOwnerFactsPort for UnavailableFacts {
    fn read_finance_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::finance_operations_policy::PosOwnerFactsPort for UnavailableFacts {
    fn read_pos_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::finance_operations_policy::PmsOwnerFactsPort for UnavailableFacts {
    fn read_pms_kind_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn read_pms_property_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::finance_operations_policy::OvertimeFactsPort for UnavailableFacts {
    fn overtime<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a crate::domain::finance_operations_policy::FinanceOperationsActor,
        _target_id: &'a str,
    ) -> PgWorkFuture<'a, crate::domain::finance_operations_policy::OvertimeFacts, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::finance_operations_policy::TimeEntryOwnerFactsPort for UnavailableFacts {
    fn read_time_entry_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::finance_operations_policy::OrganizationOwnerFactsPort
    for UnavailableFacts
{
    fn read_organization_node<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn read_organization_change<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::finance_operations_policy::IamEvidenceOwnerFactsPort for UnavailableFacts {
    fn read_iam_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::finance_operations_policy::CompanyReleaseOwnerFactsPort
    for UnavailableFacts
{
    fn read_company_release_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::finance_operations_policy::PeopleProvisionOwnerFactsPort
    for UnavailableFacts
{
    fn read_people_provision_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::finance_operations_policy::CompanyProvisioningOwnerFactsPort
    for UnavailableFacts
{
    fn read_company_provisioning_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::remaining_operational_policy::InventoryTransferFactsPort
    for UnavailableFacts
{
    fn read_inventory_transfer<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::remaining_operational_policy::InventoryTransferFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::remaining_operational_policy::ModuleScopedFactsPort for UnavailableFacts {
    fn read_module_scoped<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_type: &'a str,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::remaining_operational_policy::CommerceOrderFactsPort for UnavailableFacts {
    fn read_purchase_order<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::remaining_operational_policy::PurchaseOrderFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn read_signed_quote_order<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::remaining_operational_policy::SupplierBillMatchFactsPort
    for UnavailableFacts
{
    fn read_supplier_bill_match<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::remaining_operational_policy::InventoryQualitySpecFactsPort
    for UnavailableFacts
{
    fn read_inventory_quality_spec<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::remaining_operational_policy::EcommerceListingFactsPort
    for UnavailableFacts
{
    fn read_ecommerce_listing<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::remaining_operational_policy::MarketingAssetFactsPort
    for UnavailableFacts
{
    fn read_marketing_asset<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::remaining_operational_policy::MarketingAssetFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::remaining_operational_policy::ManufacturingSpecFactsPort
    for UnavailableFacts
{
    fn read_manufacturing_spec<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::messaging_room_policy::MessagingRoomFactsPort for UnavailableFacts {
    fn read_messaging_room<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::messaging_room_policy::MessagingRoomQuery,
    ) -> PgWorkFuture<'a, crate::domain::messaging_room_policy::MessagingRoomFacts, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::legal_item_policy::LegalItemFactsPort for UnavailableFacts {
    fn read_legal_item<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::legal_item_policy::LegalItemQuery,
    ) -> PgWorkFuture<'a, crate::domain::legal_item_policy::LegalItemFacts, BusinessError> {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::leave_request_policy::LeaveRequestFactsPort for UnavailableFacts {
    fn read_leave_access<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::leave_request_policy::LeaveRequestQuery,
    ) -> PgWorkFuture<'a, crate::domain::leave_request_policy::LeaveRequestFacts, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::pos_product_image_policy::PosProductImageFactsPort for UnavailableFacts {
    fn read_pos_product<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::pos_product_image_policy::PosProductImageQuery,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::pos_product_image_policy::PosProductImageFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::commerce_order_delivery_policy::CommerceOrderDeliveryFactsPort
    for UnavailableFacts
{
    fn read_sales_delivery<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::commerce_order_delivery_policy::CommerceOrderDeliveryFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::purchase_receipt_policy::PurchaseReceiptFactsPort for UnavailableFacts {
    fn read_purchase_receipt<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::purchase_receipt_policy::PurchaseReceiptFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::commerce_fulfillment_policy::CommerceFulfillmentFactsPort
    for UnavailableFacts
{
    fn read_fulfillment<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::commerce_fulfillment_policy::CommerceFulfillmentFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::purchase_order_receipt_policy::PurchaseOrderReceiptFactsPort
    for UnavailableFacts
{
    fn read_purchase_order<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::purchase_order_receipt_policy::PurchaseOrderReceiptFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::quality_hold_policy::QualityHoldFactsPort for UnavailableFacts {
    fn read_quality_hold<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<crate::domain::quality_hold_policy::QualityHoldFacts>, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::inventory_transit_policy::InventoryTransitFactsPort for UnavailableFacts {
    fn read_inventory_transit<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::inventory_transit_policy::InventoryTransitFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::product_policy::ProductFactsPort for UnavailableFacts {
    fn read_product<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<crate::domain::product_policy::ProductFacts>, BusinessError> {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::project_policy::ProjectFactsPort for UnavailableFacts {
    fn read_project<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
        _user_id: &'a str,
    ) -> PgWorkFuture<'a, Option<crate::domain::project_policy::ProjectFacts>, BusinessError> {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::crm_policy::CrmAccountFactsPort for UnavailableFacts {
    fn read_crm_account<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
        _branch_id: Option<&'a str>,
        _user_id: &'a str,
        _department_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, Option<crate::domain::crm_policy::CrmAccountFacts>, BusinessError> {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::crm_policy::CrmOpportunityFactsPort for UnavailableFacts {
    fn read_crm_opportunity<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
        _branch_id: Option<&'a str>,
        _department_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, Option<crate::domain::crm_policy::CrmOpportunityFacts>, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::marketing_campaign_policy::MarketingCampaignFactsPort
    for UnavailableFacts
{
    fn read_marketing_campaign<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::marketing_campaign_policy::MarketingCampaignFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::employee_request_policy::EmployeeRequestFactsPort for UnavailableFacts {
    fn read_employee_request<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::employee_request_policy::EmployeeRequestQuery,
    ) -> PgWorkFuture<'a, crate::domain::employee_request_policy::EmployeeRequestFacts, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn require_employee_request_upload<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::employee_request_policy::EmployeeRequestQuery,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::expense_claim_policy::ExpenseClaimFactsPort for UnavailableFacts {
    fn read_expense_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a crate::domain::expense_claim_policy::ExpenseClaimActor,
        _target_id: &'a str,
    ) -> PgWorkFuture<'a, crate::domain::expense_claim_policy::ExpenseClaimOwnerFacts, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::expense_payment_policy::ExpensePaymentFactsPort for UnavailableFacts {
    fn read_expense_payment_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::expense_payment_policy::ExpensePaymentQuery,
    ) -> PgWorkFuture<
        'a,
        crate::domain::expense_payment_policy::ExpensePaymentOwnerFacts,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::invoice_payment_policy::InvoicePaymentFactsPort for UnavailableFacts {
    fn read_invoice_payment_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a crate::domain::invoice_payment_policy::InvoicePaymentActor,
        _target_id: &'a str,
        _editable: bool,
    ) -> PgWorkFuture<
        'a,
        crate::domain::invoice_payment_policy::InvoicePaymentOwnerFacts,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::staff_task_policy::StaffTaskOwnerPort for UnavailableFacts {
    fn staff_task_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a crate::domain::staff_task_policy::StaffTaskActor,
        _target_id: &'a str,
    ) -> PgWorkFuture<'a, crate::domain::staff_task_policy::StaffTaskOwnerFacts, BusinessError>
    {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::social_draft_policy::SocialDraftFactsPort for UnavailableFacts {
    fn read_social_upload_owner<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a crate::application::social_draft_policy::SocialDraftQuery,
    ) -> PgWorkFuture<'a, crate::domain::social_draft_policy::SocialDraftFacts, BusinessError> {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::brand_policy::BrandFactsPort for UnavailableFacts {
    fn read_active_branch<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
    fn read_active_company<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::asset_descriptor_policy::AssetDescriptorFactsPort for UnavailableFacts {
    fn read_asset_descriptor<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::asset_descriptor_policy::AssetDescriptorFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::records_descriptor_policy::RecordsDescriptorFactsPort
    for UnavailableFacts
{
    fn read_records_descriptor<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _kind: crate::domain::records_descriptor_policy::RecordsTargetKind,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::records_descriptor_policy::RecordsDescriptorFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

impl crate::application::generic_descriptor_policy::GenericDescriptorFactsPort
    for UnavailableFacts
{
    fn read_generic_descriptor<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_type: &'a str,
        _target_id: &'a str,
        _company_id: &'a str,
    ) -> PgWorkFuture<
        'a,
        Option<crate::domain::generic_descriptor_policy::GenericDescriptorFacts>,
        BusinessError,
    > {
        Box::pin(async move { Err(PgTransactionError::Business(facts_unavailable())) })
    }
}

macro_rules! unavailable_port {
    ($assoc:ident, $name:ident) => {
        type $assoc = UnavailableFacts;
        fn $name(&self) -> &Self::$assoc {
            &self.unavailable
        }
    };
}

/// Dispatcher ports bound for portal commands: real current-assignment and
/// portal-binding reads, fail-closed stubs everywhere else. The dispatcher
/// reaches the portal branch first for `customer_access_binding` and it
/// always claims or refuses there, so the stubs are unreachable on every
/// portal command path.
#[derive(Clone, Copy, Debug, Default)]
pub struct PortalDispatcherPorts {
    current: PgCurrentAssignmentFacts,
    portal_binding: PgPortalBindingFacts,
    // Support family: dedicated D1 fail-closed seam (exact
    // `SUPPORT_TICKET_FILES_CONTEXT_UNRESOLVED`), not the generic
    // portal stub — the staff dispatcher delegates here through
    // its inner aggregate until composition mounts the real bind.
    support: crate::application::support_ticket_policy::UnresolvedSupportTicketFacts,
    unavailable: UnavailableFacts,
}

impl PortalDispatcherPorts {
    pub fn new(mode: PortalPurchaseMode) -> Self {
        Self {
            current: PgCurrentAssignmentFacts,
            portal_binding: PgPortalBindingFacts::new(mode),
            support: crate::application::support_ticket_policy::UnresolvedSupportTicketFacts,
            unavailable: UnavailableFacts,
        }
    }

    /// Test/composition injection of the two real ports.
    pub fn with_parts(
        current: PgCurrentAssignmentFacts,
        portal_binding: PgPortalBindingFacts,
    ) -> Self {
        Self {
            current,
            portal_binding,
            support: crate::application::support_ticket_policy::UnresolvedSupportTicketFacts,
            unavailable: UnavailableFacts,
        }
    }
}

impl AttachmentDispatcherPorts for PortalDispatcherPorts {
    type CurrentAssignment = PgCurrentAssignmentFacts;
    type PortalBinding = PgPortalBindingFacts;
    fn current_assignment(&self) -> &Self::CurrentAssignment {
        &self.current
    }
    fn portal_binding(&self) -> &Self::PortalBinding {
        &self.portal_binding
    }
    unavailable_port!(PortalSocial, portal_social);
    unavailable_port!(PortalIncident, portal_incident);
    unavailable_port!(SensitivePeoplePayroll, sensitive_people_payroll);
    unavailable_port!(SensitiveTalent, sensitive_talent);
    unavailable_port!(SensitiveLearning, sensitive_learning);
    unavailable_port!(SensitiveBenefits, sensitive_benefits);
    unavailable_port!(SensitiveEvaluation, sensitive_evaluation);
    unavailable_port!(Finance, finance);
    unavailable_port!(FinancePos, finance_pos);
    unavailable_port!(FinancePms, finance_pms);
    unavailable_port!(FinanceOvertime, finance_overtime);
    unavailable_port!(FinanceTimeEntry, finance_time_entry);
    unavailable_port!(FinanceOrganization, finance_organization);
    unavailable_port!(FinanceIam, finance_iam);
    unavailable_port!(FinanceRelease, finance_release);
    unavailable_port!(FinanceProvision, finance_provision);
    unavailable_port!(FinanceProvisioning, finance_provisioning);
    unavailable_port!(RemainingTransfer, remaining_transfer);
    unavailable_port!(RemainingModuleScoped, remaining_module_scoped);
    unavailable_port!(RemainingCommerce, remaining_commerce);
    unavailable_port!(RemainingBillMatch, remaining_bill_match);
    unavailable_port!(RemainingQualitySpec, remaining_quality_spec);
    unavailable_port!(RemainingEcommerce, remaining_ecommerce);
    unavailable_port!(RemainingMarketing, remaining_marketing);
    unavailable_port!(RemainingManufacturing, remaining_manufacturing);
    unavailable_port!(Messaging, messaging);
    unavailable_port!(Legal, legal);
    unavailable_port!(Leave, leave);
    unavailable_port!(PosProduct, pos_product);
    unavailable_port!(Delivery, delivery);
    unavailable_port!(PurchaseReceipt, purchase_receipt);
    unavailable_port!(Fulfillment, fulfillment);
    unavailable_port!(PurchaseOrderReceipt, purchase_order_receipt);
    unavailable_port!(Quality, quality);
    unavailable_port!(Transit, transit);
    unavailable_port!(Product, product);
    unavailable_port!(Project, project);
    unavailable_port!(CrmAccount, crm_account);
    unavailable_port!(CrmOpportunity, crm_opportunity);
    unavailable_port!(Marketing, marketing);
    type Support = crate::application::support_ticket_policy::UnresolvedSupportTicketFacts;
    fn support(&self) -> &Self::Support {
        &self.support
    }
    unavailable_port!(Employee, employee);
    unavailable_port!(ExpenseClaim, expense_claim);
    unavailable_port!(ExpensePayment, expense_payment);
    unavailable_port!(InvoicePayment, invoice_payment);
    unavailable_port!(StaffTask, staff_task);
    unavailable_port!(Social, social);
    unavailable_port!(Brand, brand);
    unavailable_port!(Asset, asset);
    unavailable_port!(Records, records);
    unavailable_port!(Generic, generic);
}

pub struct DelegatedDispatcherPorts<
    B: DelegatedPortalBindingPort,
    C: DelegatedCurrentAssignmentPort,
> {
    current: DelegatedCurrentAssignmentFacts<C>,
    portal_binding: DelegatedPortalBindingFacts<B>,
    support: crate::application::support_ticket_policy::UnresolvedSupportTicketFacts,
    unavailable: UnavailableFacts,
}

impl<B: DelegatedPortalBindingPort, C: DelegatedCurrentAssignmentPort>
    DelegatedDispatcherPorts<B, C>
{
    pub fn new(binding: B, current: C) -> Self {
        Self {
            current: DelegatedCurrentAssignmentFacts::new(current),
            portal_binding: DelegatedPortalBindingFacts::new(binding),
            support: crate::application::support_ticket_policy::UnresolvedSupportTicketFacts,
            unavailable: UnavailableFacts,
        }
    }
}

impl<B: DelegatedPortalBindingPort, C: DelegatedCurrentAssignmentPort> AttachmentDispatcherPorts
    for DelegatedDispatcherPorts<B, C>
{
    type CurrentAssignment = DelegatedCurrentAssignmentFacts<C>;
    type PortalBinding = DelegatedPortalBindingFacts<B>;
    fn current_assignment(&self) -> &Self::CurrentAssignment {
        &self.current
    }
    fn portal_binding(&self) -> &Self::PortalBinding {
        &self.portal_binding
    }
    unavailable_port!(PortalSocial, portal_social);
    unavailable_port!(PortalIncident, portal_incident);
    unavailable_port!(SensitivePeoplePayroll, sensitive_people_payroll);
    unavailable_port!(SensitiveTalent, sensitive_talent);
    unavailable_port!(SensitiveLearning, sensitive_learning);
    unavailable_port!(SensitiveBenefits, sensitive_benefits);
    unavailable_port!(SensitiveEvaluation, sensitive_evaluation);
    unavailable_port!(Finance, finance);
    unavailable_port!(FinancePos, finance_pos);
    unavailable_port!(FinancePms, finance_pms);
    unavailable_port!(FinanceOvertime, finance_overtime);
    unavailable_port!(FinanceTimeEntry, finance_time_entry);
    unavailable_port!(FinanceOrganization, finance_organization);
    unavailable_port!(FinanceIam, finance_iam);
    unavailable_port!(FinanceRelease, finance_release);
    unavailable_port!(FinanceProvision, finance_provision);
    unavailable_port!(FinanceProvisioning, finance_provisioning);
    unavailable_port!(RemainingTransfer, remaining_transfer);
    unavailable_port!(RemainingModuleScoped, remaining_module_scoped);
    unavailable_port!(RemainingCommerce, remaining_commerce);
    unavailable_port!(RemainingBillMatch, remaining_bill_match);
    unavailable_port!(RemainingQualitySpec, remaining_quality_spec);
    unavailable_port!(RemainingEcommerce, remaining_ecommerce);
    unavailable_port!(RemainingMarketing, remaining_marketing);
    unavailable_port!(RemainingManufacturing, remaining_manufacturing);
    unavailable_port!(Messaging, messaging);
    unavailable_port!(Legal, legal);
    unavailable_port!(Leave, leave);
    unavailable_port!(PosProduct, pos_product);
    unavailable_port!(Delivery, delivery);
    unavailable_port!(PurchaseReceipt, purchase_receipt);
    unavailable_port!(Fulfillment, fulfillment);
    unavailable_port!(PurchaseOrderReceipt, purchase_order_receipt);
    unavailable_port!(Quality, quality);
    unavailable_port!(Transit, transit);
    unavailable_port!(Product, product);
    unavailable_port!(Project, project);
    unavailable_port!(CrmAccount, crm_account);
    unavailable_port!(CrmOpportunity, crm_opportunity);
    unavailable_port!(Marketing, marketing);
    type Support = crate::application::support_ticket_policy::UnresolvedSupportTicketFacts;
    fn support(&self) -> &Self::Support {
        &self.support
    }
    unavailable_port!(Employee, employee);
    unavailable_port!(ExpenseClaim, expense_claim);
    unavailable_port!(ExpensePayment, expense_payment);
    unavailable_port!(InvoicePayment, invoice_payment);
    unavailable_port!(StaffTask, staff_task);
    unavailable_port!(Social, social);
    unavailable_port!(Brand, brand);
    unavailable_port!(Asset, asset);
    unavailable_port!(Records, records);
    unavailable_port!(Generic, generic);
}

/// Scanner/preview probe supplied by composition (ClamAV ping and
/// signature age, preview tool executables) for the effective V2 flag.
pub type AttachmentIntakeProbe = Arc<dyn Fn(bool) -> AttachmentIntakeReadiness + Send + Sync>;

/// Fail-closed probe: intake is never ready. `enabled` still tracks the
/// effective V2 flag so callers apply their retained refusal codes.
pub fn unavailable_intake_probe() -> AttachmentIntakeProbe {
    Arc::new(|_| AttachmentIntakeReadiness {
        enabled: true,
        ready: false,
        preview_ready: false,
    })
}

pub(crate) fn system_clock() -> Arc<dyn Fn() -> i64 + Send + Sync> {
    Arc::new(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis().min(i64::MAX as u128) as i64)
            .unwrap_or(0)
    })
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => backend_unavailable(),
    }
}

fn cross_company() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ATTACHMENT_CROSS_COMPANY",
        "Files cannot cross Companies.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CUSTOMER_PORTAL_ATTACHMENT_CHANGED",
        "The original customer document or file authority changed.",
    )
}

fn actor_invalid() -> BusinessError {
    BusinessError::invalid(
        "ATTACHMENT_ACTOR_INVALID",
        "Use the verified customer file actor.",
    )
}

/// Production [`PortalAttachmentAuthority`] generic over its dispatcher
/// ports. Composition binds the alias [`PgPortalAttachmentAuthority`]
/// (`PortalDispatcherPorts`); tests inject recording fakes at the same
/// dispatcher level via [`PgPortalAuthority::with_ports`].
pub struct PgPortalAuthority<P: AttachmentDispatcherPorts> {
    ports: P,
    intake_probe: AttachmentIntakeProbe,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
}

/// Production binding: real PG binding/current-assignment reads plus
/// fail-closed stubs for every other family (see module docs).
pub type PgPortalAttachmentAuthority = PgPortalAuthority<PortalDispatcherPorts>;

pub type DelegatedPortalAttachmentAuthority<
    B: DelegatedPortalBindingPort,
    C: DelegatedCurrentAssignmentPort,
> = PgPortalAuthority<DelegatedDispatcherPorts<B, C>>;

pub type PooledPortalAttachmentAuthority = PgPortalAuthority<
    DelegatedDispatcherPorts<PooledPortalBindingFacts, PooledCurrentAssignmentFacts>,
>;

impl<P: AttachmentDispatcherPorts> PgPortalAuthority<P> {
    pub fn with_ports(ports: P, intake_probe: AttachmentIntakeProbe) -> Self {
        Self {
            ports,
            intake_probe,
            clock: system_clock(),
        }
    }

    pub fn with_clock(mut self, clock: Arc<dyn Fn() -> i64 + Send + Sync>) -> Self {
        self.clock = clock;
        self
    }

    fn now(&self) -> Result<i64, BusinessError> {
        let now = (self.clock)();
        if now <= 0 {
            return Err(backend_unavailable());
        }
        Ok(now)
    }

    /// The synthetic customer actor carried by every portal command. The
    /// dispatcher actor deliberately carries no permissions/modules: the
    /// synthetic exception passes it through unchanged and the portal
    /// branch re-verifies it, while any staff-shaped fact fails closed at
    /// the portal precheck (staff write refused; staff read needs
    /// commerce/support read this actor can never claim).
    fn dispatch_actor(
        user_id: &str,
        email: &str,
        company_id: &str,
        assignment_id: &str,
        role: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> AttachmentDispatchActor {
        AttachmentDispatchActor {
            user_id: user_id.to_owned(),
            company_id: company_id.to_owned(),
            assignment_id: assignment_id.to_owned(),
            role: role.to_owned(),
            email: email.to_owned(),
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
            permissions: Vec::new(),
            modules: Vec::new(),
            holding_id: String::new(),
            assignment_scope: String::new(),
            scope_kind: String::new(),
            person_user_ids: Vec::new(),
            session_id: "session-1".into(),
            branch_slug: None,
            department_slug: None,
            expires_at: 9_999_999_999_999,
        }
    }

    fn scope_of(
        scope: DispatchedAttachmentScope,
        company_id: &str,
    ) -> Result<AttachmentTargetScope, BusinessError> {
        if scope.company_id != company_id {
            return Err(cross_company());
        }
        let company = CompanyId::new(scope.company_id).map_err(|_| actor_invalid())?;
        AttachmentTargetScope::new(company, scope.branch_id, scope.department_id, scope.version)
            .map_err(|_| changed())
    }
}

impl PgPortalAttachmentAuthority {
    /// Production constructor: real PG dispatcher ports for the retained
    /// purchase-gate `mode`, system clock, and the composition intake
    /// probe. Chain [`PgPortalAuthority::with_clock`] to pin time.
    pub fn new(mode: PortalPurchaseMode, intake_probe: AttachmentIntakeProbe) -> Self {
        Self::with_ports(PortalDispatcherPorts::new(mode), intake_probe)
    }
}

impl<B: DelegatedPortalBindingPort, C: DelegatedCurrentAssignmentPort>
    PgPortalAuthority<DelegatedDispatcherPorts<B, C>>
{
    pub fn delegated(binding: B, current: C, intake_probe: AttachmentIntakeProbe) -> Self {
        Self::with_ports(DelegatedDispatcherPorts::new(binding, current), intake_probe)
    }
}

impl PooledPortalAttachmentAuthority {
    pub fn pooled(
        holding: &DatabasePool,
        owner: DatabasePool,
        identity: DatabasePool,
        mode: PortalPurchaseMode,
        intake_probe: AttachmentIntakeProbe,
    ) -> Self {
        Self::delegated(
            PooledPortalBindingFacts::select(holding, owner, mode),
            PooledCurrentAssignmentFacts::select(holding, identity),
            intake_probe,
        )
    }
}

fn valid_target_facts(facts: &PortalAttachmentTargetFacts) -> Result<(), BusinessError> {
    let work = PortalAttachmentWorkActor {
        user_id: facts.user_id.to_owned(),
        email: facts.email.to_owned(),
        company_id: facts.company_id.to_owned(),
        binding_id: facts.binding_id.to_owned(),
        assignment_id: facts.assignment_id.to_owned(),
        role: facts.role.to_owned(),
    };
    valid_work_actor(&work)?;
    if facts.target_type != PORTAL_TARGET_TYPE
        || facts.purpose_key != PORTAL_PURPOSE_KEY
        || facts.component_kind != PORTAL_COMPONENT_KIND
        || facts.target_id != facts.binding_id
    {
        return Err(actor_invalid());
    }
    Ok(())
}

impl<P: AttachmentDispatcherPorts> PortalAttachmentAuthority for PgPortalAuthority<P> {
    fn authorize_read<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a PortalAttachmentTargetFacts<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        Box::pin(async move {
            self.authorize_scope(c, facts, Operation::Read)
                .await
                .map_err(PgTransactionError::from)
        })
    }

    fn authorize_write<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a PortalAttachmentTargetFacts<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        Box::pin(async move {
            self.authorize_scope(c, facts, Operation::Write)
                .await
                .map_err(PgTransactionError::from)
        })
    }

    fn authorize_withdraw<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a PortalWithdrawFacts<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            self.authorize_withdraw_inner(c, facts)
                .await
                .map_err(PgTransactionError::from)
        })
    }

    fn intake_readiness<'a>(
        &'a self,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError> {
        Box::pin(async move {
            let mut readiness = (self.intake_probe)(v2_enabled_effective);
            // A probe can never claim enablement the caller did not
            // grant; readiness/preview verdicts pass through unchanged
            // so the caller's retained refusal codes still apply.
            readiness.enabled = readiness.enabled && v2_enabled_effective;
            Ok(readiness)
        })
    }
}

impl<P: AttachmentDispatcherPorts> PgPortalAuthority<P> {
    async fn authorize_scope(
        &self,
        c: &mut PgConnection,
        facts: &PortalAttachmentTargetFacts<'_>,
        operation: Operation,
    ) -> Result<AttachmentTargetScope, BusinessError> {
        valid_target_facts(facts)?;
        let actor = Self::dispatch_actor(
            facts.user_id,
            facts.email,
            facts.company_id,
            facts.assignment_id,
            facts.role,
            None,
            None,
        );
        let scope = authorize_attachment_target(
            c,
            &self.ports,
            &actor,
            facts.target_type,
            facts.purpose_key,
            facts.target_id,
            operation,
            self.now()?,
            &[],
            &[],
        )
        .await
        .map_err(business)?;
        Self::scope_of(scope, facts.company_id)
    }

    async fn authorize_withdraw_inner(
        &self,
        c: &mut PgConnection,
        facts: &PortalWithdrawFacts<'_>,
    ) -> Result<(), BusinessError> {
        let target_facts = PortalAttachmentTargetFacts {
            user_id: facts.user_id,
            email: facts.email,
            company_id: facts.company_id,
            binding_id: facts.binding_id,
            assignment_id: facts.assignment_id,
            role: facts.role,
            target_type: facts.target_type,
            target_id: facts.target_id,
            purpose_key: facts.purpose_key,
            component_kind: facts.component_kind,
        };
        valid_target_facts(&target_facts)?;
        // Verified-owner fence (owner `require_owner`): only the
        // customer who created this evidence may withdraw it. A
        // foreign link is refused here even though the generic
        // withdraw use case rechecks the creator under the row lock.
        if facts.created_by != facts.user_id {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "CUSTOMER_PORTAL_ATTACHMENT_FORBIDDEN",
                "This customer file cannot be changed by the current sign-in.",
            ));
        }
        let actor = Self::dispatch_actor(
            facts.user_id,
            facts.email,
            facts.company_id,
            facts.assignment_id,
            facts.role,
            facts.branch_id,
            facts.department_id,
        );
        let scope = authorize_attachment_target(
            c,
            &self.ports,
            &actor,
            facts.target_type,
            facts.purpose_key,
            facts.target_id,
            Operation::Withdraw,
            self.now()?,
            &[],
            &[],
        )
        .await
        .map_err(business)?;
        if scope.company_id != facts.company_id {
            return Err(cross_company());
        }
        if scope.version != facts.expected_target_version {
            return Err(changed());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::portal_collaboration_policy::PortalBindingQuery;
    use sqlx::Connection as _;
    use std::sync::Mutex;

    #[derive(Clone, Default)]
    struct FakeBinding {
        row: Option<PortalBindingFacts>,
        queries: Arc<Mutex<Vec<PortalBindingQuery>>>,
    }

    impl PortalBindingFactsPort for FakeBinding {
        fn read_portal_binding<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            query: &'a PortalBindingQuery,
        ) -> PgWorkFuture<'a, Option<PortalBindingFacts>, BusinessError> {
            self.queries.lock().unwrap().push(query.clone());
            let row = self.row.clone();
            Box::pin(async move { Ok(row) })
        }
    }

    #[derive(Clone, Default)]
    struct FakeCurrent {
        row: Option<CurrentAssignmentFacts>,
        calls: Arc<Mutex<usize>>,
    }

    impl CurrentAssignmentFactsPort for FakeCurrent {
        fn read_current_assignment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a AttachmentActorView,
            _now: i64,
        ) -> PgWorkFuture<'a, Option<CurrentAssignmentFacts>, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            let row = self.row.clone();
            Box::pin(async move { Ok(row) })
        }
    }

    #[derive(Clone, Default)]
    struct FakePorts {
        current: FakeCurrent,
        binding: FakeBinding,
        support: crate::application::support_ticket_policy::UnresolvedSupportTicketFacts,
        unavailable: UnavailableFacts,
    }

    impl AttachmentDispatcherPorts for FakePorts {
        type CurrentAssignment = FakeCurrent;
        type PortalBinding = FakeBinding;
        fn current_assignment(&self) -> &Self::CurrentAssignment {
            &self.current
        }
        fn portal_binding(&self) -> &Self::PortalBinding {
            &self.binding
        }
        unavailable_port!(PortalSocial, portal_social);
        unavailable_port!(PortalIncident, portal_incident);
        unavailable_port!(SensitivePeoplePayroll, sensitive_people_payroll);
        unavailable_port!(SensitiveTalent, sensitive_talent);
        unavailable_port!(SensitiveLearning, sensitive_learning);
        unavailable_port!(SensitiveBenefits, sensitive_benefits);
        unavailable_port!(SensitiveEvaluation, sensitive_evaluation);
        unavailable_port!(Finance, finance);
        unavailable_port!(FinancePos, finance_pos);
        unavailable_port!(FinancePms, finance_pms);
        unavailable_port!(FinanceOvertime, finance_overtime);
        unavailable_port!(FinanceTimeEntry, finance_time_entry);
        unavailable_port!(FinanceOrganization, finance_organization);
        unavailable_port!(FinanceIam, finance_iam);
        unavailable_port!(FinanceRelease, finance_release);
        unavailable_port!(FinanceProvision, finance_provision);
        unavailable_port!(FinanceProvisioning, finance_provisioning);
        unavailable_port!(RemainingTransfer, remaining_transfer);
        unavailable_port!(RemainingModuleScoped, remaining_module_scoped);
        unavailable_port!(RemainingCommerce, remaining_commerce);
        unavailable_port!(RemainingBillMatch, remaining_bill_match);
        unavailable_port!(RemainingQualitySpec, remaining_quality_spec);
        unavailable_port!(RemainingEcommerce, remaining_ecommerce);
        unavailable_port!(RemainingMarketing, remaining_marketing);
        unavailable_port!(RemainingManufacturing, remaining_manufacturing);
        unavailable_port!(Messaging, messaging);
        unavailable_port!(Legal, legal);
        unavailable_port!(Leave, leave);
        unavailable_port!(PosProduct, pos_product);
        unavailable_port!(Delivery, delivery);
        unavailable_port!(PurchaseReceipt, purchase_receipt);
        unavailable_port!(Fulfillment, fulfillment);
        unavailable_port!(PurchaseOrderReceipt, purchase_order_receipt);
        unavailable_port!(Quality, quality);
        unavailable_port!(Transit, transit);
        unavailable_port!(Product, product);
        unavailable_port!(Project, project);
        unavailable_port!(CrmAccount, crm_account);
        unavailable_port!(CrmOpportunity, crm_opportunity);
        unavailable_port!(Marketing, marketing);
        type Support = crate::application::support_ticket_policy::UnresolvedSupportTicketFacts;
        fn support(&self) -> &Self::Support {
            &self.support
        }
        unavailable_port!(Employee, employee);
        unavailable_port!(ExpenseClaim, expense_claim);
        unavailable_port!(ExpensePayment, expense_payment);
        unavailable_port!(InvoicePayment, invoice_payment);
        unavailable_port!(StaffTask, staff_task);
        unavailable_port!(Social, social);
        unavailable_port!(Brand, brand);
        unavailable_port!(Asset, asset);
        unavailable_port!(Records, records);
        unavailable_port!(Generic, generic);
    }

    const NOW: i64 = 1_700_000_000_000;

    fn binding_row() -> PortalBindingFacts {
        PortalBindingFacts {
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            version: 4,
        }
    }

    fn authority(row: Option<PortalBindingFacts>) -> PgPortalAuthority<FakePorts> {
        PgPortalAuthority::with_ports(
            FakePorts {
                binding: FakeBinding {
                    row,
                    queries: Arc::new(Mutex::new(Vec::new())),
                },
                ..FakePorts::default()
            },
            unavailable_intake_probe(),
        )
        .with_clock(Arc::new(|| NOW))
    }

    fn target_facts() -> PortalAttachmentTargetFacts<'static> {
        PortalAttachmentTargetFacts {
            user_id: "customer-1",
            email: "customer@example.test",
            company_id: "company-1",
            binding_id: "binding-1",
            assignment_id: "customer-portal:binding-1",
            role: "external_customer",
            target_type: PORTAL_TARGET_TYPE,
            target_id: "binding-1",
            purpose_key: PORTAL_PURPOSE_KEY,
            component_kind: PORTAL_COMPONENT_KIND,
        }
    }

    fn withdraw_facts() -> PortalWithdrawFacts<'static> {
        PortalWithdrawFacts {
            user_id: "customer-1",
            email: "customer@example.test",
            company_id: "company-1",
            branch_id: Some("branch-1"),
            department_id: Some("dept-1"),
            binding_id: "binding-1",
            assignment_id: "customer-portal:binding-1",
            role: "external_customer",
            link_id: "link-1",
            set_id: "set-1",
            target_type: PORTAL_TARGET_TYPE,
            target_id: "binding-1",
            purpose_key: PORTAL_PURPOSE_KEY,
            component_kind: PORTAL_COMPONENT_KIND,
            expected_target_version: 4,
            created_by: "customer-1",
        }
    }

    fn business_code(error: PgTransactionError<BusinessError>) -> &'static str {
        match error {
            PgTransactionError::Business(error) => error.code,
            PgTransactionError::Persistence(_) => panic!("business refusal expected"),
        }
    }

    #[tokio::test]
    async fn portal_attachment_authority_synthetic_scope_and_refusals() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();

            // Synthetic external read+write: scope preserved exactly, the
            // current-assignment port is never consulted (short-circuit),
            // and the binding query carries the external identity.
            let auth = authority(Some(binding_row()));
            let facts = target_facts();
            let scope = auth.authorize_read(&mut connection, &facts).await.unwrap();
            assert_eq!(scope.company_id.as_str(), "company-1");
            assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(scope.department_id.as_deref(), Some("dept-1"));
            assert_eq!(scope.version, 4);
            auth.authorize_write(&mut connection, &facts).await.unwrap();
            assert_eq!(*auth.ports.current.calls.lock().unwrap(), 0);
            {
                let queries = auth.ports.binding.queries.lock().unwrap();
                assert_eq!(queries.len(), 2);
                assert!(queries[0].external);
                assert_eq!(queries[0].user_id.as_deref(), Some("customer-1"));
                assert_eq!(
                    queries[0].email_lowercase.as_deref(),
                    Some("customer@example.test")
                );
                assert_eq!(queries[0].target_id, "binding-1");
                assert_eq!(queries[0].company_id, "company-1");
                assert_eq!(queries[0].now, NOW);
            }

            // Wrong company row: dispatcher scope refused fail-closed.
            let other = PortalBindingFacts {
                company_id: "company-2".into(),
                ..binding_row()
            };
            let auth = authority(Some(other));
            let error = auth
                .authorize_read(&mut connection, &facts)
                .await
                .unwrap_err();
            assert_eq!(business_code(error), "ATTACHMENT_CROSS_COMPANY");

            // Missing/expired binding row: owner not-found, never a grant.
            let auth = authority(None);
            let error = auth
                .authorize_read(&mut connection, &facts)
                .await
                .unwrap_err();
            assert_eq!(business_code(error), "PORTAL_ATTACHMENT_TARGET_NOT_FOUND");

            // Wrong role / wrong binding / drifted assignment: shape
            // refusal before any dispatcher or fact read.
            let auth = authority(Some(binding_row()));
            let mut staff = target_facts();
            staff.role = "support_agent";
            staff.assignment_id = "grant-1";
            let error = auth
                .authorize_write(&mut connection, &staff)
                .await
                .unwrap_err();
            assert_eq!(business_code(error), "ATTACHMENT_ACTOR_INVALID");
            let mut drifted = target_facts();
            drifted.assignment_id = "customer-portal:binding-2";
            let error = auth
                .authorize_read(&mut connection, &drifted)
                .await
                .unwrap_err();
            assert_eq!(business_code(error), "ATTACHMENT_ACTOR_INVALID");
            let mut foreign = target_facts();
            foreign.target_id = "binding-2";
            let error = auth
                .authorize_read(&mut connection, &foreign)
                .await
                .unwrap_err();
            assert_eq!(business_code(error), "ATTACHMENT_ACTOR_INVALID");
            assert_eq!(*auth.ports.current.calls.lock().unwrap(), 0);

            // Withdraw: creator fence, exact version fence, happy path.
            let auth = authority(Some(binding_row()));
            let withdraw = withdraw_facts();
            auth.authorize_withdraw(&mut connection, &withdraw)
                .await
                .unwrap();
            let mut foreign_link = withdraw_facts();
            foreign_link.created_by = "customer-2";
            let error = auth
                .authorize_withdraw(&mut connection, &foreign_link)
                .await
                .unwrap_err();
            assert_eq!(business_code(error), "CUSTOMER_PORTAL_ATTACHMENT_FORBIDDEN");
            let mut stale = withdraw_facts();
            stale.expected_target_version = 3;
            let error = auth
                .authorize_withdraw(&mut connection, &stale)
                .await
                .unwrap_err();
            assert_eq!(business_code(error), "CUSTOMER_PORTAL_ATTACHMENT_CHANGED");
            assert_eq!(*auth.ports.current.calls.lock().unwrap(), 0);
        })
        .await;
    }

    #[tokio::test]
    async fn portal_attachment_intake_readiness_matrix() {
        // Probe claims ready+enabled: caller's effective flag gates enabled.
        let ready: AttachmentIntakeProbe = Arc::new(|_| AttachmentIntakeReadiness {
            enabled: true,
            ready: true,
            preview_ready: true,
        });
        let auth = PgPortalAuthority::with_ports(FakePorts::default(), ready);
        let on = auth.intake_readiness(true).await.unwrap();
        assert_eq!(
            on,
            AttachmentIntakeReadiness {
                enabled: true,
                ready: true,
                preview_ready: true
            }
        );
        let off = auth.intake_readiness(false).await.unwrap();
        assert_eq!(
            off,
            AttachmentIntakeReadiness {
                enabled: false,
                ready: true,
                preview_ready: true
            }
        );

        // Scanner down: ready/preview false pass through unchanged.
        let down: AttachmentIntakeProbe = Arc::new(|_| AttachmentIntakeReadiness {
            enabled: true,
            ready: false,
            preview_ready: false,
        });
        let auth = PgPortalAuthority::with_ports(FakePorts::default(), down);
        let verdict = auth.intake_readiness(true).await.unwrap();
        assert_eq!(
            verdict,
            AttachmentIntakeReadiness {
                enabled: true,
                ready: false,
                preview_ready: false
            }
        );

        // Fail-closed default probe refuses intake at either flag.
        let auth = PgPortalAttachmentAuthority::new(
            PortalPurchaseMode::Enforced,
            unavailable_intake_probe(),
        );
        for effective in [true, false] {
            let verdict = auth.intake_readiness(effective).await.unwrap();
            assert!(!verdict.ready && !verdict.preview_ready, "{verdict:?}");
            assert_eq!(verdict.enabled, effective, "{verdict:?}");
        }
    }

    fn max_bind(sql: &str) -> usize {
        sql.match_indices('$')
            .filter_map(|(index, _)| {
                sql[index + 1..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
                    .parse::<usize>()
                    .ok()
            })
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn portal_attachment_owner_sql_bind_counts_are_pinned() {
        // Owner registry counts: facts staff 2, facts external 5,
        // release/history 1 each, identity current-assignment 8.
        assert_eq!(max_bind(SQL_PORTAL_BINDING_FACTS_STAFF), 2);
        assert_eq!(max_bind(SQL_PORTAL_BINDING_FACTS_EXTERNAL), 5);
        assert_eq!(max_bind(SQL_PORTAL_RELEASE_ALLOWED), 1);
        assert_eq!(max_bind(SQL_PORTAL_PURCHASE_HISTORY), 1);
        assert_eq!(max_bind(SQL_CURRENT_ASSIGNMENT), 8);
        for sql in [
            SQL_PORTAL_BINDING_FACTS_STAFF,
            SQL_PORTAL_BINDING_FACTS_EXTERNAL,
            SQL_PORTAL_RELEASE_ALLOWED,
            SQL_PORTAL_PURCHASE_HISTORY,
            SQL_CURRENT_ASSIGNMENT,
        ] {
            assert!(sql.starts_with("SELECT "), "{sql:.40}");
        }
    }

    #[derive(Clone, Default)]
    struct FakeDelegatedBinding {
        row: Option<PortalBindingFacts>,
        queries: Arc<Mutex<Vec<PortalBindingQuery>>>,
        in_tx: Arc<Mutex<Vec<bool>>>,
    }

    impl DelegatedPortalBindingPort for FakeDelegatedBinding {
        fn portal_binding<'a>(
            &'a self,
            c: &'a mut PgConnection,
            query: &'a PortalBindingQuery,
        ) -> PgWorkFuture<'a, Option<PortalBindingFacts>, BusinessError> {
            self.queries.lock().unwrap().push(query.clone());
            self.in_tx
                .lock()
                .unwrap()
                .push(sqlx::Connection::is_in_transaction(&*c));
            let row = self.row.clone();
            Box::pin(async move { Ok(row) })
        }
    }

    #[derive(Clone, Default)]
    struct FakeDelegatedCurrent {
        row: Option<CurrentAssignmentFacts>,
        calls: Arc<Mutex<Vec<(String, i64)>>>,
        in_tx: Arc<Mutex<Vec<bool>>>,
    }

    impl DelegatedCurrentAssignmentPort for FakeDelegatedCurrent {
        fn current_assignment<'a>(
            &'a self,
            c: &'a mut PgConnection,
            actor: &'a AttachmentActorView,
            now: i64,
        ) -> PgWorkFuture<'a, Option<CurrentAssignmentFacts>, BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push((actor.user_id.clone(), now));
            self.in_tx
                .lock()
                .unwrap()
                .push(sqlx::Connection::is_in_transaction(&*c));
            let row = self.row.clone();
            Box::pin(async move { Ok(row) })
        }
    }

    #[tokio::test]
    async fn delegated_portal_authority_forwards_query_and_refuses_revoked() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let binding = FakeDelegatedBinding {
                row: Some(binding_row()),
                ..FakeDelegatedBinding::default()
            };
            let probe = binding.clone();
            let current = FakeDelegatedCurrent::default();
            let watch = current.clone();
            let auth =
                PgPortalAuthority::delegated(binding, current, unavailable_intake_probe())
                    .with_clock(Arc::new(|| NOW));
            let facts = target_facts();
            let error = auth
                .authorize_read(&mut connection, &facts)
                .await
                .unwrap_err();
            assert_eq!(
                business_code(error),
                "CUSTOMER_PORTAL_BINDING_TRANSACTION_REQUIRED"
            );
            assert!(probe.queries.lock().unwrap().is_empty());
            let mut tx = connection.begin().await.unwrap();
            let scope = auth.authorize_read(&mut tx, &facts).await.unwrap();
            assert_eq!(scope.version, 4);
            assert_eq!(scope.company_id.as_str(), "company-1");
            {
                let queries = probe.queries.lock().unwrap();
                assert_eq!(queries.len(), 1);
                assert!(queries[0].external);
                assert_eq!(queries[0].user_id.as_deref(), Some("customer-1"));
                assert_eq!(
                    queries[0].email_lowercase.as_deref(),
                    Some("customer@example.test")
                );
                assert_eq!(queries[0].target_id, "binding-1");
                assert_eq!(queries[0].company_id, "company-1");
                assert_eq!(queries[0].now, NOW);
            }
            assert_eq!(*probe.in_tx.lock().unwrap(), vec![true]);
            assert!(watch.calls.lock().unwrap().is_empty());
            auth.authorize_write(&mut tx, &facts).await.unwrap();
            auth.authorize_withdraw(&mut tx, &withdraw_facts())
                .await
                .unwrap();
            assert!(watch.calls.lock().unwrap().is_empty());
            {
                let queries = probe.queries.lock().unwrap();
                assert_eq!(queries.len(), 3);
                assert!(queries.iter().all(|query| query.external));
            }

            let revoked = PgPortalAuthority::delegated(
                FakeDelegatedBinding::default(),
                FakeDelegatedCurrent::default(),
                unavailable_intake_probe(),
            )
            .with_clock(Arc::new(|| NOW));
            let error = revoked.authorize_read(&mut tx, &facts).await.unwrap_err();
            assert_eq!(business_code(error), "PORTAL_ATTACHMENT_TARGET_NOT_FOUND");
            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn delegated_current_assignment_forwards_actor_and_now() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let facts = CurrentAssignmentFacts {
                permissions: vec!["files.read".into()],
                assigned_modules: vec!["files".into()],
                role_permissions: vec![],
            };
            let port = FakeDelegatedCurrent {
                row: Some(facts.clone()),
                ..FakeDelegatedCurrent::default()
            };
            let watch = port.clone();
            let delegated = DelegatedCurrentAssignmentFacts::new(port);
            let actor = AttachmentActorView {
                user_id: "staff-1".into(),
                company_id: "company-1".into(),
                assignment_id: "assignment-1".into(),
                role: "support_agent".into(),
                branch_id: Some("branch-1".into()),
                department_id: None,
                permissions: vec![],
                modules: vec![],
            };
            let error = delegated
                .read_current_assignment(&mut connection, &actor, NOW)
                .await
                .unwrap_err();
            assert_eq!(business_code(error), "FILES_TRANSACTION_REQUIRED");
            assert!(watch.calls.lock().unwrap().is_empty());
            let mut tx = connection.begin().await.unwrap();
            let got = delegated
                .read_current_assignment(&mut tx, &actor, NOW)
                .await
                .unwrap();
            assert_eq!(got, Some(facts));
            assert_eq!(
                *watch.calls.lock().unwrap(),
                vec![("staff-1".to_owned(), NOW)]
            );
            assert_eq!(*watch.in_tx.lock().unwrap(), vec![true]);

            let inactive =
                DelegatedCurrentAssignmentFacts::new(FakeDelegatedCurrent::default());
            let got = inactive
                .read_current_assignment(&mut tx, &actor, NOW)
                .await
                .unwrap();
            assert_eq!(got, None);
            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn pooled_facts_select_shared_only_for_the_same_pool() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        use std::time::Duration;

        let config =
            DatabaseConfig::from_url("postgres://postgres:postgres@127.0.0.1:1/erpx").unwrap();
        let limits = PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_millis(50),
        };
        let holding = connect_pool_lazy(&config, limits).unwrap();
        assert!(
            PooledPortalBindingFacts::select(
                &holding,
                holding.clone(),
                PortalPurchaseMode::Disabled,
            )
            .pool
            .is_none()
        );
        let other = connect_pool_lazy(&config, limits).unwrap();
        assert!(
            PooledPortalBindingFacts::select(&holding, other.clone(), PortalPurchaseMode::Disabled)
                .pool
                .is_some()
        );
        assert!(PooledCurrentAssignmentFacts::select(&holding, holding.clone())
            .pool
            .is_none());
        assert!(
            PooledCurrentAssignmentFacts::select(&holding, other)
                .pool
                .is_some()
        );
    }

    #[tokio::test]
    async fn pooled_facts_shared_uses_caller_connection_and_independent_fails_closed() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        use std::time::Duration;

        assert!(
            PooledPortalBindingFacts::shared(PortalPurchaseMode::Disabled)
                .pooled_connection()
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            PooledCurrentAssignmentFacts::shared()
                .pooled_connection()
                .await
                .unwrap()
                .is_none()
        );
        let config =
            DatabaseConfig::from_url("postgres://postgres:postgres@127.0.0.1:1/erpx").unwrap();
        let limits = PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_millis(50),
        };
        let pool = connect_pool_lazy(&config, limits).unwrap();
        let binding = PooledPortalBindingFacts::independent(
            PortalPurchaseMode::Disabled,
            pool.clone(),
        );
        let error = binding.pooled_connection().await.unwrap_err();
        assert_eq!(business_code(error), "CUSTOMER_PORTAL_BINDING_UNAVAILABLE");
        let current = PooledCurrentAssignmentFacts::independent(pool);
        let error = current.pooled_connection().await.unwrap_err();
        assert_eq!(
            business_code(error),
            "CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn pooled_binding_independent_reads_owner_pool_and_never_falls_back() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database_pair(2, |caller_pool, owner_pool, _restorer| async move {
            const BINDING_DDL: &str = "CREATE TABLE customer_access_bindings(id text PRIMARY KEY,company_id text NOT NULL,order_id text NOT NULL,customer_id text NOT NULL,version bigint NOT NULL); \
                 CREATE TABLE commerce_orders(id text PRIMARY KEY,company_id text,branch_id text,department_id text,kind text,number bigint,party_id text,warehouse_id text,currency text,order_date bigint,due_date bigint,note text,state text,subtotal_minor bigint,tax_minor bigint,source_id text,version bigint,created_by text,approved_by text,created_at bigint,updated_at bigint,price_list_id text,price_list_version bigint,discount_reason text,discount_approval_required boolean,discount_approved_by text,discount_approved_at bigint); \
                 INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,party_id) VALUES('order-1','company-1','branch-1','dept-1','sales','customer-1'); \
                 INSERT INTO customer_access_bindings VALUES('binding-1','company-1','order-1','customer-1',4)";
            let mut owner = owner_pool.raw().acquire().await.unwrap();
            sqlx::raw_sql(BINDING_DDL).execute(&mut *owner).await.unwrap();
            drop(owner);
            let query = PortalBindingQuery {
                external: false,
                user_id: None,
                email_lowercase: None,
                target_id: "binding-1".to_owned(),
                company_id: "company-1".to_owned(),
                now: NOW,
            };
            let mut connection = caller_pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let independent = DelegatedPortalBindingFacts::new(
                PooledPortalBindingFacts::independent(
                    PortalPurchaseMode::Disabled,
                    owner_pool.clone(),
                ),
            );
            let got = independent
                .read_portal_binding(&mut tx, &query)
                .await
                .unwrap();
            assert_eq!(got, Some(binding_row()));
            tx.rollback().await.unwrap();
            sqlx::raw_sql(BINDING_DDL)
                .execute(&mut *connection)
                .await
                .unwrap();
            let mut tx = connection.begin().await.unwrap();
            let shared = DelegatedPortalBindingFacts::new(PooledPortalBindingFacts::shared(
                PortalPurchaseMode::Disabled,
            ));
            let got = shared.read_portal_binding(&mut tx, &query).await.unwrap();
            assert_eq!(got, Some(binding_row()));
            tx.rollback().await.unwrap();
            use erpx_platform_runtime_server::public::postgres::{
                DatabaseConfig, PoolLimits, connect_pool_lazy,
            };
            use std::time::Duration;
            let config =
                DatabaseConfig::from_url("postgres://postgres:postgres@127.0.0.1:1/erpx")
                    .unwrap();
            let limits = PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_millis(50),
            };
            let unreachable = connect_pool_lazy(&config, limits).unwrap();
            let stranded = DelegatedPortalBindingFacts::new(
                PooledPortalBindingFacts::independent(
                    PortalPurchaseMode::Disabled,
                    unreachable,
                ),
            );
            let mut tx = connection.begin().await.unwrap();
            let error = stranded
                .read_portal_binding(&mut tx, &query)
                .await
                .unwrap_err();
            assert_eq!(business_code(error), "CUSTOMER_PORTAL_BINDING_UNAVAILABLE");
            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn pooled_current_independent_reads_identity_pool_and_never_falls_back() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database_pair(2, |caller_pool, owner_pool, _restorer| async move {
            const CURRENT_DDL: &str = "CREATE TABLE assignments(id text PRIMARY KEY,company_id text NOT NULL,user_id text NOT NULL,role text NOT NULL,modules_json jsonb NOT NULL,scope_kind text NOT NULL,scope_node_id text); \
                 CREATE TABLE iam_roles(id text PRIMARY KEY,company_id text NOT NULL,published_revision bigint NOT NULL,status text NOT NULL); \
                 CREATE TABLE iam_role_revisions(company_id text NOT NULL,role_id text NOT NULL,revision bigint NOT NULL,permissions_json jsonb NOT NULL); \
                 CREATE TABLE iam_permissions(id text PRIMARY KEY); \
                 CREATE FUNCTION iam_assignment_active(text,bigint) RETURNS boolean LANGUAGE sql AS $$SELECT true$$; \
                 CREATE FUNCTION iam_principal_active(text,text,bigint) RETURNS boolean LANGUAGE sql AS $$SELECT true$$; \
                 CREATE FUNCTION iam_role_allows(text,text,text) RETURNS boolean LANGUAGE sql AS $$SELECT false$$; \
                 INSERT INTO assignments VALUES('assignment-1','company-1','staff-1','support_agent','[\"files\"]'::jsonb,'branch','branch-1'); \
                 INSERT INTO iam_roles VALUES('support_agent','company-1',1,'active'); \
                 INSERT INTO iam_role_revisions VALUES('company-1','support_agent',1,'[\"files.read\"]'::jsonb)";
            let mut owner = owner_pool.raw().acquire().await.unwrap();
            sqlx::raw_sql(CURRENT_DDL).execute(&mut *owner).await.unwrap();
            drop(owner);
            let actor = AttachmentActorView {
                user_id: "staff-1".into(),
                company_id: "company-1".into(),
                assignment_id: "assignment-1".into(),
                role: "support_agent".into(),
                branch_id: Some("branch-1".into()),
                department_id: None,
                permissions: vec![],
                modules: vec![],
            };
            let expected = CurrentAssignmentFacts {
                permissions: vec![],
                assigned_modules: vec!["files".into()],
                role_permissions: vec!["files.read".into()],
            };
            let mut connection = caller_pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let independent = DelegatedCurrentAssignmentFacts::new(
                PooledCurrentAssignmentFacts::independent(owner_pool.clone()),
            );
            let got = independent
                .read_current_assignment(&mut tx, &actor, NOW)
                .await
                .unwrap();
            assert_eq!(got, Some(expected.clone()));
            tx.rollback().await.unwrap();
            sqlx::raw_sql(CURRENT_DDL)
                .execute(&mut *connection)
                .await
                .unwrap();
            let mut tx = connection.begin().await.unwrap();
            let shared =
                DelegatedCurrentAssignmentFacts::new(PooledCurrentAssignmentFacts::shared());
            let got = shared
                .read_current_assignment(&mut tx, &actor, NOW)
                .await
                .unwrap();
            assert_eq!(got, Some(expected));
            tx.rollback().await.unwrap();
            use erpx_platform_runtime_server::public::postgres::{
                DatabaseConfig, PoolLimits, connect_pool_lazy,
            };
            use std::time::Duration;
            let config =
                DatabaseConfig::from_url("postgres://postgres:postgres@127.0.0.1:1/erpx")
                    .unwrap();
            let limits = PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_millis(50),
            };
            let unreachable = connect_pool_lazy(&config, limits).unwrap();
            let stranded = DelegatedCurrentAssignmentFacts::new(
                PooledCurrentAssignmentFacts::independent(unreachable),
            );
            let mut tx = connection.begin().await.unwrap();
            let error = stranded
                .read_current_assignment(&mut tx, &actor, NOW)
                .await
                .unwrap_err();
            assert_eq!(
                business_code(error),
                "CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE"
            );
            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn pooled_transactions_begin_serializable() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = PooledPortalBindingFacts::pooled_transaction(&mut connection)
                .await
                .unwrap();
            let level: String = sqlx::query_scalar("SHOW transaction_isolation")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(level, "serializable");
            tx.rollback().await.unwrap();
            let mut tx = PooledCurrentAssignmentFacts::pooled_transaction(&mut connection)
                .await
                .unwrap();
            let level: String = sqlx::query_scalar("SHOW transaction_isolation")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(level, "serializable");
            tx.rollback().await.unwrap();
        })
        .await;
    }
}
