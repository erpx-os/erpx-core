//! Private Field file ingress. Filesystem work occurs between short, independently
//! authorized SERIALIZABLE units; HTTP input never supplies storage authority.
use crate::{
    field_attachment_intake::FieldAttachmentIntakeAuthority,
    field_attachment_intake_http::{
        FieldIntakeTarget, HttpState, SelectionResolver, ingress, isolated_identity_matches,
        proof_keys_cover, response,
    },
    files_system_scan::IsolatedFilesProof,
    http_scope::BusinessScopeSlugs,
    runtime_database::{
        ISOLATED_FILES_DATABASE, ISOLATED_FILES_ROLE, IsolatedDatabaseBinding, RuntimeDatabase,
        require_trusted_files_database,
    },
};
use axum::{
    Router,
    extract::{Path, RawQuery, Request, State},
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use erpx_files_server::public::field_visit_intake::{
    FieldIntakeAuthority, FieldIntakeScope, IntakeOwner,
};
use erpx_files_server::public::{
    attachment_scan::{AttachmentScanScope, LocalSanitizationStore},
    field_visit_upload::*,
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::{
    AccountPolicy,
    account_holding_bindings::ConfiguredHoldingRegistry,
    effective_authority::{
        HoldingWorkSourcePreparation, SelectedIngressFuture, SelectedTransportCallbacks,
        SelectedTypedRequest, SelectedWorkIngress, WorkAuthorizationRequest,
    },
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use sqlx::{PgConnection, PgPool};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
type Error = PgTransactionError<BusinessError>;
pub struct FieldUploadTarget<C> {
    pub intake: Arc<FieldIntakeTarget<C>>,
    pub pool: PgPool,
    pub writer: LocalFieldQuarantineWriter,
    pub store: LocalSanitizationStore,
}
pub(crate) struct IsolatedFieldUploadTarget<C> {
    pub(crate) upload: FieldUploadTarget<C>,
    pub(crate) holding_pool: PgPool,
    pub(crate) binding: IsolatedDatabaseBinding,
    pub(crate) proofs: BTreeMap<CompanyId, Arc<IsolatedFilesProof>>,
}
struct IsolatedUploadGuard {
    holding_pool: PgPool,
    binding: IsolatedDatabaseBinding,
    proofs: BTreeMap<CompanyId, Arc<IsolatedFilesProof>>,
    files_binding: String,
}
struct UploadState<C> {
    ingress: HttpState<C>,
    targets: BTreeMap<(String, String), Arc<FieldUploadTarget<C>>>,
    isolated: BTreeMap<(String, String), Arc<IsolatedUploadGuard>>,
    profile: UploadProfile,
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FIELD_UPLOAD_RUNTIME_UNAVAILABLE",
        "The Field file runtime is unavailable.",
    )
}
fn invalid() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid file request.")
}
pub fn field_upload_router<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<FieldUploadTarget<C>>,
) -> Result<Router, BusinessError> {
    upload_router(
        policy,
        registry,
        scopes,
        targets,
        UploadProfile::Visit,
        Vec::new(),
    )
}
pub(crate) fn field_upload_router_isolated<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<IsolatedFieldUploadTarget<C>>,
    owners: &[&RuntimeDatabase],
) -> Result<Router, BusinessError> {
    if targets.is_empty() || owners.is_empty() {
        return Err(unavailable());
    }
    let mut uploads = Vec::with_capacity(targets.len());
    let mut guards = Vec::with_capacity(targets.len());
    for target in targets {
        let t = &target.upload.intake;
        let registration = policy
            .audience(&t.host)
            .and_then(|a| registry.expected_for_audience(&a).ok())
            .filter(|h| h.slug == t.holding_slug && h.holding_id == t.holding)
            .ok_or_else(unavailable)?;
        require_trusted_files_database(Some(&target.binding), owners)
            .map_err(|_| unavailable())?;
        if registration.files_binding.is_empty() || target.proofs.is_empty() {
            return Err(unavailable());
        }
        let proof_companies = target.proofs.keys().cloned().collect::<BTreeSet<CompanyId>>();
        if !proof_keys_cover(t.companies.as_ref(), &proof_companies) {
            return Err(unavailable());
        }
        for (company, proof) in &target.proofs {
            if proof.holding_id() != &t.holding || proof.company_id() != company {
                return Err(unavailable());
            }
            let proof_scope = AttachmentScanScope {
                holding_id: proof.holding_id().clone(),
                company_id: proof.company_id().clone(),
            };
            proof
                .require_matches(&target.binding, &proof_scope, &registration.files_binding)
                .map_err(|_| unavailable())?;
        }
        guards.push((
            (t.host.clone(), t.holding_slug.clone()),
            Arc::new(IsolatedUploadGuard {
                holding_pool: target.holding_pool.clone(),
                binding: target.binding.clone(),
                proofs: target.proofs.clone(),
                files_binding: registration.files_binding.clone(),
            }),
        ));
        uploads.push(target.upload);
    }
    upload_router(
        policy,
        registry,
        scopes,
        uploads,
        UploadProfile::Visit,
        guards,
    )
}
// Trusted composition chooses the owner; request labels never select authority.
#[derive(Clone)]
enum UploadProfile {
    Visit,
    #[cfg(feature = "finance-field-write")]
    Finance(
        Arc<
            BTreeMap<
                (String, String),
                crate::finance_journal_create::FinanceJournalCreateConfiguration,
            >,
        >,
    ),
    #[cfg(feature = "finance-field-write")]
    Journal(
        Arc<
            BTreeMap<
                (String, String),
                crate::finance_journal_create::FinanceJournalCreateConfiguration,
            >,
        >,
        Arc<BTreeMap<erpx_platform_shared_server::public::HoldingId, bool>>,
    ),
}
impl UploadProfile {
    fn owner(&self) -> IntakeOwner {
        match self {
            Self::Visit => IntakeOwner::FieldVisit,
            #[cfg(feature = "finance-field-write")]
            Self::Finance(_) => IntakeOwner::FinancePayment,
            #[cfg(feature = "finance-field-write")]
            Self::Journal(..) => IntakeOwner::FieldJournal,
        }
    }
    fn prefix(&self) -> &'static str {
        match self {
            Self::Visit => "field-service",
            #[cfg(feature = "finance-field-write")]
            Self::Finance(_) => "finance/payment-files",
            #[cfg(feature = "finance-field-write")]
            Self::Journal(..) => "finance/journal-files",
        }
    }
}
#[cfg(feature = "finance-field-write")]
pub fn finance_payment_upload_router<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<FieldUploadTarget<C>>,
    configurations: Vec<crate::finance_journal_create::FinanceJournalCreateConfiguration>,
) -> Result<Router, BusinessError> {
    finance_owner_upload_router(
        policy,
        registry,
        scopes,
        targets,
        configurations,
        IntakeOwner::FinancePayment,
        BTreeMap::new(),
    )
}
#[cfg(feature = "finance-field-write")]
pub fn finance_field_journal_upload_router<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<FieldUploadTarget<C>>,
    configurations: Vec<crate::finance_journal_create::FinanceJournalCreateConfiguration>,
    binding_modes: BTreeMap<erpx_platform_shared_server::public::HoldingId, bool>,
) -> Result<Router, BusinessError> {
    finance_owner_upload_router(
        policy,
        registry,
        scopes,
        targets,
        configurations,
        IntakeOwner::FieldJournal,
        binding_modes,
    )
}
#[cfg(feature = "finance-field-write")]
fn finance_owner_upload_router<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<FieldUploadTarget<C>>,
    configurations: Vec<crate::finance_journal_create::FinanceJournalCreateConfiguration>,
    owner: IntakeOwner,
    binding_modes: BTreeMap<erpx_platform_shared_server::public::HoldingId, bool>,
) -> Result<Router, BusinessError> {
    let mut configs = BTreeMap::new();
    for c in configurations {
        if !targets.iter().any(|t| t.intake.holding == c.holding) {
            return Err(unavailable());
        }
        if configs
            .insert(
                (c.holding.as_str().to_owned(), c.company.as_str().to_owned()),
                c,
            )
            .is_some()
        {
            return Err(unavailable());
        }
    }
    if configs.is_empty() {
        return Err(unavailable());
    }
    upload_router(
        policy,
        registry,
        scopes,
        targets,
        match owner {
            IntakeOwner::FinancePayment => UploadProfile::Finance(Arc::new(configs)),
            IntakeOwner::FieldJournal => {
                UploadProfile::Journal(Arc::new(configs), Arc::new(binding_modes))
            }
            _ => return Err(unavailable()),
        },
        Vec::new(),
    )
}
fn upload_router<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<FieldUploadTarget<C>>,
    profile: UploadProfile,
    isolated: Vec<((String, String), Arc<IsolatedUploadGuard>)>,
) -> Result<Router, BusinessError> {
    policy.validate()?;
    let mut map = BTreeMap::new();
    let mut intake = BTreeMap::new();
    for target in targets {
        let t = &target.intake;
        if !policy
            .audience(&t.host)
            .and_then(|a| registry.expected_for_audience(&a).ok())
            .is_some_and(|h| h.slug == t.holding_slug && h.holding_id == t.holding)
        {
            return Err(unavailable());
        }
        target.writer.require_available()?;
        target.store.require_available()?;
        let key = (t.host.clone(), t.holding_slug.clone());
        let target = Arc::new(target);
        if map.insert(key.clone(), Arc::clone(&target)).is_some() {
            return Err(unavailable());
        }
        intake.insert(key, target.intake.clone());
    }
    let mut isolated_map = BTreeMap::new();
    for (key, guard) in isolated {
        if isolated_map.insert(key, guard).is_some() {
            return Err(unavailable());
        }
    }
    if !isolated_map.is_empty()
        && (!matches!(profile, UploadProfile::Visit)
            || isolated_map.keys().collect::<Vec<_>>() != map.keys().collect::<Vec<_>>())
    {
        return Err(unavailable());
    }
    let base = format!("/api/v1/holdings/{{holding_slug}}/{}", profile.prefix());
    let router = Router::new();
    #[cfg(feature = "finance-field-write")]
    let router = if matches!(profile, UploadProfile::Journal(..)) {
        router.route(
            &format!("{base}/attachment-sets/{{id}}/bind"),
            post(bind_journal::<C>),
        )
    } else {
        router
    };
    #[cfg(feature = "finance-field-write")]
    let router = if !matches!(profile, UploadProfile::Visit) {
        router
            .route(
                &format!("{base}/attachment-sets"),
                get(sets::<C>).post(create_set::<C>),
            )
            .route(
                &format!("{base}/attachment-links/{{id}}/withdraw"),
                post(withdraw::<C>),
            )
    } else {
        router
    };
    Ok(router
        .route(
            &format!("{base}/attachment-sets/{{id}}/files"),
            post(reserve::<C>),
        )
        .route(&format!("{base}/uploads/{{id}}/content"), put(upload::<C>))
        .route(
            &format!("{base}/attachment-links/{{id}}/status"),
            get(status::<C>),
        )
        .route(
            &format!("{base}/attachment-links/{{id}}/content"),
            get(content::<C>),
        )
        .with_state(Arc::new(UploadState {
            ingress: HttpState {
                policy,
                scopes,
                targets: intake,
            },
            targets: map,
            isolated: isolated_map,
            profile,
        })))
}
#[derive(Clone)]
struct Sources(UploadProfile);
impl HoldingWorkSourcePreparation for Sources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            #[cfg(feature = "finance-field-write")]
            if matches!(self.0, UploadProfile::Journal(..)) {
                return crate::finance_field_journal_files::FinanceFieldJournalIntakeSources
                    .prepare(c)
                    .await;
            }
            #[cfg(feature = "finance-field-write")]
            if matches!(self.0, UploadProfile::Finance(_)) {
                return crate::finance_service_receipt_files::FinancePaymentIntakeSources
                    .prepare(c)
                    .await;
            }
            crate::field_attachment::lock_attachment_sources(c, false).await?;
            erpx_manage_erpx_server::public::lock_beta_policy_sources(c).await?;
            Ok(())
        })
    }
}
struct CurrentActor(IntakeOwner);
impl FieldDenialActorCurrent for CurrentActor {
    fn owner_kind(&self) -> IntakeOwner {
        self.0
    }
    fn require_current<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            erpx_identity_access_server::public::selected_command_authority::require_selected_actor_current(c,actor,now).await
        })
    }
}
enum UploadAuthority<'a, C> {
    Visit(FieldAttachmentIntakeAuthority<'a, C>),
    #[cfg(feature = "finance-field-write")]
    Finance(crate::finance_service_receipt_files::FinancePaymentIntakeAuthority<'a, C>),
    #[cfg(feature = "finance-field-write")]
    Journal(crate::finance_field_journal_files::FinanceFieldJournalIntakeAuthority<'a, C>),
}
impl<C: Clock + Send + Sync> FieldIntakeAuthority for UploadAuthority<'_, C> {
    fn owner_kind(&self) -> IntakeOwner {
        match self {
            Self::Visit(v) => v.owner_kind(),
            #[cfg(feature = "finance-field-write")]
            Self::Finance(v) => v.owner_kind(),
            #[cfg(feature = "finance-field-write")]
            Self::Journal(v) => v.owner_kind(),
        }
    }
    fn authorize<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AuthorizedWorkContext,
        id: &'a str,
        write: bool,
    ) -> PgWorkFuture<'a, FieldIntakeScope, BusinessError> {
        match self {
            Self::Visit(v) => v.authorize(c, actor, id, write),
            #[cfg(feature = "finance-field-write")]
            Self::Finance(v) => v.authorize(c, actor, id, write),
            #[cfg(feature = "finance-field-write")]
            Self::Journal(v) => v.authorize(c, actor, id, write),
        }
    }
    fn revalidate<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AuthorizedWorkContext,
        id: &'a str,
        write: bool,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        match self {
            Self::Visit(v) => v.revalidate(c, actor, id, write),
            #[cfg(feature = "finance-field-write")]
            Self::Finance(v) => v.revalidate(c, actor, id, write),
            #[cfg(feature = "finance-field-write")]
            Self::Journal(v) => v.revalidate(c, actor, id, write),
        }
    }
}
struct Quota;
impl FieldStorageQuota for Quota {
    fn storage_limit<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company: &'a str,
    ) -> PgWorkFuture<'a, Option<i64>, BusinessError> {
        Box::pin(async move {
            erpx_manage_erpx_server::public::company_storage_limit(c, &CompanyId::new(company)?)
                .await
        })
    }
}
#[derive(Clone)]
struct DeferredBody {
    body: Arc<tokio::sync::Mutex<Option<axum::body::Body>>>,
    bytes: Arc<tokio::sync::OnceCell<Option<Vec<u8>>>>,
}
impl DeferredBody {
    fn new(body: axum::body::Body) -> Self {
        Self {
            body: Arc::new(tokio::sync::Mutex::new(Some(body))),
            bytes: Arc::new(tokio::sync::OnceCell::new()),
        }
    }
    async fn read(&self, limit: usize) -> Result<Arc<[u8]>, BusinessError> {
        self.bytes
            .get_or_init(|| async {
                let body = self.body.lock().await.take()?;
                axum::body::to_bytes(body, limit)
                    .await
                    .ok()
                    .map(|v| v.to_vec())
            })
            .await
            .as_ref()
            .map(|v| v.clone().into())
            .ok_or_else(invalid)
    }
}
#[derive(Clone)]
enum Action {
    #[cfg(feature = "finance-field-write")]
    BindBody {
        id: String,
        body: DeferredBody,
        key: Result<String, BusinessError>,
    },
    #[cfg(feature = "finance-field-write")]
    Bind {
        id: String,
        expected: i64,
        key: String,
    },
    #[cfg(feature = "finance-field-write")]
    WithdrawBody {
        id: String,
        body: DeferredBody,
        key: Result<String, BusinessError>,
    },
    #[cfg(feature = "finance-field-write")]
    Withdraw {
        id: String,
        reason: String,
        key: String,
    },
    #[cfg(feature = "finance-field-write")]
    SetBody {
        body: DeferredBody,
        key: Result<String, BusinessError>,
    },
    #[cfg(feature = "finance-field-write")]
    SetCreate {
        input: erpx_files_server::public::field_visit_intake::FieldSetRequest,
        key: String,
    },
    #[cfg(feature = "finance-field-write")]
    SetQuery {
        raw: Option<String>,
    },
    #[cfg(feature = "finance-field-write")]
    SetList {
        query: crate::field_attachment_intake_http::ListIngress,
    },
    Denial {
        id: String,
        variant: FieldContentVariant,
        reason: String,
    },
    ReserveBody {
        id: String,
        body: DeferredBody,
        key: Result<String, BusinessError>,
    },
    PrepareBody {
        id: String,
        body: DeferredBody,
        media: Result<String, BusinessError>,
    },
    Reserve {
        id: String,
        input: Arc<[u8]>,
        key: Result<String, BusinessError>,
    },
    Prepare {
        id: String,
        bytes: Arc<[u8]>,
        media: String,
    },
    Complete {
        id: String,
        pin: FieldPublicationPin,
        receipt: Arc<FieldQuarantineReceipt>,
    },
    Status {
        id: String,
    },
    Content {
        id: String,
        variant: FieldContentVariant,
    },
    ContentQuery {
        id: String,
        query: Option<String>,
    },
    Finish {
        bytes: Arc<FieldContentBytes>,
    },
}
impl Action {
    fn record_bind(&self) -> bool {
        #[cfg(feature = "finance-field-write")]
        if matches!(self, Self::BindBody { .. } | Self::Bind { .. }) {
            return true;
        }
        false
    }
    fn gated(&self) -> bool {
        #[cfg(feature = "finance-field-write")]
        if matches!(
            self,
            Self::BindBody { .. }
                | Self::Bind { .. }
                | Self::WithdrawBody { .. }
                | Self::Withdraw { .. }
                | Self::SetBody { .. }
                | Self::SetCreate { .. }
                | Self::SetQuery { .. }
                | Self::SetList { .. }
        ) {
            return true;
        }
        matches!(
            self,
            Self::Denial { .. }
                | Self::ReserveBody { .. }
                | Self::PrepareBody { .. }
                | Self::Reserve { .. }
                | Self::Prepare { .. }
                | Self::Complete { .. }
                | Self::Status { .. }
                | Self::Content { .. }
                | Self::ContentQuery { .. }
                | Self::Finish { .. }
        )
    }
    fn write(&self) -> bool {
        #[cfg(feature = "finance-field-write")]
        if matches!(
            self,
            Self::SetBody { .. }
                | Self::SetCreate { .. }
                | Self::BindBody { .. }
                | Self::Bind { .. }
                | Self::WithdrawBody { .. }
                | Self::Withdraw { .. }
        ) {
            return true;
        }
        matches!(
            self,
            Self::ReserveBody { .. }
                | Self::PrepareBody { .. }
                | Self::Reserve { .. }
                | Self::Prepare { .. }
                | Self::Complete { .. }
        )
    }
}
enum Output {
    #[cfg(feature = "finance-field-write")]
    JournalBound(crate::field_attachment::FieldAttachmentBindResponse),
    Json(serde_json::Value),
    Prepared(FieldUploadPreparation),
    Witness(FieldContentWitness),
    Content(FieldContentResponse),
}
fn checked(
    value: serde_json::Value,
    check: fn(
        serde_json::Value,
    ) -> Result<
        serde_json::Value,
        crate::field_attachment_intake_contracts::FieldIntakeWireError,
    >,
) -> Result<serde_json::Value, Error> {
    check(value).map_err(|_| {
        erpx_platform_runtime_server::public::postgres::PersistenceError::new("FIELD_UPLOAD_WIRE_INVALID")
            .into()
    })
}
#[cfg(feature = "finance-field-write")]
async fn withdraw_finance_file_in_unit<A: FieldIntakeAuthority>(
    c: &mut PgConnection,
    authority: &A,
    actor: &AuthorizedWorkContext,
    id: &str,
    key: &str,
    reason: &str,
    clock: &impl Clock,
) -> Result<(), Error> {
    if authority.owner_kind() == IntakeOwner::FieldVisit {
        return Err(unavailable().into());
    }
    actor.require_permission("module.finance.read")?;
    if !actor.modules().iter().any(|module| module == "finance") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "MODULE_UNAVAILABLE",
            "This module is unavailable for the current role.",
        ).into());
    }
    erpx_files_server::public::field_visit_link::withdraw_owner_intake_link(
        c, authority, actor, id, key, reason, clock,
    ).await
}

async fn read_owner_file_status_in_unit<A: FieldIntakeAuthority>(
    c: &mut PgConnection,
    authority: &A,
    actor: &AuthorizedWorkContext,
    id: &str,
    read_only: bool,
    now: i64,
) -> Result<serde_json::Value, Error> {
    checked(
        read_field_link_status(c, authority, actor, id, read_only, now).await?,
        crate::field_attachment_intake_contracts::checked_field_file_status,
    )
}

fn completion(value: FieldUploadCompletion) -> serde_json::Value {
    serde_json::json!({"uploadIntentId":value.upload_intent_id,"attachmentLinkId":value.attachment_link_id,"sourceId":value.source_id,"state":value.source_state,"status":"scan_pending"})
}
fn binding<'a, C>(
    s: &'a UploadState<C>,
    intake: &Arc<FieldIntakeTarget<C>>,
) -> Result<&'a FieldUploadTarget<C>, BusinessError> {
    s.targets
        .values()
        .find(|t| Arc::ptr_eq(&t.intake, intake))
        .map(|t| &**t)
        .ok_or_else(unavailable)
}
async fn require_isolated_upload(
    c: &mut PgConnection,
    guard: &IsolatedUploadGuard,
    holding: &HoldingId,
    company: &CompanyId,
) -> Result<(), BusinessError> {
    use sqlx::Row as _;
    let row = sqlx::query("SELECT current_database()::text AS database,current_user::text AS role")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let database: String = row.try_get("database").map_err(|_| unavailable())?;
    let role: String = row.try_get("role").map_err(|_| unavailable())?;
    let proof = guard.proofs.get(company).ok_or_else(unavailable)?;
    if !isolated_identity_matches(proof.database(), proof.role(), &database, &role) {
        return Err(unavailable());
    }
    let scope = AttachmentScanScope {
        holding_id: holding.clone(),
        company_id: company.clone(),
    };
    proof.require_matches(&guard.binding, &scope, &guard.files_binding)
}
async fn require_holding_company_authority(
    pool: &PgPool,
    company: &CompanyId,
) -> Result<(), BusinessError> {
    let mut connection = pool.acquire().await.map_err(|_| unavailable())?;
    let assigned = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM assignments WHERE company_id=$1)",
    )
    .bind(company.as_str())
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let roles = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM iam_roles WHERE company_id=$1 AND status='active')",
    )
    .bind(company.as_str())
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    if assigned && roles {
        Ok(())
    } else {
        Err(unavailable())
    }
}
#[allow(dead_code)]
async fn require_not_isolated_files_connection(
    c: &mut PgConnection,
) -> Result<(), BusinessError> {
    use sqlx::Row as _;
    let row = sqlx::query("SELECT current_database()::text AS database,current_user::text AS role")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let database: String = row.try_get("database").map_err(|_| unavailable())?;
    let role: String = row.try_get("role").map_err(|_| unavailable())?;
    if isolated_identity_matches(
        ISOLATED_FILES_DATABASE,
        ISOLATED_FILES_ROLE,
        &database,
        &role,
    ) {
        return Err(unavailable());
    }
    Ok(())
}
async fn require_isolated_pool(
    pool: &PgPool,
    guard: &IsolatedUploadGuard,
) -> Result<(), BusinessError> {
    use sqlx::Row as _;
    let mut connection = pool.acquire().await.map_err(|_| unavailable())?;
    let row = sqlx::query("SELECT current_database()::text AS database,current_user::text AS role")
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let database: String = row.try_get("database").map_err(|_| unavailable())?;
    let role: String = row.try_get("role").map_err(|_| unavailable())?;
    let expected = guard.binding.expected_identity();
    if isolated_identity_matches(&expected.0, &expected.1, &database, &role) {
        Ok(())
    } else {
        Err(unavailable())
    }
}
async fn execute<C: Clock + Send + Sync + 'static>(
    s: &UploadState<C>,
    headers: &HeaderMap,
    slug: &str,
    action: Action,
) -> Result<(Arc<FieldIntakeTarget<C>>, Output), Error> {
    let write = action.write();
    let (intake, host, proof, mut selection) = ingress(&s.ingress, headers, slug.into(), write)?;
    let ingress_target = intake.clone();
    let action_target = intake.clone();
    let isolated_guard = s
        .isolated
        .get(&(
            action_target.host.clone(),
            action_target.holding_slug.clone(),
        ))
        .cloned();
    if let Some(guard) = isolated_guard.as_deref() {
        let request = selection()?;
        require_holding_company_authority(&guard.holding_pool, &request.company_id).await?;
        selection = Box::new(move || Ok::<_, BusinessError>(request)) as SelectionResolver;
    }
    let profile = s.profile.clone();
    let s_profile = s.profile.clone();
    let callbacks = SelectedTransportCallbacks::<_, Action, BusinessError, _>::new::<Output>(
        move |selected: &SelectedWorkIngress<'_>| -> SelectedIngressFuture<Action, BusinessError> {
            let action = action.clone();
            let target = ingress_target.clone();
            let profile = s_profile.clone();
            let holding = selected.holding_id().clone();
            let company = selected.company_id().clone();
            Box::pin(async move {
                if holding != target.holding
                    || matches!(&target.company,crate::service_company_ownership::ServiceCompanyOwnership::Fixed(expected) if expected!=&company)
                {
                    return Err(invalid());
                }
                if target
                    .companies
                    .as_ref()
                    .is_some_and(|companies| !companies.contains(&company))
                {
                    return Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "FIELD_FILES_COMPANY_UNAVAILABLE",
                        "Field files are unavailable for the selected Company.",
                    ));
                }
                if action.record_bind() {
                    // Binding has its existing independent rollback/read-only
                    // policy; storage-intake freeze does not revoke clean binds.
                    target.policy.require_read()?;
                } else if action.write() {
                    target.policy.require_create()?;
                } else {
                    target.policy.require_read()?;
                }
                match action {
                    #[cfg(feature = "finance-field-write")]
                    Action::BindBody { id, body, key } => {
                        let expected = crate::field_attachment_bind::normalize_version(
                            &body.read(2 * 1024 * 1024).await?,
                        )?;
                        let UploadProfile::Journal(_, modes) = &profile else {
                            return Err(unavailable());
                        };
                        match modes.get(&target.holding) {
                            Some(false) => Ok(Action::Bind {
                                id,
                                expected,
                                key: key?,
                            }),
                            Some(true) => Err(BusinessError::new(
                                FailureKind::Unavailable,
                                "ATTACHMENTS_READ_ONLY",
                                "Attachment intake is disabled during rollback. Existing clean bound evidence remains readable.",
                            )),
                            None => Err(BusinessError::new(
                                FailureKind::NotFound,
                                "NOT_FOUND",
                                "Not found.",
                            )),
                        }
                    }
                    #[cfg(feature = "finance-field-write")]
                    Action::WithdrawBody { id, body, key } => Ok(Action::Withdraw {
                        id,
                        reason: crate::field_attachment::normalize_reason(
                            &body.read(2 * 1024 * 1024).await?,
                        )?,
                        key: key?,
                    }),
                    #[cfg(feature = "finance-field-write")]
                    Action::SetBody { body, key } => Ok(Action::SetCreate {
                        input: crate::field_attachment_intake_http::parse_create_for_owner(
                            &body.read(2 * 1024 * 1024).await?,
                            profile.owner(),
                        )?,
                        key: key?,
                    }),
                    #[cfg(feature = "finance-field-write")]
                    Action::SetQuery { raw } => Ok(Action::SetList {
                        query: crate::field_attachment_intake_http::query_for_owner(
                            raw.as_deref(),
                            profile.owner(),
                        )?,
                    }),
                    Action::ContentQuery { id, query } => {
                        let variant = match query.as_deref() {
                            None | Some("") | Some("variant=original") => {
                                FieldContentVariant::Original
                            }
                            Some("variant=preview") => FieldContentVariant::Preview,
                            _ => return Err(invalid()),
                        };
                        Ok(Action::Content { id, variant })
                    }
                    Action::ReserveBody { id, body, key } => Ok(Action::Reserve {
                        id,
                        input: body.read(64 * 1024).await?,
                        key,
                    }),
                    Action::PrepareBody { id, body, media } => Ok(Action::Prepare {
                        id,
                        bytes: body.read(FIELD_UPLOAD_MAX_BYTES as usize).await?,
                        media: media?,
                    }),
                    action => Ok(action),
                }
            })
        },
        |_, e| Err(e),
        move |c, actor, action: Action| {
            let t = action_target.clone();
            let profile = profile.clone();
            let guard = isolated_guard.clone();
            Box::pin(async move {
                t.require_company(actor)?;
                let company = actor.selection().workspace().company_id.clone();
                if action.gated() {
                    if let Some(guard) = guard.as_deref() {
                        require_isolated_upload(&mut *c, guard, &t.holding, &company).await?;
                    }
                }
                let now = t.clock.now().get();
                let authority = match &profile {
                    UploadProfile::Visit => {
                        UploadAuthority::Visit(FieldAttachmentIntakeAuthority::new(
                            actor,
                            &t.holding,
                            &company,
                            &t.catalogue,
                            t.clock.as_ref(),
                        ))
                    }
                    #[cfg(feature = "finance-field-write")]
                    UploadProfile::Finance(configs) => {
                        let config = configs
                            .get(&(t.holding.as_str().to_owned(), company.as_str().to_owned()))
                            .ok_or_else(unavailable)?;
                        UploadAuthority::Finance(crate::finance_service_receipt_files::FinancePaymentIntakeAuthority::for_read(actor,config,t.clock.as_ref()))
                    }
                    #[cfg(feature = "finance-field-write")]
                    UploadProfile::Journal(configs, _) => {
                        let config = configs
                            .get(&(t.holding.as_str().to_owned(), company.as_str().to_owned()))
                            .ok_or_else(unavailable)?;
                        UploadAuthority::Journal(crate::finance_field_journal_files::FinanceFieldJournalIntakeAuthority::for_read(actor,config,t.clock.as_ref()))
                    }
                };
                let read_only = t.policy.require_read()?;
                let result = match action {
                    #[cfg(feature = "finance-field-write")]
                    Action::BindBody { .. } => return Err(unavailable().into()),
                    #[cfg(feature = "finance-field-write")]
                    Action::Bind { id, expected, key } => {
                        let UploadProfile::Journal(configs, _) = &profile else {
                            return Err(unavailable().into());
                        };
                        let config = configs
                            .get(&(t.holding.as_str().to_owned(), company.as_str().to_owned()))
                            .ok_or_else(unavailable)?;
                        Output::JournalBound(
                            Box::pin(crate::finance_field_journal_files_bind::bind(
                                c,
                                actor,
                                config,
                                t.clock.as_ref(),
                                &id,
                                &key,
                                expected,
                            ))
                            .await?,
                        )
                    }
                    #[cfg(feature = "finance-field-write")]
                    Action::WithdrawBody { .. } => return Err(unavailable().into()),
                    #[cfg(feature = "finance-field-write")]
                    Action::Withdraw { id, reason, key } => {
                        withdraw_finance_file_in_unit(
                            c,
                            &authority,
                            actor,
                            &id,
                            &key,
                            &reason,
                            t.clock.as_ref(),
                        )
                        .await?;
                        Output::Json(serde_json::Value::Null)
                    }
                    #[cfg(feature = "finance-field-write")]
                    Action::SetBody { .. } | Action::SetQuery { .. } => {
                        return Err(unavailable().into());
                    }
                    #[cfg(feature = "finance-field-write")]
                    Action::SetCreate { input, key } => {
                        let configs = match &profile {
                            UploadProfile::Finance(configs)
                            | UploadProfile::Journal(configs, _) => configs,
                            _ => return Err(unavailable().into()),
                        };
                        let config = configs
                            .get(&(t.holding.as_str().to_owned(), company.as_str().to_owned()))
                            .ok_or_else(unavailable)?;
                        let availability=erpx_files_server::public::field_visit_intake::FieldIntakeAvailability{uploads_frozen:t.policy.uploads_frozen,scanner_ready:false,preview_ready:false};
                        let response=match &profile{
                            UploadProfile::Finance(_)=>crate::finance_field_files_intake_command::create_finance_payment_proof_set(c,actor,config,t.clock.as_ref(),&input,&key,&availability,t.readiness.as_ref()).await?,
                            UploadProfile::Journal(..)=>crate::finance_field_files_intake_command::create_finance_field_journal_support_set(c,actor,config,t.clock.as_ref(),&input,&key,&availability,t.readiness.as_ref()).await?,
                            _=>return Err(unavailable().into()),
                        };
                        Output::Json(
                            crate::field_attachment_intake_contracts::checked_owner_intake_set(
                                response.data,
                                profile.owner(),
                            )
                            .map_err(|_| {
                                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                                    "FIELD_UPLOAD_WIRE_INVALID",
                                )
                            })?,
                        )
                    }
                    #[cfg(feature = "finance-field-write")]
                    Action::SetList { query } => {
                        if query.never_matches {
                            return Err(
                                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                                    "FILES_VERSION_BIND_INVALID",
                                )
                                .into(),
                            );
                        }
                        let guard =
                            erpx_files_server::public::field_visit_intake::prepare_field_intake(
                                c,
                                &authority,
                                actor,
                                &query.request.target_id,
                                false,
                                now,
                            )
                            .await?;
                        let rows = erpx_files_server::public::field_visit_intake::list_field_sets(
                            c,
                            &guard,
                            &query.request,
                            read_only,
                            now,
                        )
                        .await?;
                        let rows = rows
                            .into_iter()
                            .map(|r| {
                                crate::field_attachment_intake_contracts::checked_owner_intake_set(
                                    r,
                                    profile.owner(),
                                )
                                .map_err(|_| {
                                    erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                                        "FIELD_UPLOAD_WIRE_INVALID",
                                    )
                                })
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        Output::Json(serde_json::Value::Array(rows))
                    }
                    Action::Denial {
                        id,
                        variant,
                        reason,
                    } => {
                        record_field_content_denial(
                            c,
                            &CurrentActor(profile.owner()),
                            actor,
                            &id,
                            if matches!(variant, FieldContentVariant::Original) {
                                "original"
                            } else {
                                "preview"
                            },
                            &reason,
                            t.clock.as_ref(),
                        )
                        .await?;
                        Output::Json(serde_json::Value::Null)
                    }
                    Action::ReserveBody { .. }
                    | Action::PrepareBody { .. }
                    | Action::ContentQuery { .. } => {
                        return Err(unavailable().into());
                    }
                    Action::Reserve { id, input, key } => {
                        let key = key?;
                        let input: FieldFileReservation =
                            serde_json::from_slice(&input).map_err(|_| invalid())?;
                        // A fresh reservation requires current providers, not a stale startup flag.
                        // Replays are still resolved inside the owner; a failed readiness cannot write.
                        let result = reserve_field_file(
                            c, &authority, &Quota, actor, &t.holding, &id, &input, &key, now,
                        )
                        .await?;
                        if !result.replay {
                            let p = t.readiness.probe().await?;
                            if !p.scanner_enabled || !p.scanner_ready || !p.preview_ready {
                                return Err(unavailable().into());
                            }
                        }
                        let value = serde_json::json!({"uploadIntentId":result.upload_intent_id,"attachmentLinkId":result.attachment_link_id,"expiresAt":result.expires_at,"uploadUrl":format!("/api/v1/holdings/{}/{}/uploads/{}/content",t.holding_slug,profile.prefix(),result.upload_intent_id)});
                        Output::Json(checked(value,crate::field_attachment_intake_contracts::checked_field_file_reservation)?)
                    }
                    Action::Prepare { id, bytes, media } => Output::Prepared(
                        prepare_field_upload(
                            c,
                            &authority,
                            actor,
                            &id,
                            &media,
                            bytes.to_vec(),
                            now,
                        )
                        .await?,
                    ),
                    Action::Complete { id, pin, receipt } => {
                        let result = complete_field_upload(
                            c,
                            &authority,
                            actor,
                            &id,
                            &receipt,
                            &pin,
                            t.clock.as_ref(),
                        )
                        .await?;
                        verify_field_completion_pin(c, &pin, t.clock.as_ref()).await?;
                        Output::Json(checked(
                            completion(result),
                            crate::field_attachment_intake_contracts::checked_field_file_upload,
                        )?)
                    }
                    Action::Status { id } => Output::Json(
                        read_owner_file_status_in_unit(c, &authority, actor, &id, read_only, now)
                            .await?,
                    ),
                    Action::Content { id, variant } => Output::Witness(
                        prepare_field_content(c, &authority, actor, &id, variant, read_only, now)
                            .await?,
                    ),
                    Action::Finish { bytes } => Output::Content(
                        finish_field_content(
                            c,
                            &authority,
                            actor,
                            bytes.as_ref().clone(),
                            read_only,
                            now,
                        )
                        .await?,
                    ),
                };
                Ok(Ok(result))
            })
        },
    );
    let access = WorkAuthorizationRequest {
        permission: if matches!(s.profile, UploadProfile::Visit) {
            "records.read"
        } else {
            "module.finance.read"
        }
        .into(),
        module: Some(
            if matches!(s.profile, UploadProfile::Visit) {
                "field_service"
            } else {
                "finance"
            }
            .into(),
        ),
        destination: if matches!(s.profile, UploadProfile::Visit) {
            "service/orders"
        } else if s.profile.owner() == IntakeOwner::FieldJournal {
            "finance/journals"
        } else {
            "finance/payments"
        }
        .into(),
        api: true,
    };
    let validated = intake.clone();
    let value = if matches!(s.profile, UploadProfile::Visit) {
        let SelectedTransportCallbacks {
            ingress,
            read_denied,
            action,
        } = callbacks;
        intake
            .authorizer
            .execute_with_selected_typed_transport_ingress_deferred(
                SelectedTypedRequest {
                    host: &host,
                    proof,
                    input: selection,
                    access,
                    preparation: crate::field_attachment::FieldAttachmentReadSources,
                },
                ingress,
                read_denied,
                move |c, actor, input, _fence| action(c, actor, input),
            )
            .await?
            .map_err(PgTransactionError::Business)?
    } else {
        intake
            .authorizer
            .execute_with_selected_transport_ingress_deferred(
                &host,
                proof,
                selection,
                (access, Sources(s.profile.clone())),
                callbacks,
            )
            .await?
            .map_err(PgTransactionError::Business)?
    };
    Ok((validated, value))
}
fn json_output(value: Result<Output, Error>, created: bool) -> Response {
    response(
        value.and_then(|v| match v {
            Output::Json(v) => Ok(v),
            _ => Err(unavailable().into()),
        }),
        created,
    )
}
#[cfg(feature = "finance-field-write")]
async fn create_set<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<UploadState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let key = erpx_identity_access_server::public::account_inbound_http::unique_request_header(
        &parts.headers,
        "idempotency-key",
    )
    .and_then(|v| {
        v.map(str::to_owned).ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "A valid Idempotency-Key is required.",
            )
        })
    });
    json_output(
        execute(
            &s,
            &parts.headers,
            &slug,
            Action::SetBody {
                body: DeferredBody::new(body),
                key,
            },
        )
        .await
        .map(|(_, o)| o),
        true,
    )
}
#[cfg(feature = "finance-field-write")]
async fn bind_journal<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<UploadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let key = erpx_identity_access_server::public::account_inbound_http::unique_request_header(
        &parts.headers,
        "idempotency-key",
    )
    .and_then(|v| {
        v.map(str::to_owned).ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "A valid Idempotency-Key is required.",
            )
        })
    });
    match execute(
        &s,
        &parts.headers,
        &slug,
        Action::BindBody {
            id,
            body: DeferredBody::new(body),
            key,
        },
    )
    .await
    {
        Ok((_, Output::JournalBound(value))) => {
            let mut response = axum::Json(value).into_response();
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            );
            response
        }
        Err(error) => response(Err(error), false),
        _ => response(Err(unavailable().into()), false),
    }
}
#[cfg(feature = "finance-field-write")]
async fn withdraw<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<UploadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let key = erpx_identity_access_server::public::account_inbound_http::unique_request_header(
        &parts.headers,
        "idempotency-key",
    )
    .and_then(|v| {
        v.map(str::to_owned).ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "A valid Idempotency-Key is required.",
            )
        })
    });
    let result = execute(
        &s,
        &parts.headers,
        &slug,
        Action::WithdrawBody {
            id: id.clone(),
            body: DeferredBody::new(body),
            key,
        },
    )
    .await;
    match result {
        Ok((_, Output::Json(_))) => json_output(
            execute(&s, &parts.headers, &slug, Action::Status { id })
                .await
                .map(|(_, o)| o),
            false,
        ),
        error => json_output(error.map(|(_, o)| o), false),
    }
}
#[cfg(feature = "finance-field-write")]
async fn sets<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<UploadState<C>>>,
    Path(slug): Path<String>,
    RawQuery(raw): RawQuery,
    headers: HeaderMap,
) -> Response {
    json_output(
        execute(&s, &headers, &slug, Action::SetQuery { raw })
            .await
            .map(|(_, o)| o),
        false,
    )
}
async fn reserve<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<UploadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let result = async {
        // The bounded body is read by selected ingress only after current authority.
        let key = erpx_identity_access_server::public::account_inbound_http::unique_request_header(
            &parts.headers,
            "idempotency-key",
        )?
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "A valid Idempotency-Key is required.",
            )
        });
        execute(
            &s,
            &parts.headers,
            &slug,
            Action::ReserveBody {
                id,
                body: DeferredBody::new(body),
                key,
            },
        )
        .await
        .map(|(_, o)| o)
    }
    .await;
    json_output(result, true)
}
async fn status<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<UploadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    json_output(
        execute(&s, &headers, &slug, Action::Status { id })
            .await
            .map(|(_, o)| o),
        false,
    )
}
async fn upload<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<UploadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let result = async {
        let media =
            erpx_identity_access_server::public::account_inbound_http::unique_request_header(
                &parts.headers,
                "content-type",
            )?
            .map(str::to_owned)
            .ok_or_else(invalid);
        let (validated, prepared) = execute(
            &s,
            &parts.headers,
            &slug,
            Action::PrepareBody {
                id: id.clone(),
                body: DeferredBody::new(body),
                media,
            },
        )
        .await?;
        match prepared {
            Output::Prepared(FieldUploadPreparation::Replay(value)) => Ok(Output::Json(checked(
                completion(value),
                crate::field_attachment_intake_contracts::checked_field_file_upload,
            )?)),
            Output::Prepared(FieldUploadPreparation::Pending { publication, pin }) => {
                let binding = binding(&s, &validated)?;
                if let Some(guard) = s.isolated.get(&(
                    binding.intake.host.clone(),
                    binding.intake.holding_slug.clone(),
                )) {
                    require_isolated_pool(&binding.pool, guard).await?;
                }
                let receipt = publish_pinned_field_upload(
                    &binding.writer,
                    &binding.pool,
                    &pin,
                    publication,
                    binding.intake.clock.as_ref(),
                )
                .await?;
                execute(
                    &s,
                    &parts.headers,
                    &slug,
                    Action::Complete {
                        id,
                        pin,
                        receipt: Arc::new(receipt),
                    },
                )
                .await
                .map(|(_, o)| o)
            }
            _ => Err(unavailable().into()),
        }
    }
    .await;
    let mut response = json_output(result, false);
    if response.status() == axum::http::StatusCode::OK {
        *response.status_mut() = axum::http::StatusCode::ACCEPTED;
    }
    response
}
async fn content<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<UploadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let (validated, prepared) = execute(
            &s,
            &headers,
            &slug,
            Action::ContentQuery {
                id: id.clone(),
                query: query.clone(),
            },
        )
        .await?;
        let witness = match prepared {
            Output::Witness(v) => Ok::<FieldContentWitness, Error>(v),
            _ => Err(unavailable().into()),
        }?;
        let binding = binding(&s, &validated)?;
        let bytes = read_field_content_bytes(&binding.store, witness).await?;
        execute(
            &s,
            &headers,
            &slug,
            Action::Finish {
                bytes: Arc::new(bytes),
            },
        )
        .await
        .map(|(_, o)| o)
    }
    .await;
    match result {
        Ok(Output::Content(value)) => {
            use sha2::{Digest, Sha256};
            let checksum = hex::encode(Sha256::digest(&value.bytes));
            let mut response = value.bytes.into_response();
            let media = HeaderValue::from_str(&value.media_type);
            let filename = if value.inline {
                format!("preview-{}", value.filename)
            } else {
                value.filename
            };
            let encoded = filename
                .as_bytes()
                .iter()
                .map(|b| {
                    if b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(b) {
                        (*b as char).to_string()
                    } else {
                        format!("%{b:02X}")
                    }
                })
                .collect::<String>();
            let disposition = HeaderValue::from_str(&format!(
                "{}; filename*=UTF-8''{}",
                if value.inline { "inline" } else { "attachment" },
                encoded
            ));
            let (Ok(media), Ok(disposition)) = (media, disposition) else {
                return json_output(Err(unavailable().into()), false);
            };
            response.headers_mut().insert(
                "x-erpx-checksum-sha256",
                HeaderValue::from_str(&checksum)
                    .map_err(|_| unavailable())
                    .expect("hex digest is an HTTP header"),
            );
            response.headers_mut().insert(header::CONTENT_TYPE, media);
            response
                .headers_mut()
                .insert(header::CONTENT_DISPOSITION, disposition);
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response.headers_mut().insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            response
        }
        Err(e) => {
            if let PgTransactionError::Business(ref failure) = e {
                let variant = if query.as_deref() == Some("variant=preview") {
                    FieldContentVariant::Preview
                } else {
                    FieldContentVariant::Original
                };
                let _ = execute(
                    &s,
                    &headers,
                    &slug,
                    Action::Denial {
                        id,
                        variant,
                        reason: failure.code.to_string(),
                    },
                )
                .await;
            }
            json_output(Err(e), false)
        }
        _ => json_output(Err(unavailable().into()), false),
    }
}

/// Exact owner bindings for the shared browser route. The configured Company
/// maps are derived from the same validated targets as the dedicated routes.
#[cfg(feature = "private-field-api")]
pub(crate) struct WithdrawalOwnerBindings<C> {
    pub(crate) holding: erpx_platform_shared_server::public::HoldingId,
    pub(crate) legacy_generic: bool,
    pub(crate) generic_companies: std::collections::BTreeSet<CompanyId>,
    pub(crate) field: BTreeMap<
        CompanyId,
        crate::field_service_reservation_read::FieldServiceReservationReadConfiguration,
    >,
    pub(crate) payment:
        BTreeMap<CompanyId, crate::finance_journal_create::FinanceJournalCreateConfiguration>,
    pub(crate) journal:
        BTreeMap<CompanyId, crate::finance_journal_create::FinanceJournalCreateConfiguration>,
    pub(crate) policy: crate::field_attachment_intake_http::FieldIntakePolicy,
    pub(crate) clock: Arc<C>,
}

#[cfg(feature = "private-field-api")]
impl<C: Clock + Send + Sync + 'static> crate::files::WithdrawalOwners
    for WithdrawalOwnerBindings<C>
{
    fn generic_company_allowed(
        &self,
        holding: &erpx_platform_shared_server::public::HoldingId,
        company: &CompanyId,
    ) -> bool {
        holding == &self.holding && self.generic_companies.contains(company)
    }

    fn legacy_generic_company_allowed(
        &self,
        holding: &erpx_platform_shared_server::public::HoldingId,
        company: &CompanyId,
    ) -> bool {
        self.legacy_generic && self.generic_company_allowed(holding, company)
    }

    fn legacy_field_alias(&self, holding: &erpx_platform_shared_server::public::HoldingId) -> bool {
        holding == &self.holding && !self.field.is_empty()
    }

    fn prepare<'a>(&'a self, c: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            if !self.field.is_empty() || !self.payment.is_empty() || !self.journal.is_empty() {
                // Acquire the strongest Commercial fence before any owner
                // locking. No source witness binds a snapshot at this stage.
                erpx_commercial_server::public::purchases::lock_purchase_write_sources(c).await?;
            }
            crate::field_attachment_link_routing::lock_withdraw_link_owner_routing_sources(c)
                .await?;
            if !self.field.is_empty() {
                crate::field_service_reservation_read::lock_shared_withdraw_field_sources(c)
                    .await?;
            }
            if !self.journal.is_empty() {
                crate::finance_field_journal_history::lock_field_journal_history_sources_without_commercial(c).await?;
            }
            if !self.payment.is_empty() {
                crate::finance_service_receipt_create::ReceiptSources
                    .prepare(c)
                    .await?;
            }
            // The owner updates links and sets, so take the write-capable
            // fence before acquiring the classifier's weaker Files fence.
            erpx_files_server::public::field_visit_link::lock_field_visit_link_sources_nowait(c)
                .await?;
            erpx_files_server::public::field_attachment_routing::lock_field_attachment_routing_sources(c).await?;
            if !self.journal.is_empty() {
                erpx_manage_erpx_server::public::lock_beta_policy_sources(c).await?;
            }
            Ok(())
        })
    }

    fn withdraw<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AuthorizedWorkContext,
        route: crate::field_attachment_link_routing::WithdrawLinkRoute,
        link_id: &'a str,
        key: &'a str,
        reason: &'a str,
    ) -> PgWorkFuture<
        'a,
        erpx_files_server::public::attachment_http::AttachmentReadHttpReply,
        BusinessError,
    > {
        Box::pin(async move {
            use crate::field_attachment_link_routing::WithdrawLinkRoute;
            use erpx_files_server::public::attachment_http::AttachmentReadHttpReply;
            use serde_json::Value;

            let company = &actor.selection().workspace().company_id;
            let clock = self.clock.as_ref();
            let value = match route {
                WithdrawLinkRoute::Field => {
                    let config = self.field.get(company).ok_or_else(unavailable)?;
                    crate::field_service_reservation_read::withdraw_field_attachment_in_unit(
                        c, actor, config, clock, link_id, key, reason,
                    )
                    .await?;
                    let status = crate::field_service_reservation_read::read_field_attachment_status_in_unit(
                        c, actor, config, clock, link_id,
                    ).await?;
                    return Ok(AttachmentReadHttpReply {
                        data: serde_json::to_value(status.data).map_err(|_| unavailable())?,
                        context: serde_json::to_value(status.context).map_err(|_| unavailable())?,
                    });
                }
                WithdrawLinkRoute::FinancePayment => {
                    let config = self.payment.get(company).ok_or_else(unavailable)?;
                    self.policy.require_create()?;
                    require_not_isolated_files_connection(&mut *c).await?;
                    let authority = crate::finance_service_receipt_files::FinancePaymentIntakeAuthority::for_read(actor, config, clock);
                    withdraw_finance_file_in_unit(
                        c, &authority, actor, link_id, key, reason, clock,
                    )
                    .await?;
                    read_owner_file_status_in_unit(
                        c,
                        &authority,
                        actor,
                        link_id,
                        false,
                        clock.now().get(),
                    )
                    .await?
                }
                WithdrawLinkRoute::FinanceJournal => {
                    let config = self.journal.get(company).ok_or_else(unavailable)?;
                    self.policy.require_create()?;
                    require_not_isolated_files_connection(&mut *c).await?;
                    let authority = crate::finance_field_journal_files::FinanceFieldJournalIntakeAuthority::for_read(actor, config, clock);
                    withdraw_finance_file_in_unit(
                        c, &authority, actor, link_id, key, reason, clock,
                    )
                    .await?;
                    read_owner_file_status_in_unit(
                        c,
                        &authority,
                        actor,
                        link_id,
                        false,
                        clock.now().get(),
                    )
                    .await?
                }
                WithdrawLinkRoute::Generic => return Err(unavailable().into()),
            };
            // Finance's dedicated withdrawal endpoint wraps this checked
            // status as {data}; only journal binding includes a context.
            Ok(AttachmentReadHttpReply {
                data: value,
                context: Value::Null,
            })
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolated_identity_requires_exact_database_and_role() {
        assert!(isolated_identity_matches(
            "erpx_dev_files",
            "erpx_dev_files_app",
            "erpx_dev_files",
            "erpx_dev_files_app",
        ));
        assert!(!isolated_identity_matches(
            "erpx_dev_files",
            "erpx_dev_files_app",
            "erpx_dev_h001_write",
            "erpx_dev_files_app",
        ));
        assert!(!isolated_identity_matches(
            "erpx_dev_files",
            "erpx_dev_files_app",
            "erpx_dev_files",
            "erpx_dev_h001_write_app",
        ));
        assert!(!isolated_identity_matches(
            "erpx_dev_files",
            "erpx_dev_files_app",
            "",
            ""
        ));
    }
    #[test]
    fn proof_keys_cover_requires_exact_company_set() {
        let c1 = CompanyId::new("c001").unwrap();
        let c2 = CompanyId::new("c002").unwrap();
        let both: BTreeSet<CompanyId> = [c1.clone(), c2.clone()].into_iter().collect();
        let one: BTreeSet<CompanyId> = [c1].into_iter().collect();
        let empty = BTreeSet::new();
        assert!(proof_keys_cover(Some(&both), &both));
        assert!(!proof_keys_cover(Some(&both), &one));
        assert!(!proof_keys_cover(Some(&one), &both));
        assert!(!proof_keys_cover(Some(&both), &empty));
        assert!(!proof_keys_cover(None, &empty));
        assert!(!proof_keys_cover(None, &one));
    }
    #[test]
    fn isolated_gate_covers_reads_and_writes() {
        assert!(
            Action::Reserve {
                id: "x".to_owned(),
                input: Arc::<[u8]>::from(&[][..]),
                key: Ok("k".to_owned()),
            }
            .write()
        );
        assert!(
            Action::Prepare {
                id: "x".to_owned(),
                bytes: Arc::<[u8]>::from(&[][..]),
                media: "text/plain".to_owned(),
            }
            .write()
        );
        assert!(
            Action::PrepareBody {
                id: "x".to_owned(),
                body: DeferredBody::new(axum::body::Body::empty()),
                media: Ok("text/plain".to_owned()),
            }
            .write()
        );
        assert!(!Action::Status { id: "x".to_owned() }.write());
        assert!(
            !Action::Content {
                id: "x".to_owned(),
                variant: FieldContentVariant::Original,
            }
            .write()
        );
        assert!(
            !Action::Denial {
                id: "x".to_owned(),
                variant: FieldContentVariant::Preview,
                reason: "denied".to_owned(),
            }
            .write()
        );
        assert!(
            Action::Denial {
                id: "x".to_owned(),
                variant: FieldContentVariant::Preview,
                reason: "denied".to_owned(),
            }
            .gated()
        );
        assert!(
            Action::Status { id: "x".to_owned() }.gated()
        );
        assert!(
            Action::Content {
                id: "x".to_owned(),
                variant: FieldContentVariant::Original,
            }
            .gated()
        );
        assert!(
            Action::ContentQuery {
                id: "x".to_owned(),
                query: None,
            }
            .gated()
        );
    }
}
