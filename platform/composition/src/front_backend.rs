// backends replacing StubFrontIngressBackend (r67h06 draft 01).
// PASTE-READY slice r68i04 against HEAD da28cee386 + r67h06 draft shapes.
// Every trait method delegates to a landed owner port. Where the owner port
// is not yet bound in composition the method fails closed with
// FRONT_BACKEND_UNBOUND (never the stub code FRONT_INGRESS_NOT_WIRED, which
// remains only on UnavailableFrontActor). Per-method GO/NO-GO: REPORT.md.
// Requires draft 02 hunks (FrontActorContext.app/headers + FrontWorkContext
// beta/permissions/person_user_ids) and draft 04 PDA wiring. No gateway pins
// are implied by landing this file.

use std::{collections::BTreeMap, sync::Arc};

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode,
};
use erpx_finance_server::public::{
    company_money::PreferenceInput,
    finance_money_http::{FinanceMoneyHttpBackend, FinanceMoneyHttpRequest},
    hospitality_tax_documents::{
        HospitalityTaxDocuments, PgTaxDocumentEnabledPort, PgTaxDocumentPorts, TaxDocumentActor,
        TaxDocumentEnabledPort,
    },
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::HoldingWorkAuthorizer,
    native_r3_account_quick_access::PgQuickAccessAccess,
    native_r3_front_quick_access::{
        FrontPreferenceScope, FrontQuickAccessChange, FrontQuickAccessPorts, pin_front_preference,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_work_projection_server::public::{
    front_app::{FrontAppKind, FrontWorkspaceScope},
    front_quick_access::{front_action_ids, front_action_item_ids},
};
use serde_json::Value;

use crate::finance_journal_detail::{FinanceJournalDetailService, FinanceJournalReadConfiguration};
use crate::finance_journal_detail_http::FinanceMoneyBackend;
use crate::finance_journal_environment::FinanceJournalEnvironment;
use crate::files::FilesBackend;
use crate::http_scope::BusinessScopeSlugs;
use crate::pms::PmsBackend;
use crate::pos::PosBackend;
use crate::front_ingress::{
    FrontActorContext, FrontAttachmentReply, FrontBrand, FrontFuture, FrontIngressBackend,
    FrontRequest,
};

// ---------------------------------------------------------------------------
// Concrete clock for per-request services (PDA SharedClock is file-private,
// same fix as r67h06 FrontRestoreClock).
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct FrontServiceClock(Arc<dyn Clock + Send + Sync>);
impl Clock for FrontServiceClock {
    fn now(&self) -> TimestampMillis {
        self.0.now()
    }
}

// ---------------------------------------------------------------------------
// Error factories (TS literals: route.ts / application/front-attachments.ts
// / application/home-api.ts at da28cee386).
// ---------------------------------------------------------------------------

fn backend_unbound(group: &'static str) -> BusinessError {
    // Distinct from FRONT_INGRESS_NOT_WIRED (stub): direct-PDA probes can
    // tell "actor/backend not built" from "this group is not wired yet".
    BusinessError::new(
        FailureKind::Unavailable,
        "FRONT_BACKEND_UNBOUND",
        group,
    )
}
fn backend_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("FRONT_BACKEND_CONFIGURATION_INVALID", message)
}
fn command_key_required() -> BusinessError {
    // route.ts:82-86 commandKey()
    BusinessError::invalid(
        "IDEMPOTENCY_KEY_REQUIRED",
        "An Idempotency-Key is required.",
    )
}
fn attachment_key_required() -> BusinessError {
    // application/front-attachments.ts key()
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "A valid Idempotency-Key is required.",
    )
}
fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Use a JSON body.")
}
fn validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid input.")
}
fn request_too_large() -> BusinessError {
    // Ingress status mapper keys 413 off the code (draft 01 status()).
    BusinessError::invalid(
        "REQUEST_BODY_TOO_LARGE",
        "This request is too large.",
    )
}
fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}
fn front_command_forbidden() -> BusinessError {
    // route.ts:249,252,285,290 (generic message; money arm differs)
    BusinessError::new(
        FailureKind::Forbidden,
        "FRONT_COMMAND_FORBIDDEN",
        "Configuration and approvals are handled in ERPX.",
    )
}
fn to_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => backend_unbound("front backend store unavailable"),
    }
}

// ---------------------------------------------------------------------------
// PgFrontIngressBackend — built once in the PDA front block (draft 04).
// Holds per-Holding pools/authorizers (the same supplies PgFrontActor
// receives) plus the already-built quick-access ports (PdaFrontQuickAccess-
// Ports, front block) and the package catalogue. Owner services are built
// per request from (authorizer, holding, company): FinanceJournalDetail-
// Service, PmsService/PmsBackend, PosService/PosBackend, SocialService/
// SocialBackend, FilesService/FilesBackend — exactly the PDA construction
// patterns for the holdings routers (private_development_api.rs at da28).
// ---------------------------------------------------------------------------

pub struct PgFrontIngressBackend {
    pools: BTreeMap<String, DatabasePool>,
    authorizers: BTreeMap<String, Arc<HoldingWorkAuthorizer>>,
    policy: Option<Arc<AccountPolicy>>,
    scopes: Option<Arc<dyn BusinessScopeSlugs>>,
    quick_ports: Option<Arc<dyn FrontQuickAccessPorts>>,
    purchases: Option<Arc<CommercialCatalogue>>,
    finance_environment: Option<FinanceJournalEnvironment>,
    tax_production: bool,
    stripe_realms: BTreeMap<(String, String), erpx_pos_server::public::stripe::StripeRealm>,
    clock: Arc<FrontServiceClock>,
}

impl PgFrontIngressBackend {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        pools: BTreeMap<String, DatabasePool>,
        authorizers: BTreeMap<String, Arc<HoldingWorkAuthorizer>>,
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        quick_ports: Arc<dyn FrontQuickAccessPorts>,
        purchases: Arc<CommercialCatalogue>,
        finance_environment: FinanceJournalEnvironment,
        tax_production: bool,
        stripe_realms: BTreeMap<(String, String), erpx_pos_server::public::stripe::StripeRealm>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, BusinessError> {
        if pools.is_empty()
            || authorizers.is_empty()
            || pools.keys().any(|slug| !authorizers.contains_key(slug))
        {
            return Err(backend_invalid(
                "Use exact distinct registered Holding backend supplies.",
            ));
        }
        Ok(Self {
            pools,
            authorizers,
            policy: Some(policy),
            scopes: Some(scopes),
            quick_ports: Some(quick_ports),
            purchases: Some(purchases),
            finance_environment: Some(finance_environment),
            tax_production,
            stripe_realms,
            clock: Arc::new(FrontServiceClock(clock)),
        })
    }

    /// Fail-closed backend for ingress-only mounts and ingress unit tests.
    /// Every method returns FRONT_BACKEND_UNBOUND before any owner call.
    pub fn fail_closed() -> Self {
        Self {
            pools: BTreeMap::new(),
            authorizers: BTreeMap::new(),
            policy: None,
            scopes: None,
            quick_ports: None,
            purchases: None,
            finance_environment: None,
            tax_production: false,
            stripe_realms: BTreeMap::new(),
            clock: Arc::new(FrontServiceClock(Arc::new(FixedZeroClock))),
        }
    }

    fn pool(&self, holding_slug: &str) -> Result<DatabasePool, BusinessError> {
        self.pools
            .get(holding_slug)
            .cloned()
            .ok_or_else(|| backend_unbound("front backend pool unbound"))
    }
    fn authorizer(
        &self,
        holding_slug: &str,
    ) -> Result<Arc<HoldingWorkAuthorizer>, BusinessError> {
        self.authorizers
            .get(holding_slug)
            .cloned()
            .ok_or_else(|| backend_unbound("front backend authorizer unbound"))
    }
    fn policy(&self) -> Result<Arc<AccountPolicy>, BusinessError> {
        self.policy
            .clone()
            .ok_or_else(|| backend_unbound("front backend policy unbound"))
    }
    fn scopes(&self) -> Result<Arc<dyn BusinessScopeSlugs>, BusinessError> {
        self.scopes
            .clone()
            .ok_or_else(|| backend_unbound("front backend scopes unbound"))
    }
    fn now(&self) -> i64 {
        self.clock.now().get()
    }
}

// ---------------------------------------------------------------------------
// Request helpers. ctx.headers is the ingress-sanitized map (draft 02 H1);
// ctx.app/ctx.work carry the FULL actor facts. D14: PDA backends resolve
// branch/department via BusinessScopeSlugs reading x-erpx-workspace-branch /
// x-erpx-workspace-department (FinanceJournalReadScopeHeaders), while the
// ingress sanitizer sets x-erpx-branch-slug / x-erpx-department-slug.
// backend_headers bridges both families from the proven scope so per-request
// backend context() calls select the same workspace the actor proved.
// ---------------------------------------------------------------------------

fn unique_host(headers: &HeaderMap) -> Result<String, BusinessError> {
    let mut values = headers.get_all(header::HOST).iter();
    let first = values.next().ok_or_else(validation_failed)?;
    if values.next().is_some() {
        return Err(validation_failed());
    }
    first.to_str().map(str::to_owned).map_err(|_| validation_failed())
}

fn scope_slugs(ctx: &FrontActorContext) -> (Option<String>, Option<String>) {
    match &ctx.scope {
        FrontWorkspaceScope::Holding { .. } => (None, None),
        FrontWorkspaceScope::Branch { branch_slug, .. } => (Some(branch_slug.clone()), None),
        FrontWorkspaceScope::Department {
            branch_slug,
            department_slug,
            ..
        } => (branch_slug.clone(), Some(department_slug.clone())),
    }
}

struct FixedZeroClock;
impl Clock for FixedZeroClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(0)
    }
}

fn backend_headers(headers: &HeaderMap, ctx: &FrontActorContext) -> HeaderMap {
    let mut out = headers.clone();
    let set = |out: &mut HeaderMap, key: &'static str, value: &str| {
        if let Ok(value) = HeaderValue::from_str(value) {
            out.insert(key, value);
        }
    };
    let (branch, department) = scope_slugs(ctx);
    if let Some(branch) = &branch {
        set(&mut out, "x-erpx-workspace-branch", branch);
    }
    if let Some(department) = &department {
        set(&mut out, "x-erpx-workspace-department", department);
    }
    set(
        &mut out,
        "x-erpx-context-company",
        &ctx.brand.company_id,
    );
    out
}

fn selection(ctx: &FrontActorContext, mutation: bool) -> Result<HoldingWorkspaceRequest, BusinessError> {
    let (branch_slug, department_slug) = scope_slugs(ctx);
    Ok(HoldingWorkspaceRequest {
        company_id: CompanyId::new(ctx.brand.company_id.clone())?,
        branch_slug,
        department_slug,
        expected: None,
        mutation,
    })
}

fn first_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    // route.ts commandKey(): presence only; CommandKey::new shape-gates.
    let key = headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .ok_or_else(command_key_required)?;
    Ok(key.to_owned())
}

fn attachment_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    // application/front-attachments.ts key(): ^[a-zA-Z0-9:_.-]{8,180}$
    let key = headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .ok_or_else(attachment_key_required)?;
    let valid = (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'));
    if !valid {
        return Err(attachment_key_required());
    }
    Ok(key.to_owned())
}

fn has_permission(ctx: &FrontActorContext, permission: &str) -> bool {
    // FrontWorkContext.permissions comes from command_iam_metadata()
    // (draft 02 H3). Bind-check: same list AuthorizedWorkContext::
    // has_permission consults (project_command_iam projection).
    ctx.work
        .permissions
        .iter()
        .any(|held| held == permission)
}

fn require_permission(ctx: &FrontActorContext, permission: &str) -> Result<(), BusinessError> {
    if has_permission(ctx, permission) {
        Ok(())
    } else {
        Err(permission_required())
    }
}

fn holding_id(ctx: &FrontActorContext) -> Result<HoldingId, BusinessError> {
    HoldingId::new(ctx.work.holding_id.clone()).map_err(|_| backend_invalid("invalid holding id"))
}

fn encode_uri_component(value: &str) -> String {
    // Mirror of domain encodeURIComponent (front_app.rs encode_uri_component).
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')')
        {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

fn query_param(query: &str, name: &str) -> Option<String> {
    // Same lossy decode as the ingress parser (draft 01 percent_decode).
    fn decode(input: &str) -> String {
        let bytes = input.as_bytes();
        let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == b'%' && index + 2 < bytes.len() {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
                if let Ok(value) = u8::from_str_radix(hex, 16) {
                    out.push(value);
                    index += 3;
                    continue;
                }
            }
            out.push(bytes[index]);
            index += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }
    for pair in query.split('&') {
        if let Some((key, value)) = pair.split_once('=') {
            if decode(key) == name {
                return Some(decode(value));
            }
        } else if decode(pair) == name {
            return Some(String::new());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Per-request owner service builders (PDA holdings-router patterns).
// ---------------------------------------------------------------------------

impl PgFrontIngressBackend {
    fn finance_backend(
        &self,
        ctx: &FrontActorContext,
    ) -> Result<FinanceMoneyBackend<FrontServiceClock>, BusinessError> {
        let purchases = self
            .purchases
            .clone()
            .ok_or_else(|| backend_unbound("front finance catalogue unbound"))?;
        let environment = self
            .finance_environment
            .clone()
            .ok_or_else(|| backend_unbound("front finance environment unbound"))?;
        let configuration = FinanceJournalReadConfiguration::new(
            environment,
            holding_id(ctx)?,
            CompanyId::new(ctx.brand.company_id.clone())?,
            purchases,
        )?;
        let service = FinanceJournalDetailService::new(
            self.authorizer(&ctx.brand.holding_slug)?,
            configuration,
            self.clock.clone(),
        );
        Ok(FinanceMoneyBackend::new(
            self.policy()?,
            self.scopes()?,
            Arc::new(service),
        ))
    }

    fn pms_backend(
        &self,
        ctx: &FrontActorContext,
        host: &str,
    ) -> Result<PmsBackend<FrontServiceClock>, BusinessError> {
        let mut service = crate::pms::PmsService::new(
            self.authorizer(&ctx.brand.holding_slug)?,
            crate::pms::PmsConfiguration::new(
                holding_id(ctx)?,
                CompanyId::new(ctx.brand.company_id.clone())?,
            ),
            self.clock.clone(),
        );
        if let Some(mail) =
            crate::pms::PmsService::<FrontServiceClock>::booking_mail_config(format!(
                "https://{host}"
            ))
        {
            service = service.with_booking_mail_config(mail);
        }
        service = service.with_pool(self.pool(&ctx.brand.holding_slug)?);
        Ok(PmsBackend::new(
            self.policy()?,
            self.scopes()?,
            Arc::new(service),
        ))
    }

    fn pos_backend(
        &self,
        ctx: &FrontActorContext,
    ) -> Result<PosBackend<FrontServiceClock>, BusinessError> {
        let mut configuration = crate::pos::PosConfiguration::new(
            holding_id(ctx)?,
            CompanyId::new(ctx.brand.company_id.clone())?,
        );
        let realm_key = (
            ctx.work.holding_id.clone(),
            ctx.brand.company_id.clone(),
        );
        if let Some(realm) = self.stripe_realms.get(&realm_key) {
            configuration = configuration.with_stripe_realm(realm.clone())?;
        }
        let service = crate::pos::PosService::new(
            self.authorizer(&ctx.brand.holding_slug)?,
            configuration,
            self.clock.clone(),
        );
        Ok(PosBackend::new(
            self.policy()?,
            self.scopes()?,
            Arc::new(service),
        ))
    }

    fn social_backend(
        &self,
        ctx: &FrontActorContext,
    ) -> Result<crate::collaboration::SocialBackend<FrontServiceClock>, BusinessError> {
        let service = crate::collaboration::SocialService::new(
            self.authorizer(&ctx.brand.holding_slug)?,
            crate::collaboration::SocialConfiguration::new(
                holding_id(ctx)?,
                CompanyId::new(ctx.brand.company_id.clone())?,
            ),
            self.clock.clone(),
        );
        Ok(crate::collaboration::SocialBackend::new(
            self.policy()?,
            self.scopes()?,
            Arc::new(service),
        ))
    }

    fn files_backend(
        &self,
        ctx: &FrontActorContext,
    ) -> Result<FilesBackend<FrontServiceClock>, BusinessError> {
        let service = crate::files::FilesService::new(
            self.authorizer(&ctx.brand.holding_slug)?,
            crate::files::FilesConfiguration::new(
                holding_id(ctx)?,
                ctx.brand.holding_slug.clone(),
                CompanyId::new(ctx.brand.company_id.clone())?,
            ),
            self.clock.clone(),
        );
        Ok(FilesBackend::new(
            self.policy()?,
            self.scopes()?,
            Arc::new(service),
        ))
    }

    fn quick_ports(&self) -> Result<Arc<dyn FrontQuickAccessPorts>, BusinessError> {
        self.quick_ports
            .clone()
            .ok_or_else(|| backend_unbound("front quick-access ports unbound"))
    }
}

// ---------------------------------------------------------------------------
// FrontIngressBackend impl. Order inside each method mirrors route.ts arm
// order (FULL actor already proven by the ingress wrappers).
// ---------------------------------------------------------------------------

impl PgFrontIngressBackend {
    fn pos_package_mode(&self) -> Result<PackageEnforcementMode, BusinessError> {
        // Mirror of crate::pms::pms_package_mode (private to pms.rs) for
        // ERPX_POS_PACKAGE_ENFORCEMENT (TS posPackageEnforcementMode).
        // Bind-check: dedupe into a shared crate helper at bind time.
        let mode = match std::env::var("ERPX_POS_PACKAGE_ENFORCEMENT").as_deref() {
            Ok("shadow") => PackageEnforcementMode::Shadow,
            Ok("enforced") => PackageEnforcementMode::Enforced,
            Ok("disabled") | Err(std::env::VarError::NotPresent) => {
                PackageEnforcementMode::Disabled
            }
            _ => {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "PACKAGE_ENFORCEMENT_CONFIGURATION",
                    "Package enforcement is unavailable.",
                ));
            }
        };
        if mode != PackageEnforcementMode::Disabled
            && matches!(
                self.finance_environment,
                Some(FinanceJournalEnvironment::Production)
            )
        {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_ENVIRONMENT",
                "Package enforcement is unavailable in this environment.",
            ));
        }
        Ok(mode)
    }
}

impl FrontIngressBackend for PgFrontIngressBackend {
    fn room_charge_reversals<'a>(
        &'a self,
        ctx: &'a FrontActorContext,
        property: Option<&'a str>,
    ) -> FrontFuture<'a, Value> {
        Box::pin(async move {
            use erpx_commercial_server::public::capability_decision::{
                PgCapabilityDecisionReader, purchased_accesses,
            };
            use erpx_pos_server::public::native_room_charges::{
                PgRoomChargeReader, ROOM_CHARGE_CAPABILITIES, RoomChargeDecisionInput,
                RoomChargePurpose, RoomChargeQuery, filter_stage, read as room_read,
                room_charge_decisions,
            };
            let pool = self.pool(&ctx.brand.holding_slug)?;
            let mode = self.pos_package_mode()?;
            let company = ctx.brand.company_id.clone();
            let axes = if mode == PackageEnforcementMode::Disabled {
                Vec::new()
            } else {
                let catalogue = self
                    .purchases
                    .clone()
                    .ok_or_else(|| backend_unbound("front purchase catalogue unbound"))?;
                let company_for_unit = company.clone();
                let now = self.now();
                PgUnitOfWork::new(pool.clone())
                    .run::<_, BusinessError, _>(
                        TransactionOptions::default(),
                        move |connection| {
                            let catalogue = catalogue.clone();
                            let company_for_unit = company_for_unit.clone();
                            Box::pin(async move {
                                let facts = PgCapabilityDecisionReader::new(
                                    CompanyId::new(company_for_unit.clone()).map_err(PgTransactionError::Business)?,
                                    connection,
                                    &catalogue,
                                )
                                .facts()
                                .await?; // owner error is already PgTransactionError
                                let accesses = purchased_accesses(
                                    &catalogue,
                                    &facts,
                                    &company_for_unit,
                                    &ROOM_CHARGE_CAPABILITIES.map(str::to_owned),
                                    mode,
                                    TimestampMillis::new(now),
                                )?;
                                let mut axes = Vec::new();
                                for capability in ROOM_CHARGE_CAPABILITIES {
                                    let access = accesses
                                        .get(capability)
                                        .ok_or_else(|| backend_unbound("purchased access missing"))?;
                                    axes.push((
                                        capability.to_owned(),
                                        RoomChargePurpose::History,
                                        access.history,
                                    ));
                                    axes.push((
                                        capability.to_owned(),
                                        RoomChargePurpose::SettleExisting,
                                        access.settle_existing,
                                    ));
                                }
                                Ok(axes)
                            })
                        },
                    )
                    .await
                    .map_err(to_business)?
            };
            let (actor, package) = room_charge_decisions(&RoomChargeDecisionInput {
                user_id: ctx.work.user_id.clone(),
                person_user_ids: ctx.work.person_user_ids.clone(),
                pos_approve: has_permission(ctx, "pos.approve"),
                pms_approve: has_permission(ctx, "pms.approve"),
                department: ctx.work.department_id.is_some(),
                enforced: mode != PackageEnforcementMode::Disabled,
                axes,
            });
            let query = RoomChargeQuery {
                company,
                branch: ctx.work.branch_id.clone(),
                property: property.map(str::to_owned),
                actor,
                package,
            };
            let reader = PgRoomChargeReader::new(pool);
            let rows = room_read(&reader, &query).await?;
            Ok(Value::Array(filter_stage(rows, ctx.app.as_str())))
        })
    }

    fn money<'a>(&'a self, ctx: &'a FrontActorContext) -> FrontFuture<'a, Value> {
        Box::pin(async move {
            let headers = backend_headers(&ctx.headers, ctx);
            let host = unique_host(&headers)?;
            let backend = self.finance_backend(ctx)?;
            let mut context = backend
                .money_context(FinanceMoneyHttpRequest {
                    host: &host,
                    holding_slug: &ctx.brand.holding_slug,
                    headers: &headers,
                })
                .await?;
            // TS GET money spreads {...moneyContext(actor), canConfirmRate:false}.
            context.can_confirm_rate = false;
            serde_json::to_value(&context).map_err(|_| backend_unbound("money context invalid"))
        })
    }

    fn save_money_preference<'a>(
        &'a self,
        ctx: &'a FrontActorContext,
        body: &'a [u8],
        headers: &'a HeaderMap,
    ) -> FrontFuture<'a, Value> {
        Box::pin(async move {
            // route.ts money arm: JSON parse (INVALID_JSON) -> preferenceSchema
            // (INVALID_CURRENCY, first issue) -> commandKey -> save.
            let value: Value = serde_json::from_slice(body).map_err(|_| invalid_json())?;
            let currency = value
                .get("currency")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    BusinessError::invalid("INVALID_CURRENCY", "Use a current ISO 4217 code.")
                })?;
            let wellformed = currency.len() == 3
                && currency.bytes().all(|byte| byte.is_ascii_uppercase());
            let known = wellformed
                && erpx_finance_server::public::embedded_currency_rules()
                    .map(|rules| rules.definition_scale(currency).is_some())
                    .unwrap_or(false);
            if !known {
                return Err(BusinessError::invalid(
                    "INVALID_CURRENCY",
                    "Use a current ISO 4217 code.",
                ));
            }
            let key = command_key(headers)?;
            let backend_headers = backend_headers(headers, ctx);
            let host = unique_host(&backend_headers)?;
            let backend = self.finance_backend(ctx)?;
            let result = backend
                .save_preference(
                    FinanceMoneyHttpRequest {
                        host: &host,
                        holding_slug: &ctx.brand.holding_slug,
                        headers: &backend_headers,
                    },
                    PreferenceInput {
                        currency: currency.to_owned(),
                    },
                    key,
                )
                .await?;
            serde_json::to_value(&result).map_err(|_| backend_unbound("money preference invalid"))
        })
    }

    fn tax_documents<'a>(
        &'a self,
        ctx: &'a FrontActorContext,
        invoice_id: &'a str,
    ) -> FrontFuture<'a, Value> {
        Box::pin(async move {
            let pool = self.pool(&ctx.brand.holding_slug)?;
            let actor = TaxDocumentActor {
                user_id: ctx.work.user_id.clone(),
                company_id: ctx.brand.company_id.clone(),
                branch_id: ctx.work.branch_id.clone(),
                department_id: ctx.work.department_id.clone(),
                beta: ctx.work.beta,
                permissions: ctx.work.permissions.clone(),
            };
            let enabled: Arc<dyn TaxDocumentEnabledPort> = Arc::new(
                PgTaxDocumentEnabledPort::new(pool.clone(), self.tax_production),
            );
            let invoice_id = invoice_id.to_owned();
            let app = ctx.app.as_str().to_owned();
            let view = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let enabled = enabled.clone();
                    let actor = actor.clone();
                    let invoice_id = invoice_id.clone();
                    let app = app.clone();
                    Box::pin(async move {
                        let ports = PgTaxDocumentPorts::new(connection, Some(enabled));
                        HospitalityTaxDocuments::new(ports)
                            .front_tax_document_view(&actor, &invoice_id, &app)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(to_business)?;
            serde_json::to_value(&view).map_err(|_| backend_unbound("tax document view invalid"))
        })
    }

    fn home_read<'a>(
        &'a self,
        ctx: &'a FrontActorContext,
        rest: &'a [String],
        query: &'a str,
    ) -> FrontFuture<'a, Value> {
        Box::pin(async move {
            // application/home-api.ts pmsHomeRead: require pms.read first.
            require_permission(ctx, "pms.read")?;
            let headers = backend_headers(&ctx.headers, ctx);
            let host = unique_host(&headers)?;
            // hotel-record -> pmsWorkspace detail leg (TS home-api.ts:33-35).
            if rest.len() == 2 && rest[0] == "hotel-record" {
                use erpx_pms_server::public::pms_http::{
                    PmsHttpBackend, PmsHttpWorkspaceRequest, parse_workspace_query,
                };
                let property = query_param(query, "property").unwrap_or_default();
                let raw = format!(
                    "property={}&view=detail&id={}",
                    encode_uri_component(&property),
                    encode_uri_component(&rest[1]),
                );
                let selection = parse_workspace_query(Some(&raw))?;
                let backend = self.pms_backend(ctx, &host)?;
                let reply = backend
                    .workspace(PmsHttpWorkspaceRequest {
                        host: &host,
                        holding_slug: &ctx.brand.holding_slug,
                        headers: &headers,
                        selection,
                    })
                    .await?;
                return Ok(reply.data);
            }
            // posts/{id} -> collaboration postView leg.
            if rest.len() == 2 && rest[0] == "posts" {
                use erpx_collaboration_server::public::social_http::{
                    SocialHttpBackend, SocialHttpPostDetailRequest,
                };
                let backend = self.social_backend(ctx)?;
                return backend
                    .post_detail(SocialHttpPostDetailRequest {
                        host: &host,
                        holding_slug: &ctx.brand.holding_slug,
                        headers: &headers,
                        post_id: &rest[1],
                    })
                    .await;
            }
            // posts/{id}/comments -> collaboration comments page leg.
            if rest.len() == 3 && rest[0] == "posts" && rest[2] == "comments" {
                use erpx_collaboration_server::public::social::{
                    FeedCursor,
                };
                use erpx_collaboration_server::public::social_http::{
                    SocialHttpBackend, SocialHttpCommentsRequest,
                };
                let cursor = match query_param(query, "cursor") {
                    Some(raw) if !raw.is_empty() => {
                        Some(FeedCursor::decode(&raw).map_err(|_| validation_failed())?)
                    }
                    _ => None,
                };
                let backend = self.social_backend(ctx)?;
                let page = backend
                    .comments_page(SocialHttpCommentsRequest {
                        host: &host,
                        holding_slug: &ctx.brand.holding_slug,
                        headers: &headers,
                        post_id: &rest[1],
                        cursor,
                        limit: 20,
                    })
                    .await?;
                return serde_json::to_value(&page)
                    .map_err(|_| backend_unbound("home comments invalid"));
            }
            // Feed (pmsHome tasks+posts+metrics), hotel-sources, handover
            // acknowledgement read and beta/suggestions have no landed Rust
            // composition service behind the Front actor (TS home-api.ts
            // repository legs). Fail closed distinctly; see REPORT.md.
            Err(backend_unbound("front home read leg unbound"))
        })
    }

    fn home_write<'a>(
        &'a self,
        req: &'a FrontRequest,
        ctx: &'a FrontActorContext,
        body: &'a [u8],
    ) -> FrontFuture<'a, Value> {
        Box::pin(async move {
            use erpx_collaboration_server::public::social_http::{
                SocialHttpBackend, SocialHttpCommandRequest,
            };
            require_permission(ctx, "pms.read")?;
            let headers = backend_headers(&req.headers, ctx);
            let host = unique_host(&headers)?;
            let social = &req.rest[1..];
            let raw_body = String::from_utf8_lossy(body).into_owned();
            // Native Collaboration arm (route.ts:170-189): available exactly
            // when the PDA authorizer supply exists (in-process here; the TS
            // arm read ERPX_NATIVE_COLLABORATION_CONFIG instead).
            if let Ok(backend) = self.social_backend(ctx).map(Arc::new) {
                let command = |change: erpx_collaboration_server::public::social::Change,
                               key: String,
                               ordered: Option<String>| {
                    let backend = backend.clone();
                    let host = host.clone();
                    let headers = headers.clone();
                    let holding_slug = ctx.brand.holding_slug.clone();
                    async move {
                        backend
                            .command(SocialHttpCommandRequest {
                                host: &host,
                                holding_slug: &holding_slug,
                                headers: &headers,
                                change,
                                input: Value::Null,
                                ordered_input: ordered,
                                key: CommandKey::new(key)?,
                            })
                            .await
                    }
                };
                if social.len() == 1 && social[0] == "publish" {
                    let key = command_key(&headers)?;
                    let value: Value =
                        serde_json::from_slice(body).map_err(|_| validation_failed())?;
                    let change = parse_draft_save_change(&value, ctx)?;
                    let saved = command(change, key.clone(), Some(raw_body.clone())).await?;
                    let published = command(
                        erpx_collaboration_server::public::social::Change::PublishDraft {
                            id: saved.id.clone(),
                            version: saved.version,
                        },
                        format!("{key}-publish"),
                        None,
                    )
                    .await?;
                    return receipt_value(&published);
                }
                if social.len() == 2 && social[0] == "posts" {
                    let key = command_key(&headers)?;
                    let value: Value =
                        serde_json::from_slice(body).map_err(|_| validation_failed())?;
                    let object = value.as_object().ok_or_else(validation_failed)?;
                    let post_id = social[1].clone();
                    let change = match object.get("action").and_then(Value::as_str) {
                        Some("comment") => {
                            let text = object
                                .get("body")
                                .and_then(Value::as_str)
                                .filter(|text| utf16_len(text) <= 30000)
                                .ok_or_else(validation_failed)?;
                            erpx_collaboration_server::public::social::Change::PublishComment {
                                post_id,
                                body: text.to_owned(),
                                parent_comment_id: object
                                    .get("parentCommentId")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned),
                                mentions: parse_mentions(object.get("mentions"))?,
                                comment_upload_id: None,
                            }
                        }
                        Some("appreciate") => {
                            erpx_collaboration_server::public::social::Change::SetReaction {
                                post_id,
                                active: object
                                    .get("active")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(true),
                            }
                        }
                        Some("follow") => {
                            erpx_collaboration_server::public::social::Change::SetFollow {
                                target: erpx_collaboration_server::public::social::FollowTarget::Post,
                                target_id: post_id,
                                active: object
                                    .get("active")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(true),
                            }
                        }
                        Some("edit") => {
                            let expected = object
                                .get("expectedVersion")
                                .and_then(Value::as_i64)
                                .filter(|version| *version > 0)
                                .ok_or_else(validation_failed)?;
                            erpx_collaboration_server::public::social::Change::EditPost {
                                id: post_id,
                                expected_version: expected,
                                body: object
                                    .get("body")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_owned(),
                                mentions: parse_mentions(object.get("mentions"))?,
                                content_json: None,
                                rich_content_json: object
                                    .get("richContent")
                                    .map(|raw| raw.to_string()),
                                edit_upload_id: None,
                            }
                        }
                        Some("retract") => {
                            let expected = object
                                .get("expectedVersion")
                                .and_then(Value::as_i64)
                                .filter(|version| *version > 0)
                                .ok_or_else(validation_failed)?;
                            erpx_collaboration_server::public::social::Change::RetractPost {
                                id: post_id,
                                expected_version: expected,
                            }
                        }
                        _ => return Err(validation_failed()),
                    };
                    let receipt = command(change, key, Some(raw_body.clone())).await?;
                    return receipt_value(&receipt);
                }
                if social.len() == 1 && social[0] == "handover" {
                    let key = command_key(&headers)?;
                    let value: Value =
                        serde_json::from_slice(body).map_err(|_| validation_failed())?;
                    let object = value.as_object().ok_or_else(validation_failed)?;
                    let sources: Vec<erpx_collaboration_server::public::social::HandoverSource> =
                        serde_json::from_value(object.get("sources").cloned().unwrap_or_default())
                            .map_err(|_| validation_failed())?;
                    let change =
                        erpx_collaboration_server::public::social::Change::PublishHandoverPost {
                            date: object
                                .get("date")
                                .and_then(Value::as_str)
                                .ok_or_else(validation_failed)?
                                .to_owned(),
                            body: object
                                .get("body")
                                .and_then(Value::as_str)
                                .ok_or_else(validation_failed)?
                                .to_owned(),
                            recipient_ids: serde_json::from_value(
                                object.get("recipientIds").cloned().unwrap_or_default(),
                            )
                            .map_err(|_| validation_failed())?,
                            sources,
                        };
                    let receipt = command(change, key, Some(raw_body.clone())).await?;
                    return receipt_value(&receipt);
                }
                // Unmatched native shapes fall through to the TS arm below.
            }
            // TS pmsHomeWrite arm (route.ts:190-196 + home-api.ts write).
            if social.len() == 1 && social[0] == "handover" {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "NATIVE_COLLABORATION_UNAVAILABLE",
                    "The native Collaboration service is unavailable.",
                ));
            }
            if social.len() == 3 && social[0] == "handover" && social[2] == "acknowledgement" {
                let version_raw = first_header(&headers, "x-erpx-handover-version");
                let version = match version_raw {
                    Some(raw) => {
                        let valid = !raw.is_empty()
                            && raw.bytes().all(|byte| byte.is_ascii_digit())
                            && raw.as_bytes()[0] != b'0'
                            && raw.len() <= 16;
                        let parsed = if valid { raw.parse::<i64>().ok() } else { None };
                        match parsed.filter(|value| *value <= 9_007_199_254_740_991) {
                            Some(value) => value,
                            None => {
                                return Err(BusinessError::invalid(
                                    "HANDOVER_VERSION_INVALID",
                                    "Provide the handover version shown on this page.",
                                ));
                            }
                        }
                    }
                    None => {
                        return Err(backend_unbound(
                            "front handover acknowledgement version unbound",
                        ));
                    }
                };
                let _: Value = serde_json::from_slice(body).map_err(|_| validation_failed())?;
                let key = command_key(&headers)?;
                let ledger = crate::operations::native_handover_ack::PgAckCommandLedger::new([(
                    (
                        ctx.brand.company_id.clone(),
                        ctx.brand.holding_slug.clone(),
                    ),
                    self.pool(&ctx.brand.holding_slug)?,
                )]);
                use erpx_operations_server::public::native_r3_handover_ack_write::{
                    AckCommandLedger, AckCommit,
                };
                ledger
                    .commit(AckCommit {
                        key: &key,
                        company: &ctx.brand.company_id,
                        holding_slug: &ctx.brand.holding_slug,
                        user: &ctx.work.user_id,
                        post_id: &social[1],
                        post_version: version,
                        now: self.now(),
                    })
                    .await?;
                return Ok(serde_json::json!({
                    "postId": social[1],
                    "postVersion": version,
                    "acknowledged": true,
                }));
            }
            if social.len() == 1 && social[0] == "publish" {
                // Social supply missing: TS arm purpose gate, then unbound.
                let value: Value =
                    serde_json::from_slice(body).map_err(|_| validation_failed())?;
                if value.get("purpose").and_then(Value::as_str) == Some("handover") {
                    return Err(BusinessError::invalid(
                        "HANDOVER_SOURCES_REQUIRED",
                        "Use the handover form to choose work and recipients.",
                    ));
                }
                return Err(backend_unbound("front home publish unbound"));
            }
            Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ))
        })
    }

    fn quick_access<'a>(
        &'a self,
        req: &'a FrontRequest,
        ctx: &'a FrontActorContext,
        body: &'a [u8],
    ) -> FrontFuture<'a, Value> {
        Box::pin(async move {
            // frontCompanyQuickAccessRequest (front-quick-access-request.ts):
            // surface front-{app}, contextKey companyId, availableIds =
            // permission-filtered action ids. The TS refreshed-actor scope
            // compare (FRONT_CONTEXT_CHANGED) is skipped under the ingress
            // single-resolution actor (D7); expectedVersion CAS still guards.
            let ports = self.quick_ports()?;
            let headers = backend_headers(&req.headers, ctx);
            let host = unique_host(&headers)?;
            let scope = FrontPreferenceScope {
                surface: format!("front-{}", ctx.app.as_str()),
                context_key: ctx.brand.company_id.clone(),
                available_ids: front_action_item_ids(ctx.app, |permission| {
                    has_permission(ctx, permission)
                }),
            };
            let reply = if req.method == "GET" {
                ports
                    .read_preference(&host, &headers, &ctx.work.user_id, &scope)
                    .await?
            } else {
                let change = parse_quick_change(body, &headers)?;
                ports
                    .save_preference(&host, &headers, &ctx.work.user_id, &scope, &change)
                    .await?
            };
            Ok(pin_front_preference(&reply)?.into_value())
        })
    }

    fn legacy_quick_access<'a>(
        &'a self,
        req: &'a FrontRequest,
        brand: &'a FrontBrand,
        body: &'a [u8],
    ) -> FrontFuture<'a, Value> {
        Box::pin(async move {
            // frontLegacyQuickAccessRequest: surface front-{app}, contextKey
            // companyId, availableIds = ALL action ids; brand-only flavour
            // (no FULL actor). Session user resolved through the ports.
            let ports = self.quick_ports()?;
            let host = unique_host(&req.headers)?;
            let user_id = ports.session_user_id(&host, &req.headers).await?;
            let scope = FrontPreferenceScope {
                surface: format!("front-{}", req.app.as_str()),
                context_key: brand.company_id.clone(),
                available_ids: front_action_ids(req.app),
            };
            let reply = if req.method == "GET" {
                ports
                    .read_preference(&host, &req.headers, &user_id, &scope)
                    .await?
            } else {
                let change = parse_quick_change(body, &req.headers)?;
                ports
                    .save_preference(&host, &req.headers, &user_id, &scope, &change)
                    .await?
            };
            Ok(pin_front_preference(&reply)?.into_value())
        })
    }

    fn pos_image<'a>(
        &'a self,
        ctx: &'a FrontActorContext,
        image_id: &'a str,
    ) -> FrontFuture<'a, Response> {
        Box::pin(async move {
            // TS posProductImage -> application pos_product_image over a
            // per-request PosImageStorePort. No composition store binding
            // exists at da28 (only UnavailablePosImageStore + test fakes):
            // FrontPosImageStoreUnbound keeps every default fail-closed
            // (POS_IMAGE_STORE_UNAVAILABLE) until the Pg store lands; then
            // only pos_image_store() changes (see REPORT.md).
            use erpx_pos_server::public::commands::PosActor;
            use erpx_pos_server::public::images::{PosImageStorePort, pos_product_image};
            let mut store = FrontPosImageStoreUnbound;
            let actor = PosActor {
                user_id: erpx_platform_shared_server::public::UserId::new(
                    ctx.work.user_id.clone(),
                )?,
                holding_id: holding_id(ctx)?,
                company_id: CompanyId::new(ctx.brand.company_id.clone())?,
                branch_id: ctx
                    .work
                    .branch_id
                    .as_deref()
                    .map(erpx_platform_shared_server::public::RecordId::new)
                    .transpose()?,
                department_id: ctx
                    .work
                    .department_id
                    .as_deref()
                    .map(erpx_platform_shared_server::public::RecordId::new)
                    .transpose()?,
                assignment_id: erpx_platform_shared_server::public::AssignmentId::new(
                    ctx.work.assignment_id.clone(),
                )?,
                permissions: ctx.work.permissions.clone(),
                modules: ctx.work.modules.clone(),
                expires_at: ctx.work.expires_at,
            };
            let served = pos_product_image(
                &mut store,
                &actor,
                TimestampMillis::new(self.now()),
                image_id,
                false,
            )
            .await?;
            Ok(served_image_response(served))
        })
    }

    fn pms_workspace<'a>(
        &'a self,
        ctx: &'a FrontActorContext,
        query: &'a str,
    ) -> FrontFuture<'a, Value> {
        Box::pin(async move {
            use erpx_pms_server::public::pms_http::{
                PmsHttpBackend, PmsHttpWorkspaceRequest, parse_workspace_query,
            };
            let headers = backend_headers(&ctx.headers, ctx);
            let host = unique_host(&headers)?;
            let selection = parse_workspace_query(Some(query))?;
            let backend = self.pms_backend(ctx, &host)?;
            let reply = backend
                .workspace(PmsHttpWorkspaceRequest {
                    host: &host,
                    holding_slug: &ctx.brand.holding_slug,
                    headers: &headers,
                    selection,
                })
                .await?;
            Ok(reply.data)
        })
    }

    fn pms_command<'a>(
        &'a self,
        ctx: &'a FrontActorContext,
        body: &'a [u8],
        headers: &'a HeaderMap,
    ) -> FrontFuture<'a, Value> {
        Box::pin(async move {
            use erpx_pms_server::public::pms_http::{
                PmsHttpBackend, PmsHttpWorkspaceCommandRequest, parse_workspace_command,
            };
            use erpx_work_projection_server::public::front_app::front_operation_allowed;
            // route.ts empty-rest POST: commandKey first, then
            // canonicalGuestAccount(request.json()), operation allowlist,
            // then pmsCommand. Rust bare workspace_command currently claims
            // only reservation.create (PmsBackend::workspace_command).
            let key = command_key(headers)?;
            let value: Value = serde_json::from_slice(body).map_err(|_| invalid_json())?;
            let canonical = canonical_guest_account(&value)?;
            let bytes = serde_json::to_vec(&canonical)
                .map_err(|_| backend_unbound("pms command invalid"))?;
            let (operation, command) = parse_workspace_command(&bytes, Some(&key))?;
            if !front_operation_allowed(FrontAppKind::Pms, &operation) {
                return Err(front_command_forbidden());
            }
            if operation != "reservation.create" {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "PMS_WORKSPACE_COMMAND_UNAVAILABLE",
                    "The native Hotel workspace command is unavailable.",
                ));
            }
            let headers = backend_headers(headers, ctx);
            let host = unique_host(&headers)?;
            let backend = self.pms_backend(ctx, &host)?;
            let reply = backend
                .workspace_command(PmsHttpWorkspaceCommandRequest {
                    host: &host,
                    holding_slug: &ctx.brand.holding_slug,
                    headers: &headers,
                    operation: &operation,
                    idempotency_key: key,
                    command,
                })
                .await?;
            Ok(reply.data)
        })
    }

    fn pos_command<'a>(
        &'a self,
        ctx: &'a FrontActorContext,
        operation: &'a str,
        body: &'a [u8],
        headers: &'a HeaderMap,
    ) -> FrontFuture<'a, Value> {
        Box::pin(async move { self.pos_command_value(ctx, operation, body, headers).await })
    }

    fn pms_room_charge_reversal<'a>(
        &'a self,
        ctx: &'a FrontActorContext,
        operation: &'a str,
        body: &'a [u8],
        headers: &'a HeaderMap,
    ) -> FrontFuture<'a, Value> {
        Box::pin(async move {
            // route.ts room_charge_reversal/{approve,reject}_pms: same
            // posCommand(db, actor, operation, body, key) leg (TS also
            // required a transactional DB; PDA pools are Postgres).
            self.pos_command_value(ctx, operation, body, headers).await
        })
    }

    fn booking_changes<'a>(
        &'a self,
        ctx: &'a FrontActorContext,
        body: &'a [u8],
        headers: &'a HeaderMap,
    ) -> FrontFuture<'a, Value> {
        Box::pin(async move {
            use erpx_pms_server::public::pms_http::{
                PmsHttpBackend, PmsHttpStaffBookingChangeRequest,
                parse_staff_booking_change_command,
            };
            // route.ts booking-changes: eager commandKey, then
            // staffBookingChange parse + quote/confirm dispatch.
            let key = command_key(headers)?;
            let parsed = parse_staff_booking_change_command(body, Some(&key))?;
            let headers = backend_headers(headers, ctx);
            let host = unique_host(&headers)?;
            let backend = self.pms_backend(ctx, &host)?;
            let reply = backend
                .staff_booking_change(PmsHttpStaffBookingChangeRequest {
                    host: &host,
                    holding_slug: &ctx.brand.holding_slug,
                    headers: &headers,
                    action: &parsed.action,
                    reservation_id: parsed.reservation_id,
                    reason: parsed.reason,
                    override_flag: parsed.override_flag,
                    items: parsed.items,
                    proposal_token: parsed.proposal_token,
                    idempotency_key: parsed.idempotency_key,
                })
                .await?;
            Ok(reply.data)
        })
    }

    fn attachments<'a>(
        &'a self,
        req: &'a FrontRequest,
        ctx: &'a FrontActorContext,
        body: &'a [u8],
    ) -> FrontFuture<'a, FrontAttachmentReply> {
        Box::pin(async move {
            // application/front-attachments.ts frontPmsAttachmentRequest
            // over FilesBackend (AttachmentReadHttpBackend). The TS
            // setAllowed/linkSet/upload facts pre-checks (pms adapter SQL)
            // have no landed Rust facts port; the Files owner unit checks
            // stay authoritative and code drift is recorded (D17, REPORT).
            use erpx_files_server::public::attachment_http::{
                AttachmentCommandHttpWithdrawRequest, AttachmentContentHttpByLinkRequest,
                AttachmentCreateSetHttpRequest, AttachmentReadHttpBackend,
                AttachmentReadHttpListRequest, AttachmentReadHttpStatusRequest,
                AttachmentReserveFileHttpRequest, AttachmentUploadHttpRequest,
                PmsRecordBindHttpRequest,
            };
            use erpx_files_server::public::attachment_read::AttachmentListFilter;
            require_permission(ctx, "pms.read")?;
            let headers = backend_headers(&req.headers, ctx);
            let host = unique_host(&headers)?;
            let backend = self.files_backend(ctx)?;
            let kind = req.rest.first().map(String::as_str).unwrap_or_default();
            let method = req.method.as_str();
            let json = |data: Value| FrontAttachmentReply::Json(data, 200);
            let created = |data: Value| FrontAttachmentReply::Json(data, 201);
            if kind == "attachment-sets" && req.rest.len() == 1 && method == "GET" {
                let target_type = query_param(&req.query, "targetType")
                    .filter(|value| !value.is_empty())
                    .ok_or_else(validation_failed)?;
                let target_id = query_param(&req.query, "targetId")
                    .filter(|value| !value.is_empty())
                    .ok_or_else(validation_failed)?;
                let expected = match query_param(&req.query, "expectedTargetVersion") {
                    Some(raw) => Some(
                        raw.parse::<i64>()
                            .ok()
                            .filter(|value| *value > 0)
                            .ok_or_else(validation_failed)?,
                    ),
                    None => None,
                };
                let filter = AttachmentListFilter::new(
                    target_type,
                    target_id,
                    query_param(&req.query, "purposeKey"),
                    query_param(&req.query, "componentKind"),
                    expected,
                )?;
                let reply = backend
                    .list(AttachmentReadHttpListRequest {
                        host: &host,
                        holding_slug: &ctx.brand.holding_slug,
                        headers: &headers,
                        filter: &filter,
                        read_only: false,
                    })
                    .await?;
                return Ok(json(reply.data));
            }
            if kind == "attachment-sets" && req.rest.len() == 1 && method == "POST" {
                let value: Value =
                    serde_json::from_slice(body).map_err(|_| validation_failed())?;
                let object = value.as_object().ok_or_else(validation_failed)?;
                let target_type = object
                    .get("targetType")
                    .and_then(Value::as_str)
                    .filter(|text| {
                        matches!(
                            *text,
                            "pms_task" | "pms_guest" | "pms_reservation" | "pms_stay"
                                | "pms_lost_property"
                        )
                    })
                    .ok_or_else(validation_failed)?;
                let target_id = required_text(object, "targetId", 180)?;
                let component_kind = required_text(object, "componentKind", 0)?;
                let component_ref = optional_text(object, "componentRef", 180)?;
                let purpose_key = required_text(object, "purposeKey", 80)?;
                let command_key = attachment_key(&headers)?;
                let reply = backend
                    .create_set(AttachmentCreateSetHttpRequest {
                        host: &host,
                        holding_slug: &ctx.brand.holding_slug,
                        headers: &headers,
                        target_type,
                        target_id: &target_id,
                        component_kind: &component_kind,
                        component_ref: component_ref.as_deref(),
                        purpose_key: &purpose_key,
                        expected_target_version: positive_int(object, "expectedTargetVersion")?,
                        command_key: &command_key,
                    })
                    .await?;
                return Ok(created(reply.data));
            }
            if kind == "attachment-sets" && req.rest.len() == 3 && method == "POST" {
                let set_id = req.rest[1].clone();
                if req.rest[2] == "files" {
                    let value: Value =
                        serde_json::from_slice(body).map_err(|_| validation_failed())?;
                    let object = value.as_object().ok_or_else(validation_failed)?;
                    let bytes = positive_int(object, "bytes")?;
                    if bytes > 10 * 1024 * 1024 {
                        return Err(validation_failed());
                    }
                    let filename = required_text(object, "filename", 255)?;
                    let media_type = required_text(object, "mediaType", 100)?;
                    let caption = optional_text(object, "caption", 1000)?;
                    let supersedes_link_id = optional_text(object, "supersedesLinkId", 180)?;
                    let command_key = attachment_key(&headers)?;
                    let reply = backend
                        .reserve_file(AttachmentReserveFileHttpRequest {
                            host: &host,
                            holding_slug: &ctx.brand.holding_slug,
                            headers: &headers,
                            set_id: &set_id,
                            filename: &filename,
                            media_type: &media_type,
                            bytes,
                            caption: caption.as_deref(),
                            supersedes_link_id: supersedes_link_id.as_deref(),
                            command_key: &command_key,
                        })
                        .await?;
                    let mut data = reply.data;
                    let intent_opt = data.get("uploadIntentId").and_then(Value::as_str).map(str::to_owned);
                    if let (Some(object), Some(intent)) = (data.as_object_mut(), intent_opt) {
                        object.insert(
                            "uploadUrl".to_owned(),
                            Value::String(format!(
                                "/api/v1/front/{}/{}/{}/uploads/{}/content",
                                req.holding_slug,
                                req.company_slug,
                                req.app.as_str(),
                                encode_uri_component(&intent),
                            )),
                        );
                    }
                    return Ok(created(data));
                }
                if req.rest[2] == "bind" {
                    let value: Value =
                        serde_json::from_slice(body).map_err(|_| validation_failed())?;
                    let object = value.as_object().ok_or_else(validation_failed)?;
                    let command_key = attachment_key(&headers)?;
                let reply = backend
                        .bind_pms_record(PmsRecordBindHttpRequest {
                            shared: false,
                            host: &host,
                            headers: &headers,
                            set_id: &set_id,
                            command_key: &command_key,
                            expected_version: positive_int(object, "expectedTargetVersion")?,
                        })
                        .await
                        .map_err(|error| error.error)?;
                    return Ok(json(reply.data));
                }
            }
            if kind == "attachment-links" && req.rest.len() == 3 && method == "POST" && req.rest[2] == "withdraw" {
                let value: Value =
                    serde_json::from_slice(body).map_err(|_| validation_failed())?;
                let object = value.as_object().ok_or_else(validation_failed)?;
                let reason = object
                    .get("reason")
                    .and_then(Value::as_str)
                    .filter(|text| (3..=1000).contains(&utf16_len(text)))
                    .ok_or_else(validation_failed)?;
                let command_key = attachment_key(&headers)?;
                let reply = backend
                    .withdraw(AttachmentCommandHttpWithdrawRequest {
                        host: &host,
                        holding_slug: &ctx.brand.holding_slug,
                        headers: &headers,
                        link_id: &req.rest[1],
                        reason,
                        command_key: &command_key,
                    })
                    .await?;
                return Ok(json(reply.data));
            }
            if kind == "attachment-links" && req.rest.len() == 3 && method == "GET" {
                if req.rest[2] == "status" {
                    let reply = backend
                        .status(AttachmentReadHttpStatusRequest {
                            host: &host,
                            holding_slug: &ctx.brand.holding_slug,
                            headers: &headers,
                            link_id: &req.rest[1],
                        })
                        .await?;
                    return Ok(json(reply.data));
                }
                if req.rest[2] == "content" {
                    let variant = query_param(&req.query, "variant")
                        .unwrap_or_else(|| "original".to_owned());
                    if variant != "original" && variant != "preview" {
                        return Err(validation_failed());
                    }
                    let reply = backend
                        .content_by_link(AttachmentContentHttpByLinkRequest {
                            host: &host,
                            holding_slug: &ctx.brand.holding_slug,
                            headers: &headers,
                            link_id: &req.rest[1],
                            variant: &variant,
                            page: None,
                        })
                        .await?;
                    return Ok(FrontAttachmentReply::Content(content_response(reply)));
                }
            }
            if kind == "uploads" && req.rest.len() == 3 && req.rest[2] == "content" && method == "PUT" {
                // FilesBackend does not yet mount complete_generic_upload
                // (trait default fails closed); upload-fact pre-checks
                // (UPLOAD_NOT_FOUND / UPLOAD_TYPE) are owed with it (D19).
                let reply = backend
                    .complete_generic_upload(AttachmentUploadHttpRequest {
                        host: &host,
                        holding_slug: &ctx.brand.holding_slug,
                        headers: &headers,
                        upload_id: &req.rest[1],
                        content_type: first_header(&headers, "content-type"),
                        content_length: first_header(&headers, "content-length"),
                        bytes: body,
                    })
                    .await?;
                return Ok(json(reply.data));
            }
            Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Hotel file action not found.",
            ))
        })
    }
}

// ---------------------------------------------------------------------------
// POS command leg (shared by pos_command + pms_room_charge_reversal).
// TS route splits native-required operations (native Acid HTTP client) from
// the TS posCommand fallback; in PDA both converge on PosBackend (the native
// client target IS this PDA). cash.create keeps its dedicated cash-movement
// backend, exactly as the TS native arm special-cases it.
// ---------------------------------------------------------------------------

/// Placeholder store: every PosImageStorePort default fails closed. Replace
/// with the composition Pg store when that binding lands; pos_image then
/// serves bytes with no ingress change.
struct FrontPosImageStoreUnbound;
impl erpx_pos_server::public::images::PosImageStorePort for FrontPosImageStoreUnbound {}

fn served_image_response(
    served: erpx_pos_server::public::images::ServedPosImage,
) -> Response {
    let mut response = (StatusCode::OK, served.bytes).into_response();
    if let Ok(type_) = HeaderValue::from_str(&served.media_type) {
        response.headers_mut().insert(header::CONTENT_TYPE, type_);
    }
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

impl PgFrontIngressBackend {
    async fn pos_command_value(
        &self,
        ctx: &FrontActorContext,
        operation: &str,
        body: &[u8],
        headers: &HeaderMap,
    ) -> Result<Value, BusinessError> {
        use erpx_pos_server::public::cash_movement_http::{
            CashMovementHttpBackend, CashMovementHttpRequest,
        };
        use erpx_pos_server::public::commands::{PosCommand, PosOperation};
        use erpx_pos_server::public::commands_http::{
            PosCommandHttpBackend, PosCommandHttpRequest,
        };
        fn pos_invalid() -> BusinessError {
            BusinessError::invalid("POS_COMMAND_INVALID", "Review the POS command fields.")
        }
        if body.len() > 64 * 1024 {
            return Err(pos_invalid());
        }
        let key = command_key(headers)?;
        let headers = backend_headers(headers, ctx);
        let host = unique_host(&headers)?;
        let backend = self.pos_backend(ctx)?;
        if operation == "cash.create" {
            if body.len() > 8 * 1024 {
                return Err(pos_invalid());
            }
            let value: Value = serde_json::from_slice(body).map_err(|_| pos_invalid())?;
            let object = value.as_object().ok_or_else(pos_invalid)?;
            if object.len() != 4
                || !object.contains_key("id")
                || !object.contains_key("expectedVersion")
                || !object.contains_key("amountMinor")
                || !object.contains_key("reason")
            {
                return Err(pos_invalid());
            }
            let shift_id = object
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(pos_invalid)?;
            let expected_version = object
                .get("expectedVersion")
                .and_then(Value::as_i64)
                .ok_or_else(pos_invalid)?;
            let amount_minor = object
                .get("amountMinor")
                .and_then(Value::as_i64)
                .ok_or_else(pos_invalid)?;
            let reason = object
                .get("reason")
                .and_then(Value::as_str)
                .ok_or_else(pos_invalid)?;
            let response = backend
                .create(CashMovementHttpRequest {
                    host: &host,
                    holding_slug: &ctx.brand.holding_slug,
                    key: &key,
                    shift_id,
                    expected_version,
                    amount_minor,
                    reason,
                    headers: &headers,
                })
                .await?;
            if response
                .data
                .get("id")
                .and_then(Value::as_str)
                .is_none_or(|id| id.is_empty())
            {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "POS_CASH_SOURCE_INVALID",
                    "The POS cash receipt could not be read back.",
                ));
            }
            return Ok(response.data);
        }
        let kind = PosOperation::parse(operation).ok_or_else(pos_invalid)?;
        let value: Value = serde_json::from_slice(body).map_err(|_| pos_invalid())?;
        let command = PosCommand::parse(kind, CommandKey::new(key.clone())?, &value)?;
        let response = backend
            .execute(PosCommandHttpRequest {
                host: &host,
                holding_slug: &ctx.brand.holding_slug,
                key: &key,
                command: command.clone(),
                headers: &headers,
            })
            .await?;
        let result =
            erpx_pos_server::public::commands::parse_receipt_result(&response.data.to_string())?;
        if !result.acknowledges(&command) {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_SOURCE_INVALID",
                "The POS command acknowledgement could not be read back.",
            ));
        }
        Ok(response.data)
    }
}

// ---------------------------------------------------------------------------
// Pure helpers (unit-tested below; no IO).
// ---------------------------------------------------------------------------

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn required_text(
    object: &serde_json::Map<String, Value>,
    key: &str,
    max_utf16: usize,
) -> Result<String, BusinessError> {
    // max_utf16 == 0 means the caller validates the enum itself (componentKind).
    let text = object
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty() && (max_utf16 == 0 || utf16_len(text) <= max_utf16))
        .ok_or_else(validation_failed)?;
    Ok(text.to_owned())
}

fn optional_text(
    object: &serde_json::Map<String, Value>,
    key: &str,
    max_utf16: usize,
) -> Result<Option<String>, BusinessError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if utf16_len(text) <= max_utf16 => Ok(Some(text.clone())),
        _ => Err(validation_failed()),
    }
}

fn positive_int(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<i64, BusinessError> {
    object
        .get(key)
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .ok_or_else(validation_failed)
}

fn guest_command(value: &str) -> String {
    // guestAccountOperation(value): folio. -> guest_account. (canonical).
    let value = if let Some(rest) = value.strip_prefix("pms.folio.") {
        format!("pms.guest_account.{rest}")
    } else if let Some(rest) = value.strip_prefix("folio.") {
        format!("guest_account.{rest}")
    } else {
        value.to_owned()
    };
    value.replacen("stay.route_folio", "stay.route_guest_account", 1)
}

fn canonical_guest_account(value: &Value) -> Result<Value, BusinessError> {
    // Port of canonicalGuestAccount/convert (guest-account-compat.ts).
    fn convert(value: &Value) -> Result<Value, BusinessError> {
        match value {
            Value::Array(items) => Ok(Value::Array(
                items.iter().map(convert).collect::<Result<Vec<_>, _>>()?,
            )),
            Value::Object(map) => {
                let rename = |key: &str| -> String {
                    match key {
                        "folio" => "guestAccount",
                        "folios" => "guestAccounts",
                        "folioId" => "guestAccountId",
                        "toFolioId" => "toGuestAccountId",
                        "folioIds" => "guestAccountIds",
                        "folio_id" => "guest_account_id",
                        "folio_entry_id" => "guest_account_entry_id",
                        "folioEntryId" => "guestAccountEntryId",
                        _ => key,
                    }
                    .to_owned()
                };
                let mut out = serde_json::Map::new();
                for (key, item) in map {
                    let next = if matches!(key.as_str(), "operation" | "eventType") {
                        match item {
                            Value::String(text) => Value::String(guest_command(text)),
                            other => convert(other)?,
                        }
                    } else if matches!(key.as_str(), "kind" | "recordKind")
                        && item.as_str() == Some("folio")
                    {
                        Value::String("guest_account".to_owned())
                    } else if key == "section" && item.as_str() == Some("folios") {
                        Value::String("guest-accounts".to_owned())
                    } else {
                        convert(item)?
                    };
                    let name = rename(key);
                    if out.get(&name).is_some_and(|held| held != &next) {
                        return Err(BusinessError::invalid(
                            "GUEST_ACCOUNT_REFERENCE_CONFLICT",
                            "Conflicting guest account references.",
                        ));
                    }
                    out.insert(name, next);
                }
                Ok(Value::Object(out))
            }
            other => Ok(other.clone()),
        }
    }
    convert(value)
}

fn parse_quick_change(
    body: &[u8],
    headers: &HeaderMap,
) -> Result<FrontQuickAccessChange, BusinessError> {
    // route.ts quick-access lazy readers: boundedBody(8192) -> zod ->
    // commandKey. SyntaxError maps to INVALID_JSON; zod to VALIDATION_FAILED.
    if body.len() > 8192 {
        return Err(request_too_large());
    }
    let value: Value = serde_json::from_slice(body).map_err(|_| invalid_json())?;
    let object = value.as_object().ok_or_else(validation_failed)?;
    let pinned_raw = object.get("pinnedIds").ok_or_else(validation_failed)?;
    let pinned_ids = if pinned_raw.is_null() {
        None
    } else if let Some(items) = pinned_raw.as_array() {
        if items.len() > 6 {
            return Err(validation_failed());
        }
        let mut ids = Vec::with_capacity(items.len());
        for item in items {
            let text = item
                .as_str()
                .filter(|text| (1..=128).contains(&utf16_len(text)))
                .ok_or_else(validation_failed)?;
            ids.push(text.to_owned());
        }
        Some(ids)
    } else {
        return Err(validation_failed());
    };
    let expected_version = object
        .get("expectedVersion")
        .and_then(|value| value.as_i64().filter(|_| value.is_i64() || value.is_u64()))
        .filter(|version| *version >= 0)
        .ok_or_else(validation_failed)?;
    Ok(FrontQuickAccessChange {
        pinned_ids,
        expected_version,
        request_key: command_key(headers)?,
    })
}

fn parse_mentions(value: Option<&Value>) -> Result<Vec<erpx_collaboration_server::public::social::MentionInput>, BusinessError> {
    use erpx_collaboration_server::public::social::{MentionInput, MentionKind};
    let Some(Value::Array(items)) = value else {
        return match value {
            None | Some(Value::Null) => Ok(Vec::new()),
            _ => Err(validation_failed()),
        };
    };
    if items.len() > 20 {
        return Err(validation_failed());
    }
    let mut mentions = Vec::with_capacity(items.len());
    for item in items {
        let object = item.as_object().ok_or_else(validation_failed)?;
        let kind = MentionKind::parse(
            object
                .get("kind")
                .and_then(Value::as_str)
                .ok_or_else(validation_failed)?,
        )
        .map_err(|_| validation_failed())?;
        let target_id = object
            .get("targetId")
            .and_then(Value::as_str)
            .filter(|text| (1..=260).contains(&utf16_len(text)))
            .ok_or_else(validation_failed)?;
        mentions.push(MentionInput {
            kind,
            target_id: target_id.to_owned(),
        });
    }
    Ok(mentions)
}

fn receipt_value(receipt: &erpx_collaboration_server::public::social::Receipt) -> Result<Value, BusinessError> {
    serde_json::to_value(receipt).map_err(|_| backend_unbound("social receipt invalid"))
}

fn content_response(
    reply: erpx_files_server::public::attachment_http::AttachmentContentHttpReply,
) -> Response {
    // TS front-attachments content(): exact wire headers.
    let filename = if reply.inline && !reply.filename.starts_with("preview-") {
        format!("preview-{}", reply.filename)
    } else {
        reply.filename.clone()
    };
    let disposition = format!(
        "{}; filename*=UTF-8''{}",
        if reply.inline { "inline" } else { "attachment" },
        encode_uri_component(&filename),
    );
    let mut response = (StatusCode::OK, reply.body).into_response();
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&reply.media_type) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    if let Ok(value) = HeaderValue::from_str(&disposition) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("none"));
    if reply.inline {
        headers.insert(
            "content-security-policy",
            HeaderValue::from_static("sandbox; default-src 'none'"),
        );
    }
    response
}

fn content_body(content: &Value) -> String {
    // TS contentBody: text blocks joined with \n when any block is non-blank.
    let Some(blocks) = content.as_array() else {
        return String::new();
    };
    let texts: Vec<&str> = blocks
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect();
    if texts.iter().any(|text| !text.trim().is_empty()) {
        texts.join("\n")
    } else {
        String::new()
    }
}

fn parse_draft_save_change(
    value: &Value,
    ctx: &FrontActorContext,
) -> Result<erpx_collaboration_server::public::social::Change, BusinessError> {
    // postDraftSchema (domain/social-home.ts:48-60) + selectedAudience
    // (:85-97) + application savePostDraft derivations, bound-checked:
    // body string <=30000 UTF-16, content blocks <=100, sources <=5,
    // purpose enum default update, expectedVersion positive default 1.
    let object = value.as_object().ok_or_else(validation_failed)?;
    let draft_body = object
        .get("body")
        .and_then(Value::as_str)
        .filter(|text| utf16_len(text) <= 30000)
        .ok_or_else(validation_failed)?;
    let (body, content_json) = match object.get("content") {
        None | Some(Value::Null) => (draft_body.to_owned(), None),
        Some(content @ Value::Array(blocks)) => {
            if blocks.len() > 100 {
                return Err(validation_failed());
            }
            let joined = content_body(content);
            (
                if joined.trim().is_empty() {
                    draft_body.to_owned()
                } else {
                    joined
                },
                Some(content.to_string()),
            )
        }
        _ => return Err(validation_failed()),
    };
    let (audience_kind, audience_id, participants) = match object.get("audience") {
        Some(audience @ Value::Object(_)) => {
            let kind = audience
                .get("kind")
                .and_then(Value::as_str)
                .ok_or_else(validation_failed)?;
            let id_of = |key: &str| -> Result<Option<String>, BusinessError> {
                match audience.get(key) {
                    Some(Value::String(text)) if (1..=160).contains(&utf16_len(text)) => {
                        Ok(Some(text.clone()))
                    }
                    _ => Err(validation_failed()),
                }
            };
            match kind {
                "company" => (Some("company".to_owned()), None, Vec::new()),
                "branch" => (Some("branch".to_owned()), id_of("id")?, Vec::new()),
                "department" => {
                    let id = id_of("id")?;
                    if ctx.work.department_id.as_deref() != id.as_deref() {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "AUDIENCE_FORBIDDEN",
                            "Your current role cannot share with this branch.",
                        ));
                    }
                    (Some("department".to_owned()), id, Vec::new())
                }
                "participants" => {
                    let users: Vec<String> = serde_json::from_value(
                        audience.get("userIds").cloned().unwrap_or_default(),
                    )
                    .map_err(|_| validation_failed())?;
                    if users.is_empty()
                        || users.len() > 20
                        || users.iter().any(|user| !(1..=160).contains(&utf16_len(user)))
                    {
                        return Err(validation_failed());
                    }
                    (Some("participants".to_owned()), None, users)
                }
                "team" => (Some("team".to_owned()), id_of("id")?, Vec::new()),
                "project" => (Some("project".to_owned()), id_of("id")?, Vec::new()),
                _ => return Err(validation_failed()),
            }
        }
        Some(Value::Null) | None => match object.get("branchId") {
            None => (None, None, Vec::new()),
            Some(Value::Null) => (Some("company".to_owned()), None, Vec::new()),
            Some(Value::String(branch)) => {
                if let Some(department) = &ctx.work.department_id {
                    if ctx.work.branch_id.as_deref() != Some(branch.as_str()) {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "AUDIENCE_FORBIDDEN",
                            "Your current role cannot share with this branch.",
                        ));
                    }
                    (
                        Some("department".to_owned()),
                        Some(department.clone()),
                        Vec::new(),
                    )
                } else {
                    (Some("branch".to_owned()), Some(branch.clone()), Vec::new())
                }
            }
            _ => return Err(validation_failed()),
        },
        _ => return Err(validation_failed()),
    };
    let sources_json = match object.get("sources") {
        None | Some(Value::Null) => "[]".to_owned(),
        Some(sources @ Value::Array(items)) => {
            if items.len() > 5 {
                return Err(validation_failed());
            }
            for item in items {
                let source = item.as_object().ok_or_else(validation_failed)?;
                let kind = source
                    .get("kind")
                    .and_then(Value::as_str)
                    .ok_or_else(validation_failed)?;
                if !matches!(kind, "staff_task" | "staff_project" | "pms_record") {
                    return Err(validation_failed());
                }
                let id = source
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|text| (1..=160).contains(&utf16_len(text)))
                    .ok_or_else(validation_failed)?;
                let _ = id;
                if let Some(version) = source.get("version") {
                    if version.as_i64().is_none_or(|value| value <= 0) {
                        return Err(validation_failed());
                    }
                }
            }
            sources.to_string()
        }
        _ => return Err(validation_failed()),
    };
    let purpose = match object.get("purpose") {
        None | Some(Value::Null) => "update".to_owned(),
        Some(Value::String(text))
            if matches!(text.as_str(), "update" | "plan" | "blocker" | "handover" | "announcement") =>
        {
            text.clone()
        }
        _ => return Err(validation_failed()),
    };
    let expected_version = match object.get("expectedVersion") {
        None | Some(Value::Null) => 1,
        Some(raw) => raw
            .as_i64()
            .filter(|value| *value > 0)
            .ok_or_else(validation_failed)?,
    };
    Ok(erpx_collaboration_server::public::social::Change::SavePostDraft {
        id: None,
        body,
        audience_kind,
        audience_id,
        participants,
        sources_json,
        purpose,
        mentions: parse_mentions(object.get("mentions"))?,
        content_json,
        rich_content_json: object.get("richContent").map(|raw| raw.to_string()),
        expected_version,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers_with_key(key: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if !key.is_empty() {
            headers.insert("idempotency-key", HeaderValue::from_str(key).expect("key"));
        }
        headers
    }

    #[test]
    fn canonical_guest_account_converts_keys_and_operations() {
        let value = serde_json::json!({
            "operation": "stay.route_folio",
            "folioId": "ga-1",
            "kind": "folio",
            "section": "folios",
            "nested": [{"folio_entry_id": "e-1", "eventType": "folio.open"}],
        });
        let converted = canonical_guest_account(&value).expect("convert");
        assert_eq!(converted["operation"], "stay.route_guest_account");
        assert_eq!(converted["guestAccountId"], "ga-1");
        assert_eq!(converted["kind"], "guest_account");
        assert_eq!(converted["section"], "guest-accounts");
        assert_eq!(converted["nested"][0]["guest_account_entry_id"], "e-1");
        assert_eq!(converted["nested"][0]["eventType"], "guest_account.open");
    }

    #[test]
    fn canonical_guest_account_conflict_fails_closed() {
        let value = serde_json::json!({"folioId": "a", "guestAccountId": "b"});
        let error = canonical_guest_account(&value).expect_err("conflict");
        assert_eq!(error.code, "GUEST_ACCOUNT_REFERENCE_CONFLICT");
    }

    #[test]
    fn quick_change_bounds_and_key_order() {
        let headers = headers_with_key("key-0001");
        let change = parse_quick_change(
            br#"{"pinnedIds":["co-1"],"expectedVersion":2}"#,
            &headers,
        )
        .expect("change");
        assert_eq!(change.pinned_ids, Some(vec!["co-1".to_owned()]));
        assert_eq!(change.expected_version, 2);
        let too_many = parse_quick_change(
            br#"{"pinnedIds":["a","b","c","d","e","f","g"],"expectedVersion":0}"#,
            &headers,
        )
        .expect_err("too many");
        assert_eq!(too_many.code, "VALIDATION_FAILED");
        let too_large_body = format!(
            "{{\"pinnedIds\":null,\"expectedVersion\":0,\"pad\":\"{}\"}}",
            "x".repeat(8200)
        );
        let too_large = parse_quick_change(too_large_body.as_bytes(), &headers)
            .expect_err("too large");
        assert_eq!(too_large.code, "REQUEST_BODY_TOO_LARGE");
        // Missing key surfaces only after a valid body (route lazy order).
        let no_key = parse_quick_change(
            br#"{"pinnedIds":null,"expectedVersion":0}"#,
            &headers_with_key(""),
        )
        .expect_err("key required");
        assert_eq!(no_key.code, "IDEMPOTENCY_KEY_REQUIRED");
    }

    #[test]
    fn attachment_key_shape() {
        assert!(attachment_key(&headers_with_key("abcd1234")).is_ok());
        assert_eq!(
            attachment_key(&headers_with_key("short")).expect_err("shape").code,
            "COMMAND_KEY_REQUIRED"
        );
        assert_eq!(
            attachment_key(&headers_with_key("bad key!!")).expect_err("chars").code,
            "COMMAND_KEY_REQUIRED"
        );
    }

    #[test]
    fn backend_headers_bridge_workspace_slugs_without_mutating() {
        let mut headers = HeaderMap::new();
        headers.insert("x-erpx-branch-slug", HeaderValue::from_static("hq"));
        headers.insert("x-erpx-custom", HeaderValue::from_static("keep"));
        let ctx = FrontActorContext {
            brand: FrontBrand {
                holding_slug: "acme".into(),
                company_id: "co-1".into(),
                company_slug: "co".into(),
            },
            app: FrontAppKind::Pms,
            scope: FrontWorkspaceScope::Branch {
                holding_slug: "acme".into(),
                branch_slug: "hq".into(),
            },
            headers: headers.clone(),
            role_state: crate::front_ingress::FrontRoleState {
                access_user_id: "u-1".into(),
                access_session_id: "s-1".into(),
                access_expires_at: 1,
                access_company_id: "co-1".into(),
                options: Vec::new(),
                selection: None,
                selected_assignment_id: None,
                now: 0,
            },
            work: crate::front_ingress::FrontWorkContext {
                holding_id: "h-1".into(),
                holding_slug: "acme".into(),
                company_id: "co-1".into(),
                user_id: "u-1".into(),
                session_id: "s-1".into(),
                assignment_id: "a-1".into(),
                assignment_role: "staff".into(),
                assignment_version: 1,
                branch_id: Some("b-1".into()),
                department_id: None,
                expires_at: 9,
                modules: Vec::new(),
                beta: false,
                permissions: Vec::new(),
                person_user_ids: Vec::new(),
            },
        };
        let bridged = backend_headers(&headers, &ctx);
        assert_eq!(
            bridged.get("x-erpx-workspace-branch").expect("branch"),
            "hq"
        );
        assert_eq!(bridged.get("x-erpx-context-company").expect("company"), "co-1");
        assert!(headers.get("x-erpx-workspace-branch").is_none());
    }
}
