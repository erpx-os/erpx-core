//! Native customer-portal composition: verified portal session, Commercial
//! purchase scope/authority, Files shared preview, and one serializable
//! Holding unit around the Customer 360 portal use cases.
use crate::customer_portal_locks::lock_portal_enabled_sources;
use crate::customer_portal_mode::resolve_portal_mode;
use erpx_collaboration_server::public::customer_portal_notification::{
    PortalNotificationAction, PortalNotificationFacts, PortalNotificationSource,
    lock_customer_portal_notifications, notify_customer_portal_staff,
};
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::portal_purchase::{
    PortalPurchaseCheck, PortalPurchaseFence, begin_portal_purchase, finish_portal_purchase,
    inspect_portal_purchase_pre,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, current_package_catalogue,
};
use erpx_customer_360_server::public::customer_portal::{
    CustomerPortalEffects, CustomerPortalRepository, CustomerPortalSharedFiles,
    CustomerPortalItem, CustomerPortalProjection, CustomerSharedFile, PgCustomerPortal,
    PortalAction, PortalBinding, PortalCommandError, PortalCommandEvidence, PortalCommandFacts,
    PortalCommandInput, PortalCommandOutcome, PortalCommandPurpose, PortalCustomerActor,
    PortalEventIdentifiers, PortalFuture, PortalHolding, PortalPurchaseScope,
    customer_portal_command, customer_portal_projection,
};
use erpx_customer_360_server::public::customer_portal_http::{
    CustomerPortalHttpBackend, CustomerPortalHttpCommandFuture, CustomerPortalHttpCommandRequest,
    CustomerPortalHttpFuture, CustomerPortalHttpReadRequest,
};
use erpx_customer_360_server::public::customer_portal_quick_access::{
    PortalItemWire, PortalQuickAccessActor, PortalQuickAccessAuthority, PortalQuickAccessFuture,
    PortalQuickAccessPreferenceStore, PortalQuickAccessSaveInput, PortalQuickAccessSource,
    PortalQuickAccessVerified, PortalQuickAccessVerifyRequest, QUICK_ACCESS_SURFACE,
    QuickAccessHeaders, QuickAccessPreferenceWire,
};
use erpx_customer_360_server::public::customer_portal_quick_access_http::{
    holding_binding_id, portal_quick_access_header_map, portal_quick_access_headers,
};
use erpx_work_projection_server::public::quick_access_preferences::{
    SaveQuickAccessInput, read_quick_access, save_quick_access,
};
use erpx_customer_authority_server::public::portal_evidence::{
    PortalEvidenceWitness, prepare_portal_evidence_change, record_portal_evidence_change,
};
use erpx_customer_authority_server::public::portal_session::{
    PgPortalEnrollment, PortalCustomerProof, PortalCustomerRequest, PortalSessionEvidence,
    PortalSessionFuture, PortalSessionVerifier, resolve_portal_customer,
};
use erpx_files_server::public::files_wave1b::sql as files_read_sql;
use erpx_files_server::public::portal_support_evidence::{
    PortalSupportEvidence, PortalSupportEvidenceError, bind_portal_support_evidence,
    prepare_portal_support_evidence,
};
use erpx_identity_access_server::public::account_holding_bindings::ConfiguredHoldingRegistry;
use erpx_identity_access_server::public::portal_session::{
    PortalSessionProof, PortalSessionReadRequest, require_current_portal_session,
    verify_holding_portal_session, verify_portal_session,
};
use erpx_identity_access_server::public::AccountPolicy;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_workflow_server::public::customer_portal_events::{
    PortalAuditWitness, PortalEventAction, PortalEventFacts, PortalEventSource,
    lock_customer_portal_events, write_customer_portal_audit, write_customer_portal_outbox,
};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::Arc;

type TxError = PgTransactionError<BusinessError>;

#[derive(Debug)]
pub enum UnitError {
    Tx(TxError),
    Required(u8),
}
impl From<BusinessError> for UnitError {
    fn from(e: BusinessError) -> Self { Self::Tx(e.into()) }
}
impl From<TxError> for UnitError {
    fn from(e: TxError) -> Self { Self::Tx(e) }
}
impl From<PersistenceError> for UnitError {
    fn from(e: PersistenceError) -> Self { Self::Tx(e.into()) }
}
impl From<sqlx::Error> for UnitError {
    fn from(e: sqlx::Error) -> Self { Self::Tx(e.into()) }
}
impl UnitError {
    fn business(self) -> BusinessError {
        match self {
            Self::Tx(TxError::Business(e)) => e,
            _ => unavailable(),
        }
    }
    fn command(self) -> PortalCommandError {
        match self {
            Self::Required(required) => PortalCommandError::AttachmentRequired { required },
            Self::Tx(TxError::Business(e)) => PortalCommandError::Business(e),
            Self::Tx(TxError::Persistence(_)) => PortalCommandError::Business(unavailable()),
        }
    }
    fn unique_violation(&self) -> bool {
        matches!(self, Self::Tx(TxError::Persistence(p)) if p.sql_state() == Some("23505"))
    }
}
fn unavailable() -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "CUSTOMER_PORTAL_UNAVAILABLE", "The customer portal service is unavailable.")
}
fn session_required() -> BusinessError {
    BusinessError::new(FailureKind::Unauthenticated, "CUSTOMER_PORTAL_SESSION_REQUIRED", "Sign in to the customer portal.")
}
fn session_changed() -> BusinessError {
    BusinessError::new(FailureKind::Unauthenticated, "SESSION_REVOKED", "The verified customer sign-in changed.")
}
fn release_denied() -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "FEATURE_COMING_SOON", "Customer access is not released for this Company.")
}
fn mode() -> Result<PackageEnforcementMode, BusinessError> {
    resolve_portal_mode(
        std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT").ok().as_deref(),
        || Ok(std::env::var("ERPX_ENVIRONMENT").unwrap_or_default()),
    )
}
fn production() -> bool {
    std::env::var("NODE_ENV").map(|v| v == "production").unwrap_or(false)
}
async fn release_allowed(c: &mut PgConnection, company: &str, prod: bool) -> Result<bool, UnitError> {
    if !prod { return Ok(true); }
    Ok(sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM engineering_verification_contexts e \
         WHERE e.company_id=$1 AND e.enabled \
         AND e.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    ).bind(company).fetch_one(&mut *c).await?)
}
fn cookie_token(headers: &HeaderMap) -> Result<String, BusinessError> {
    let mut tokens = headers
        .get_all("cookie")
        .iter()
        .filter_map(|header| header.to_str().ok())
        .flat_map(|cookie| cookie.split(';'))
        .filter_map(|part| part.trim().split_once('='))
        .filter_map(|(name, value)| (name == "__Host-erpx-product").then_some(value));
    let token = tokens
        .next()
        .filter(|token| !token.is_empty())
        .ok_or_else(session_required)?;
    if tokens.next().is_some() {
        return Err(session_required());
    }
    Ok(token.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PortalAudience {
    Holding(String),
    Product(String),
}
impl PortalAudience {
    fn stored(&self) -> &str {
        match self {
            Self::Holding(audience) | Self::Product(audience) => audience,
        }
    }
    fn request<'a>(&'a self, host: &'a str) -> Option<&'a str> {
        match self {
            Self::Holding(_) => Some(host),
            Self::Product(audience) => Some(audience.as_str()),
        }
    }
}
fn portal_audience(
    policy: &AccountPolicy,
    holding_id: &str,
    products: &[(String, String)],
    host: &str,
) -> Option<PortalAudience> {
    if let Some((_, audience)) = products.iter().find(|(product_host, _)| product_host == host) {
        return Some(PortalAudience::Product(audience.clone()));
    }
    let holding = policy.holdings.iter().find(|holding| holding.host == host)?;
    let mut parts = holding.audience.splitn(4, ':');
    if parts.next() == Some("holding")
        && parts.next() == Some(policy.environment.as_str())
        && parts.next() == Some(holding_id)
        && parts.next() == Some(host)
    {
        return Some(PortalAudience::Holding(holding.audience.clone()));
    }
    None
}

#[derive(Clone)]
struct VerifiedCustomer {
    actor: PortalCustomerActor,
    session: PortalSessionProof,
    token: String,
    host: String,
    headers: HeaderMap,
    audience: PortalAudience,
}

struct HoldingSession<'c> {
    headers: &'c HeaderMap,
    policy: &'c AccountPolicy,
    holdings: &'c ConfiguredHoldingRegistry,
    holding_id: &'c HoldingId,
}

struct SessionVerifier<'c> {
    connection: &'c mut PgConnection,
    proof: Option<PortalSessionProof>,
    holding: Option<HoldingSession<'c>>,
}
impl PortalSessionVerifier for SessionVerifier<'_> {
    type Error = TxError;
    fn verify_session<'a>(
        &'a mut self,
        request: &'a PortalCustomerRequest<'_>,
        now: i64,
    ) -> PortalSessionFuture<'a, Option<PortalSessionEvidence>, Self::Error> {
        Box::pin(async move {
            let read = PortalSessionReadRequest {
                token: request.token,
                audience: request.audience,
                environment: request.environment,
            };
            let holding = self.holding.as_ref().map(|check| {
                (check.headers, check.policy, check.holdings, check.holding_id)
            });
            let proof = match holding {
                Some((headers, policy, holdings, holding_id)) => {
                    verify_holding_portal_session(
                        &mut *self.connection,
                        &read,
                        headers,
                        policy,
                        holdings,
                        holding_id,
                        now,
                    )
                    .await?
                }
                None => verify_portal_session(&mut *self.connection, &read, now).await?,
            };
            if let Some(proof) = &proof { self.proof = Some(proof.clone()); }
            Ok(proof.map(|p| PortalSessionEvidence {
                session_id: p.session_id, user_id: p.user_id, email: p.email,
                email_verified: p.email_verified, authenticated_at: p.authenticated_at,
                expires_at: p.expires_at,
            }))
        })
    }
}

struct ProveCustomer<'a> {
    control: &'a DatabasePool,
    holding: &'a DatabasePool,
    audience: &'a PortalAudience,
    host: &'a str,
    headers: &'a HeaderMap,
    policy: &'a AccountPolicy,
    holdings: Option<&'a ConfiguredHoldingRegistry>,
    token: &'a str,
    environment: &'a str,
    holding_id: &'a HoldingId,
    holding_slug: &'a str,
    now: i64,
}

async fn prove_customer(
    input: ProveCustomer<'_>,
) -> Result<(PortalCustomerProof, PortalSessionProof, String), UnitError> {
    let ProveCustomer { control, holding, audience, host, headers, policy, holdings, token, environment, holding_id, holding_slug, now } = input;
    let mut control_tx = control.raw().begin().await.map_err(|_| UnitError::from(unavailable()))?;
    let mut holding_tx = holding.raw().begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE").await.map_err(|_| UnitError::from(unavailable()))?;
    let request = PortalCustomerRequest {
        token,
        audience: audience.request(host),
        environment,
        holding_id: holding_id.as_str(),
        holding_slug,
    };
    let check = match audience {
        PortalAudience::Holding(_) => Some(HoldingSession {
            headers,
            policy,
            holdings: holdings.ok_or_else(|| UnitError::from(session_required()))?,
            holding_id,
        }),
        PortalAudience::Product(_) => None,
    };
    let mut verifier = SessionVerifier { connection: &mut *control_tx, proof: None, holding: check };
    let mut enrollment = PgPortalEnrollment::new(&mut *holding_tx);
    let proof = resolve_portal_customer(&mut verifier, &mut enrollment, &request, now).await?;
    let session = verifier.proof.clone().ok_or_else(|| UnitError::from(session_required()))?;
    if session.expires_at <= now || proof.holding_id.as_deref() != Some(holding_id.as_str()) {
        return Err(session_required().into());
    }
    let name = sqlx::query_scalar::<_, String>(
        "SELECT display_name FROM holding_bindings WHERE holding_id=$1 AND slug=$2 AND status='active'",
    ).bind(holding_id.as_str()).bind(holding_slug).fetch_optional(&mut *control_tx).await?
        .unwrap_or_else(|| holding_slug.to_owned());
    holding_tx.commit().await.map_err(|_| UnitError::from(unavailable()))?;
    control_tx.commit().await.map_err(|_| UnitError::from(unavailable()))?;
    Ok((proof, session, name))
}

struct Reprove<'a> {
    control: &'a DatabasePool,
    policy: &'a AccountPolicy,
    holdings: Option<&'a ConfiguredHoldingRegistry>,
    holding_id: &'a HoldingId,
    token: &'a str,
    host: &'a str,
    headers: &'a HeaderMap,
    audience: &'a PortalAudience,
    environment: &'a str,
    session: &'a PortalSessionProof,
    now: i64,
}

async fn reprove(input: Reprove<'_>) -> Result<(), UnitError> {
    let Reprove { control, policy, holdings, holding_id, token, host, headers, audience, environment, session, now } = input;
    fn changed(e: TxError) -> UnitError {
        match e {
            TxError::Business(_) => UnitError::from(session_changed()),
            TxError::Persistence(_) => UnitError::from(unavailable()),
        }
    }
    let mut tx = control.raw().begin().await.map_err(|_| UnitError::from(unavailable()))?;
    match audience {
        PortalAudience::Product(product) => {
            let read = PortalSessionReadRequest { token, audience: Some(product.as_str()), environment };
            require_current_portal_session(&mut *tx, &read, session, now).await.map_err(changed)?;
        }
        PortalAudience::Holding(_) => {
            let holdings = holdings.ok_or_else(|| UnitError::from(session_required()))?;
            let read = PortalSessionReadRequest { token, audience: Some(host), environment };
            let current = verify_holding_portal_session(
                &mut *tx, &read, headers, policy, holdings, holding_id, now,
            )
            .await
            .map_err(changed)?;
            let current = current.filter(|current| {
                current.session_id == session.session_id
                    && current.user_id == session.user_id
                    && current.email.eq_ignore_ascii_case(&session.email)
                    && current.email_verified
                    && current.expires_at > now
            });
            if current.is_none() {
                return Err(session_changed().into());
            }
        }
    }
    tx.commit().await.map_err(|_| UnitError::from(unavailable()))?;
    Ok(())
}

fn json_str(value: &str) -> String { serde_json::to_string(value).unwrap_or_default() }

fn request_hash(actor: &PortalCustomerActor, input: &PortalCommandInput) -> String {
    // TS order: {actor,email,input{bindingId,expectedBindingVersion,action,note,attachmentSetIds}}
    let attachments = serde_json::to_string(&input.attachment_set_ids).unwrap_or_else(|_| "[]".into());
    let text = format!(
        "{{\"actor\":{},\"email\":{},\"input\":{{\"bindingId\":{},\"expectedBindingVersion\":{},\"action\":{},\"note\":{},\"attachmentSetIds\":{}}}}}",
        json_str(&actor.user_id), json_str(&actor.email), json_str(&input.binding_id),
        input.expected_binding_version, json_str(input.action.as_str()), json_str(&input.note), attachments,
    );
    hex::encode(Sha256::digest(text.as_bytes()))
}

struct AuthStash {
    company: CompanyId,
    binding: PortalBinding,
    actor: PortalCustomerActor,
    purpose: CapabilityPurpose,
    key: String,
}
struct EvidenceStash {
    prepared: PortalSupportEvidence,
    witness: PortalEvidenceWitness,
}
pub struct Unit<'a, C: Clock + Send + Sync> {
    connection: &'a mut PgConnection,
    clock: Arc<C>,
    catalogue: CommercialCatalogue,
    mode: PackageEnforcementMode,
    prod: bool,
    fence: Option<PortalPurchaseFence>,
    holding_id: String,
    auth: Option<AuthStash>,
    evidence: Option<EvidenceStash>,
    audit: Option<PortalAuditWitness>,
}
impl<'a, C: Clock + Send + Sync> Unit<'a, C> {
    fn new(connection: &'a mut PgConnection, clock: Arc<C>, catalogue: CommercialCatalogue, mode: PackageEnforcementMode, prod: bool, fence: Option<PortalPurchaseFence>, holding_id: String) -> Self {
        Self { connection, clock, catalogue, mode, prod, fence, holding_id, auth: None, evidence: None, audit: None }
    }
    async fn finish_authorize(&mut self) -> Result<(), UnitError> {
        let Some(auth) = self.auth.take() else { return Ok(()) };
        let now = self.clock.now().get();
        PgCustomerPortal::new(&mut *self.connection).revalidate_source(&auth.actor, &auth.binding, now).await?;
        if !release_allowed(&mut *self.connection, auth.company.as_str(), self.prod).await? {
            return Err(release_denied().into());
        }
        finish_portal_purchase(self.connection, PortalPurchaseCheck { fence: self.fence.as_ref(), company: &auth.company, catalogue: &self.catalogue, capability: "sales.portal", purpose: auth.purpose, mode: self.mode }, &auth.key).await?;
        Ok(())
    }
    async fn purchase_allowed_history(&mut self, company: &CompanyId, now: i64) -> Result<bool, UnitError> {
        if self.mode == PackageEnforcementMode::Disabled { return Ok(true); }
        if !release_allowed(&mut *self.connection, company.as_str(), self.prod).await? { return Ok(false); }
        if self.mode == PackageEnforcementMode::Shadow { return Ok(true); }
        Ok(PgCapabilityDecisionReader::new(company.clone(), &mut *self.connection, &self.catalogue)
            .access("sales.portal", self.mode, TimestampMillis::new(now)).await?.history)
    }
}

struct PurchaseScope<'a> {
    actor: &'a PortalCustomerActor,
    mode: PackageEnforcementMode,
    prod: bool,
    fence: Option<&'a PortalPurchaseFence>,
    clock: &'a (dyn Clock + Sync),
    catalogue: &'a CommercialCatalogue,
    now: i64,
}

async fn purchase_scope(
    c: &mut PgConnection, input: PurchaseScope<'_>,
) -> Result<PortalPurchaseScope, UnitError> {
    let PurchaseScope { actor, mode, prod, fence, clock, catalogue, now } = input;
    if mode == PackageEnforcementMode::Disabled { return Ok(PortalPurchaseScope::disabled()); }
    let rows = sqlx::query_scalar::<_, String>(
        "SELECT DISTINCT b.company_id FROM customer_access_bindings b \
         JOIN customer_access_identities i ON i.binding_id=b.id AND i.user_id=$1 AND lower(i.email)=$2 \
         WHERE lower(b.email)=$2 AND b.status='approved' AND b.expires_at>$3",
    ).bind(&actor.user_id).bind(&actor.email).bind(now).fetch_all(&mut *c).await?;
    let mut companies = Vec::new();
    for raw in rows {
        let Ok(company) = CompanyId::new(raw.clone()) else { continue };
        if !release_allowed(c, &raw, prod).await? { continue; }
        if mode == PackageEnforcementMode::Enforced {
            let decision = inspect_portal_purchase_pre(c, PortalPurchaseCheck { fence, company: &company, catalogue, capability: "sales.portal", purpose: CapabilityPurpose::History, mode }, clock).await?;
            if !decision.is_some_and(|d| d.decision.allowed) { continue; }
        }
        companies.push(raw);
    }
    Ok(PortalPurchaseScope::enforced(companies)?)
}

type BindingSnapshot = (String, String, String, String, String, i64, i64, i64, String);
async fn binding_current(c: &mut PgConnection, b: &PortalBinding, now: i64) -> Result<bool, TxError> {
    let row: Option<BindingSnapshot> = sqlx::query_as(
        "SELECT b.company_id,b.order_id,b.customer_id,b.email,b.status,b.expires_at,b.version,o.version,o.state \
         FROM customer_access_bindings b JOIN commerce_orders o ON o.id=b.order_id AND o.company_id=b.company_id \
         WHERE b.id=$1",
    ).bind(&b.binding_id).fetch_optional(&mut *c).await?;
    Ok(row.is_some_and(|r| r.0 == b.company_id && r.1 == b.order_id && r.2 == b.customer_id && r.3 == b.email
        && r.4 == "approved" && r.5 > now && r.6 == b.binding_version && r.7 == b.order_version && r.8 == b.state))
}
struct NotifySource { facts: PortalNotificationFacts, binding: PortalBinding }
impl PortalNotificationSource for NotifySource {
    fn facts(&self) -> &PortalNotificationFacts { &self.facts }
    fn require_current(&self, c: &mut PgConnection) -> impl Future<Output = Result<(), TxError>> + Send {
        let binding = self.binding.clone();
        let now = self.facts.command_now;
        async move {
            if !binding_current(c, &binding, now).await? {
                return Err(BusinessError::new(FailureKind::Conflict, "PORTAL_NOTIFICATION_SOURCE_CHANGED", "The original Portal notification source changed.").into());
            }
            Ok(())
        }
    }
    fn recipients(&self, c: &mut PgConnection) -> impl Future<Output = Result<Vec<String>, TxError>> + Send {
        let facts = self.facts.clone();
        async move {
            Ok(sqlx::query_scalar::<_, String>(
                "SELECT DISTINCT a.user_id FROM assignments a \
                 JOIN commerce_orders o ON o.id=$2 AND o.company_id=a.company_id \
                 WHERE a.company_id=$1 AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
                 AND iam_role_allows(a.role,a.company_id,'commerce.read') \
                 AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=$3) \
                   OR (a.scope_kind='department' AND a.scope_node_id=$4))",
            ).bind(&facts.company_id).bind(&facts.order_id).bind(&facts.branch_id).bind(&facts.department_id)
             .fetch_all(&mut *c).await?)
        }
    }
}
struct EventSource { facts: PortalEventFacts, binding: PortalBinding }
impl PortalEventSource for EventSource {
    fn facts(&self) -> &PortalEventFacts { &self.facts }
    fn require_current(&self, c: &mut PgConnection) -> impl Future<Output = Result<(), TxError>> + Send {
        let binding = self.binding.clone();
        let now = self.facts.command_now;
        async move {
            if !binding_current(c, &binding, now).await? {
                return Err(BusinessError::new(FailureKind::Conflict, "PORTAL_EVENTS_SOURCE_CHANGED", "The original Portal event source changed.").into());
            }
            Ok(())
        }
    }
}
fn event_facts(command: &PortalCommandFacts) -> PortalEventFacts {
    PortalEventFacts {
        command_key: command.key.clone(), action_id: command.id.clone(),
        actor_id: command.actor.user_id.clone(), actor_email: command.actor.email.clone(),
        binding_id: command.binding.binding_id.clone(), customer_id: command.binding.customer_id.clone(),
        order_id: command.binding.order_id.clone(), order_version: command.binding.order_version,
        action: match command.input.action { PortalAction::RequestSupport => PortalEventAction::RequestSupport, PortalAction::AcknowledgeDelivery => PortalEventAction::AcknowledgeDelivery, PortalAction::RequestCancellation => PortalEventAction::RequestCancellation },
        note: command.input.note.clone(), command_now: command.now,
    }
}

fn evidence_error(e: PgTransactionError<PortalSupportEvidenceError>) -> UnitError {
    match e {
        PgTransactionError::Business(PortalSupportEvidenceError::RequiredCount { required }) => UnitError::Required(required),
        PgTransactionError::Business(PortalSupportEvidenceError::Business(e)) => e.into(),
        PgTransactionError::Persistence(p) => p.into(),
    }
}

impl<C: Clock + Send + Sync> CustomerPortalRepository for Unit<'_, C> {
    type Error = UnitError;
    fn projection<'a>(&'a mut self, actor: &'a PortalCustomerActor, scope: &'a PortalPurchaseScope, now: i64, read_id: &'a str) -> PortalFuture<'a, Vec<CustomerPortalItem>, Self::Error> {
        Box::pin(async move { Ok(PgCustomerPortal::new(&mut *self.connection).projection(actor, scope, now, read_id).await?) })
    }
    fn replay<'a>(&'a mut self, key: &'a str) -> PortalFuture<'a, Option<erpx_customer_360_server::public::customer_portal::PortalActionRow>, Self::Error> {
        Box::pin(async move { Ok(PgCustomerPortal::new(&mut *self.connection).replay(key).await?) })
    }
    fn binding<'a>(&'a mut self, binding_id: &'a str, email: &'a str) -> PortalFuture<'a, Option<PortalBinding>, Self::Error> {
        Box::pin(async move { Ok(PgCustomerPortal::new(&mut *self.connection).binding(binding_id, email).await?) })
    }
    fn identity<'a>(&'a mut self, binding_id: &'a str, actor: &'a PortalCustomerActor) -> PortalFuture<'a, bool, Self::Error> {
        Box::pin(async move { Ok(PgCustomerPortal::new(&mut *self.connection).identity(binding_id, actor).await?) })
    }
    fn existing<'a>(&'a mut self, binding_id: &'a str, action: PortalAction) -> PortalFuture<'a, Option<erpx_customer_360_server::public::customer_portal::PortalActionRow>, Self::Error> {
        Box::pin(async move { Ok(PgCustomerPortal::new(&mut *self.connection).existing(binding_id, action).await?) })
    }
    fn record<'a>(&'a mut self, command: &'a PortalCommandFacts) -> PortalFuture<'a, (), Self::Error> {
        Box::pin(async move {
            PgCustomerPortal::new(&mut *self.connection).record(command).await?;
            if let Some(stash) = self.evidence.take() {
                bind_portal_support_evidence(&mut *self.connection, &stash.prepared, &command.actor.user_id, &command.key, &command.id).await.map_err(evidence_error)?;
                record_portal_evidence_change(&mut *self.connection, &stash.witness, &command.id, &command.key, command.now).await?;
            }
            Ok(())
        })
    }
}

impl<C: Clock + Send + Sync> CustomerPortalSharedFiles for Unit<'_, C> {
    type Error = UnitError;
    fn shared_files<'a>(&'a mut self, actor: &'a PortalCustomerActor, binding_ids: &'a [String], now: i64) -> PortalFuture<'a, BTreeMap<String, Vec<CustomerSharedFile>>, Self::Error> {
        Box::pin(async move {
            let mut result: BTreeMap<String, Vec<CustomerSharedFile>> = BTreeMap::new();
            if binding_ids.is_empty() { return Ok(result); }
            let sql = files_read_sql("RD_FILES_PORTAL_SHARED_FILE_ROWS").ok_or_else(|| UnitError::from(unavailable()))?;
            let ids_json = serde_json::to_string(binding_ids).map_err(|_| UnitError::from(unavailable()))?;
            let rows = sqlx::query(sql).bind(&actor.user_id).bind(&actor.email).bind(&ids_json).bind(&actor.email).bind(now)
                .fetch_all(&mut *self.connection).await?;
            let mut allowed: BTreeMap<String, bool> = BTreeMap::new();
            for row in rows {
                let company_raw: String = row.try_get("company_id")?;
                let allowed_flag = match allowed.get(&company_raw) {
                    Some(v) => *v,
                    None => {
                        let v = match CompanyId::new(company_raw.clone()) {
                            Ok(company) => self.purchase_allowed_history(&company, now).await?,
                            Err(_) => false,
                        };
                        allowed.insert(company_raw, v);
                        v
                    }
                };
                if !allowed_flag { continue; }
                let binding_id: String = row.try_get("binding_id")?;
                result.entry(binding_id).or_default().push(CustomerSharedFile {
                    link_id: row.try_get("link_id")?, label: row.try_get("label")?, preview_available: true,
                });
            }
            Ok(result)
        })
    }
}

impl<C: Clock + Send + Sync> CustomerPortalEffects for Unit<'_, C> {
    type Error = UnitError;
    fn authorize<'a>(&'a mut self, actor: &'a PortalCustomerActor, binding: &'a PortalBinding, purpose: PortalCommandPurpose) -> PortalFuture<'a, (), Self::Error> {
        Box::pin(async move {
            if self.mode == PackageEnforcementMode::Disabled { return Ok(()); }
            let company = CompanyId::new(binding.company_id.clone())?;
            if !release_allowed(&mut *self.connection, company.as_str(), self.prod).await? {
                return Err(release_denied().into());
            }
            let capability_purpose = match purpose {
                PortalCommandPurpose::SettleExisting => CapabilityPurpose::SettleExisting,
                PortalCommandPurpose::History => CapabilityPurpose::History,
            };
            let decision = inspect_portal_purchase_pre(&mut *self.connection, PortalPurchaseCheck { fence: self.fence.as_ref(), company: &company, catalogue: &self.catalogue, capability: "sales.portal", purpose: capability_purpose, mode: self.mode }, &*self.clock).await?;
            if let Some(d) = &decision { d.require_allowed()?; }
            let key = format!("customer-portal-purchase:{}", uuid::Uuid::new_v4());
            begin_portal_purchase(&mut *self.connection, PortalPurchaseCheck { fence: self.fence.as_ref(), company: &company, catalogue: &self.catalogue, capability: "sales.portal", purpose: capability_purpose, mode: self.mode }, &key).await?;
            self.auth = Some(AuthStash { company, binding: binding.clone(), actor: actor.clone(), purpose: capability_purpose, key });
            Ok(())
        })
    }
    fn evidence<'a>(&'a mut self, command: &'a PortalCommandFacts) -> PortalFuture<'a, Option<PortalCommandEvidence>, Self::Error> {
        Box::pin(async move {
            if command.input.attachment_set_ids.is_empty() { return Ok(None); }
            let proof = PortalCustomerProof {
                user_id: command.actor.user_id.clone(), email: command.actor.email.clone(),
                holding_id: Some(self.holding_id.clone()),
            };
            let witness = prepare_portal_evidence_change(&mut *self.connection, &proof, &command.binding.binding_id, command.binding.binding_version, command.now).await?;
            let company = CompanyId::new(command.binding.company_id.clone())?;
            let prepared = prepare_portal_support_evidence(&mut *self.connection, &company, &command.binding.binding_id, command.binding.binding_version, &command.input.attachment_set_ids, command.now).await.map_err(evidence_error)?;
            let manifest: Vec<serde_json::Value> = prepared.manifest().iter()
                .map(serde_json::to_value).collect::<Result<_, _>>().map_err(|_| UnitError::from(unavailable()))?;
            self.evidence = Some(EvidenceStash { prepared, witness });
            Ok(Some(PortalCommandEvidence { manifest }))
        })
    }
    fn notify<'a>(&'a mut self, command: &'a PortalCommandFacts, _message: &'a str) -> PortalFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let row: Option<(Option<String>, Option<String>)> = sqlx::query_as(
                "SELECT branch_id,department_id FROM commerce_orders WHERE id=$1 AND company_id=$2",
            ).bind(&command.binding.order_id).bind(&command.binding.company_id).fetch_optional(&mut *self.connection).await?;
            let (branch_id, department_id) = row.unwrap_or((None, None));
            let source = NotifySource {
                facts: PortalNotificationFacts {
                    action_id: command.id.clone(), company_id: command.binding.company_id.clone(),
                    order_id: command.binding.order_id.clone(), order_version: command.binding.order_version,
                    branch_id, department_id,
                    action: match command.input.action { PortalAction::RequestSupport => PortalNotificationAction::RequestSupport, PortalAction::AcknowledgeDelivery => PortalNotificationAction::AcknowledgeDelivery, PortalAction::RequestCancellation => PortalNotificationAction::RequestCancellation },
                    command_now: command.now,
                },
                binding: command.binding.clone(),
            };
            notify_customer_portal_staff(&mut *self.connection, &source).await?;
            Ok(())
        })
    }
    fn audit<'a>(&'a mut self, command: &'a PortalCommandFacts, event_id: &'a str) -> PortalFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let source = EventSource { facts: event_facts(command), binding: command.binding.clone() };
            self.audit = Some(write_customer_portal_audit(&mut *self.connection, &source, event_id).await?);
            Ok(())
        })
    }
    fn outbox<'a>(&'a mut self, command: &'a PortalCommandFacts, event_id: &'a str, manifest: &'a [serde_json::Value]) -> PortalFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let witness = self.audit.as_ref().ok_or_else(|| UnitError::from(BusinessError::new(FailureKind::Conflict, "PORTAL_EVENTS_SOURCE_CHANGED", "The original Portal event source changed.")))?;
            let source = EventSource { facts: event_facts(command), binding: command.binding.clone() };
            write_customer_portal_outbox(&mut *self.connection, &source, witness, event_id, manifest).await?;
            Ok(())
        })
    }
}

impl<C: Clock + Send + Sync> PortalEventIdentifiers for Unit<'_, C> {
    type Error = UnitError;
    fn next_event_id(&mut self) -> Result<String, Self::Error> { Ok(uuid::Uuid::new_v4().to_string()) }
}

pub struct CustomerPortalBackend<C: Clock + Send + Sync + 'static> {
    control: DatabasePool,
    holding: DatabasePool,
    policy: Arc<AccountPolicy>,
    holdings: Option<Arc<ConfiguredHoldingRegistry>>,
    clock: Arc<C>,
    holding_id: HoldingId,
    holding_slug: String,
    products: Vec<(String, String)>,
}
impl<C: Clock + Send + Sync + 'static> CustomerPortalBackend<C> {
    pub fn new(control: DatabasePool, holding: DatabasePool, policy: Arc<AccountPolicy>, clock: Arc<C>, holding_id: HoldingId, holding_slug: String) -> Self {
        Self::build(control, holding, policy, None, clock, holding_id, holding_slug)
    }
    pub fn new_with_holdings(control: DatabasePool, holding: DatabasePool, policy: Arc<AccountPolicy>, holdings: Arc<ConfiguredHoldingRegistry>, clock: Arc<C>, holding_id: HoldingId, holding_slug: String) -> Self {
        Self::build(control, holding, policy, Some(holdings), clock, holding_id, holding_slug)
    }
    fn build(control: DatabasePool, holding: DatabasePool, policy: Arc<AccountPolicy>, holdings: Option<Arc<ConfiguredHoldingRegistry>>, clock: Arc<C>, holding_id: HoldingId, holding_slug: String) -> Self {
        let products = policy.products.iter()
            .filter(|p| p.holding_id == holding_id)
            .map(|p| (p.host.clone(), p.audience.clone())).collect();
        Self { control, holding, policy, holdings, clock, holding_id, holding_slug, products }
    }
    fn audience(&self, host: &str) -> Option<PortalAudience> {
        portal_audience(&self.policy, self.holding_id.as_str(), &self.products, host)
    }
    async fn actor(&self, host: &str, headers: &HeaderMap, now: i64) -> Result<VerifiedCustomer, UnitError> {
        let token = cookie_token(headers)?;
        let audience = self.audience(host).ok_or_else(|| UnitError::from(session_required()))?;
        if matches!(audience, PortalAudience::Holding(_)) && self.holdings.is_none() {
            return Err(session_required().into());
        }
        let environment = self.policy.environment.clone();
        let (proof, session, name) = prove_customer(ProveCustomer {
            control: &self.control,
            holding: &self.holding,
            audience: &audience,
            host,
            headers,
            policy: &self.policy,
            holdings: self.holdings.as_deref(),
            token: &token,
            environment: &environment,
            holding_id: &self.holding_id,
            holding_slug: &self.holding_slug,
            now,
        }).await?;
        let actor = PortalCustomerActor::new(proof.user_id.clone(), proof.email.clone(), Some(PortalHolding {
            id: self.holding_id.as_str().to_owned(), slug: self.holding_slug.clone(), name,
        }))?;
        Ok(VerifiedCustomer {
            actor,
            session,
            token,
            host: host.to_owned(),
            headers: headers.clone(),
            audience,
        })
    }
    fn catalogue() -> Result<CommercialCatalogue, UnitError> {
        current_package_catalogue().map_err(|_| UnitError::from(unavailable()))
    }
    #[allow(clippy::too_many_arguments)]
    async fn run_command_once(
        &self, verified: VerifiedCustomer, input: PortalCommandInput, key: String,
        hash: String, id: String, now: i64, mode: PackageEnforcementMode, prod: bool,
    ) -> Result<PortalCommandOutcome, UnitError> {
        let VerifiedCustomer { actor, session, token, host, headers, audience } = verified;
        let environment = self.policy.environment.clone();
        let control = self.control.clone();
        let policy = self.policy.clone();
        let holdings = self.holdings.clone();
        let holding_ref = self.holding_id.clone();
        let clock = self.clock.clone();
        let catalogue = Self::catalogue()?;
        let holding_id = self.holding_id.as_str().to_owned();
        PgUnitOfWork::new(self.holding.clone()).run_once(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let input = input.clone();
            let key = key.clone();
            let hash = hash.clone();
            let id = id.clone();
            let session = session.clone();
            let token = token.clone();
            let host = host.clone();
            let headers = headers.clone();
            let audience = audience.clone();
            let environment = environment.clone();
            let control = control.clone();
            let policy = policy.clone();
            let holdings = holdings.clone();
            let holding_ref = holding_ref.clone();
            let clock = clock.clone();
            let holding_id = holding_id.clone();
            Box::pin(async move {
                let result: Result<PortalCommandOutcome, UnitError> = async move {
                    lock_portal_enabled_sources(&mut *connection, mode).await?;
                    lock_customer_portal_notifications(&mut *connection).await?;
                    lock_customer_portal_events(&mut *connection).await?;
                    let fence = if mode == PackageEnforcementMode::Disabled { None } else { Some(PortalPurchaseFence::bind(&mut *connection).await?) };
                    let mut unit = Unit::new(connection, clock.clone(), catalogue, mode, prod, fence, holding_id);
                    let outcome = customer_portal_command(&actor, &input, &key, &hash, &id, now, &mut unit).await?;
                    unit.finish_authorize().await?;
                    drop(unit);
                    reprove(Reprove {
                        control: &control,
                        policy: &policy,
                        holdings: holdings.as_deref(),
                        holding_id: &holding_ref,
                        token: &token,
                        host: &host,
                        headers: &headers,
                        audience: &audience,
                        environment: &environment,
                        session: &session,
                        now: clock.now().get(),
                    }).await?;
                    Ok(outcome)
                }.await;
                result.map_err(PgTransactionError::Business)
            })
        }).await.map_err(uow_error)
    }
}

fn uow_error(e: PgTransactionError<UnitError>) -> UnitError {
    match e {
        PgTransactionError::Business(e) => e,
        PgTransactionError::Persistence(p) => UnitError::Tx(TxError::Persistence(p)),
    }
}

impl<C: Clock + Send + Sync + 'static> CustomerPortalHttpBackend for CustomerPortalBackend<C> {
    fn projection<'a>(&'a self, request: CustomerPortalHttpReadRequest<'a>) -> CustomerPortalHttpFuture<'a, CustomerPortalProjection> {
        Box::pin(async move {
            let result: Result<CustomerPortalProjection, UnitError> = async {
                let now = self.clock.now().get();
                let verified = self.actor(request.host, request.headers, now).await?;
                let mode = mode()?;
                let prod = production();
                let read_id = format!("customer-read-{}", uuid::Uuid::new_v4());
                let environment = self.policy.environment.clone();
                let control = self.control.clone();
                let policy = self.policy.clone();
                let holdings = self.holdings.clone();
                let holding_ref = self.holding_id.clone();
                let clock = self.clock.clone();
                let actor = verified.actor.clone();
                let session = verified.session.clone();
                let token = verified.token.clone();
                let host = verified.host.clone();
                let headers = verified.headers.clone();
                let audience = verified.audience.clone();
                let catalogue = Self::catalogue()?;
                let holding_id = self.holding_id.as_str().to_owned();
                PgUnitOfWork::new(self.holding.clone()).run_once(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let session = session.clone();
                    let token = token.clone();
                    let host = host.clone();
                    let headers = headers.clone();
                    let audience = audience.clone();
                    let environment = environment.clone();
                    let control = control.clone();
                    let policy = policy.clone();
                    let holdings = holdings.clone();
                    let holding_ref = holding_ref.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                      let result: Result<CustomerPortalProjection, UnitError> = async move {
                        lock_portal_enabled_sources(&mut *connection, mode).await?;
                        let fence = if mode == PackageEnforcementMode::Disabled { None } else { Some(PortalPurchaseFence::bind(&mut *connection).await?) };
                        let scope = purchase_scope(&mut *connection, PurchaseScope { actor: &actor, mode, prod, fence: fence.as_ref(), clock: &*clock, catalogue: &catalogue, now }).await?;
                        let mut unit = Unit::new(connection, clock.clone(), catalogue, mode, prod, fence, holding_id.clone());
                        let mut projection = customer_portal_projection(&actor, &scope, &mut unit, now, &read_id).await?;
                        if mode != PackageEnforcementMode::Disabled {
                            let ids: Vec<String> = projection.items.iter().map(|i| i.binding_id.clone()).collect();
                            let rows: Vec<(String, String)> = if ids.is_empty() { Vec::new() } else {
                                sqlx::query_as("SELECT id,company_id FROM customer_access_bindings WHERE id=ANY($1)")
                                    .bind(&ids).fetch_all(&mut *unit.connection).await?
                            };
                            let companies: BTreeMap<String, String> = rows.into_iter().collect();
                            let mut cache: BTreeMap<String, (bool, bool, String)> = BTreeMap::new();
                            for company_raw in companies.values().collect::<BTreeSet<_>>() {
                                let company = CompanyId::new(company_raw.clone())?;
                                let access = PgCapabilityDecisionReader::new(company, &mut *unit.connection, &unit.catalogue)
                                    .access("sales.portal", mode, TimestampMillis::new(now)).await?;
                                cache.insert(company_raw.clone(), (access.settle_existing, access.history, access.revision));
                            }
                            for item in &mut projection.items {
                                if let Some((settle, history, revision)) = companies.get(&item.binding_id).and_then(|c| cache.get(c)) {
                                    item.purchase = Some(serde_json::json!({
                                        "settleExisting": settle, "history": history,
                                        "revision": revision, "identityRevision": identity_revision(&actor),
                                    }));
                                }
                            }
                        }
                        drop(unit);
                        reprove(Reprove {
                            control: &control,
                            policy: &policy,
                            holdings: holdings.as_deref(),
                            holding_id: &holding_ref,
                            token: &token,
                            host: &host,
                            headers: &headers,
                            audience: &audience,
                            environment: &environment,
                            session: &session,
                            now: clock.now().get(),
                        }).await?;
                        Ok(projection)
                      }.await;
                      result.map_err(PgTransactionError::Business)
                    })
                }).await.map_err(uow_error)
            }.await;
            result.map_err(UnitError::business)
        })
    }
    fn command<'a>(&'a self, request: CustomerPortalHttpCommandRequest<'a>) -> CustomerPortalHttpCommandFuture<'a, PortalCommandOutcome> {
        Box::pin(async move {
            let result: Result<PortalCommandOutcome, UnitError> = async {
                let now = self.clock.now().get();
                let verified = self.actor(request.host, request.headers, now).await?;
                let mode = mode()?;
                let prod = production();
                let input = request.input.clone().normalized()?;
                let hash = request_hash(&verified.actor, &input);
                let id = format!("customer-portal-action-{}", uuid::Uuid::new_v4());
                let key = request.key.to_owned();
                // 23505 from the record/purchase inserts: the unit rolled
                // back; rerun the whole command exactly once (TS parity).
                let mut attempts = 0;
                loop {
                    match self.run_command_once(verified.clone(), input.clone(), key.clone(), hash.clone(), id.clone(), now, mode, prod).await {
                        Ok(outcome) => break Ok(outcome),
                        Err(e) if e.unique_violation() && attempts == 0 => attempts += 1,
                        Err(e) => break Err(e),
                    }
                }
            }.await;
            result.map_err(UnitError::command)
        })
    }
}
fn identity_revision(actor: &PortalCustomerActor) -> String {
    hex::encode(Sha256::digest(format!("[{},{}]", json_str(&actor.user_id), json_str(&actor.email)).as_bytes()))
}

fn quick_access_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// Per-Holding portal backends behind the shared quick-access ports:
/// authority dispatches by (host, slug); source dispatches by binding id
/// (`context_key`), the only scope the source port receives.
pub struct PortalQuickAccessBackends<C: Clock + Send + Sync + 'static> {
    by_target: BTreeMap<(String, String), Arc<CustomerPortalBackend<C>>>,
    by_context_key: BTreeMap<String, Arc<CustomerPortalBackend<C>>>,
}

type QuickAccessEntry<C> =
    ((String, String), String, Arc<CustomerPortalBackend<C>>);

impl<C: Clock + Send + Sync + 'static> PortalQuickAccessBackends<C> {
    pub fn new(
        entries: Vec<QuickAccessEntry<C>>,
    ) -> Self {
        let mut by_target = BTreeMap::new();
        let mut by_context_key = BTreeMap::new();
        for ((host, slug), context_key, backend) in entries {
            by_context_key.insert(context_key, backend.clone());
            by_target.insert((host, slug), backend);
        }
        Self {
            by_target,
            by_context_key,
        }
    }
}

impl<C: Clock + Send + Sync + 'static> PortalQuickAccessAuthority
    for PortalQuickAccessBackends<C>
{
    fn verify<'a>(
        &'a self,
        request: PortalQuickAccessVerifyRequest<'a>,
    ) -> PortalQuickAccessFuture<'a, PortalQuickAccessVerified> {
        Box::pin(async move {
            let backend = self
                .by_target
                .get(&(request.host.to_owned(), request.holding_slug.to_owned()))
                .ok_or_else(quick_access_not_found)?;
            let now = backend.clock.now().get();
            let headers = portal_quick_access_header_map(request.headers);
            let verified = backend
                .actor(request.host, &headers, now)
                .await
                .map_err(UnitError::business)?;
            let mut tx = backend
                .control
                .raw()
                .begin()
                .await
                .map_err(|_| unavailable())?;
            let context_key = holding_binding_id(
                &mut *tx,
                backend.holding_id.as_str(),
                &backend.holding_slug,
            )
            .await?;
            tx.commit().await.map_err(|_| unavailable())?;
            Ok(PortalQuickAccessVerified {
                actor: PortalQuickAccessActor {
                    user_id: verified.actor.user_id,
                    email: verified.actor.email,
                    session_id: verified.session.session_id,
                },
                context_key,
                audience: Some(verified.audience.stored().to_owned()),
                environment: Some(backend.policy.environment.clone()),
            })
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PortalQuickAccessSource
    for PortalQuickAccessBackends<C>
{
    fn items<'a>(
        &'a self,
        actor: &'a PortalQuickAccessActor,
        context_key: &'a str,
    ) -> PortalQuickAccessFuture<'a, Vec<PortalItemWire>> {
        Box::pin(async move {
            let backend = self
                .by_context_key
                .get(context_key)
                .ok_or_else(quick_access_not_found)?;
            let customer = PortalCustomerActor::new(
                actor.user_id.clone(),
                actor.email.clone(),
                Some(PortalHolding {
                    id: backend.holding_id.as_str().to_owned(),
                    slug: backend.holding_slug.clone(),
                    name: backend.holding_slug.clone(),
                }),
            )?;
            let mode = mode()?;
            let prod = production();
            let now = backend.clock.now().get();
            let clock = backend.clock.clone();
            let catalogue =
                CustomerPortalBackend::<C>::catalogue().map_err(UnitError::business)?;
            let holding_id = backend.holding_id.as_str().to_owned();
            let read_id = format!("customer-read-{}", uuid::Uuid::new_v4());
            let projection = PgUnitOfWork::new(backend.holding.clone())
                .run_once(TransactionOptions::default(), move |connection| {
                    let customer = customer.clone();
                    let clock = clock.clone();
                    let holding_id = holding_id.clone();
                    let read_id = read_id.clone();
                    Box::pin(async move {
                        let result: Result<CustomerPortalProjection, UnitError> = async move {
                            lock_portal_enabled_sources(&mut *connection, mode).await?;
                            let fence = if mode == PackageEnforcementMode::Disabled {
                                None
                            } else {
                                Some(PortalPurchaseFence::bind(&mut *connection).await?)
                            };
                            let scope = purchase_scope(
                                &mut *connection,
                                PurchaseScope {
                                    actor: &customer,
                                    mode,
                                    prod,
                                    fence: fence.as_ref(),
                                    clock: &*clock,
                                    catalogue: &catalogue,
                                    now,
                                },
                            )
                            .await?;
                            let mut unit = Unit::new(
                                connection,
                                clock.clone(),
                                catalogue,
                                mode,
                                prod,
                                fence,
                                holding_id.clone(),
                            );
                            customer_portal_projection(
                                &customer, &scope, &mut unit, now, &read_id,
                            )
                            .await
                        }
                        .await;
                        result.map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(uow_error)
                .map_err(UnitError::business)?;
            Ok(projection
                .items
                .into_iter()
                .map(|item| PortalItemWire {
                    binding_id: item.binding_id,
                    number: item.number,
                    kind: item.kind,
                    state: item.state,
                    due_date: item.due_date,
                })
                .collect())
        })
    }
}

fn quick_access_store_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "SESSION_PREFERENCE_UNAVAILABLE",
            "Your personal shortcuts could not be saved.",
        ),
    }
}

/// Work Projection quick-access store executed inside
/// `PgPortalQuickAccessPreferences`' Control transaction; no Control pool,
/// clock, or preference SQL here (mirrors `LegalPortalPreferences`).
pub struct CustomerPortalQuickAccessStore;

impl PortalQuickAccessPreferenceStore for CustomerPortalQuickAccessStore {
    fn read<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        user_id: &'a str,
        context_key: &'a str,
    ) -> PortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
        Box::pin(async move {
            let saved =
                read_quick_access(connection, user_id, QUICK_ACCESS_SURFACE, context_key)
                    .await
                    .map_err(quick_access_store_business)?;
            Ok(QuickAccessPreferenceWire {
                pinned_ids: saved.pinned_ids,
                version: saved.version,
            })
        })
    }

    fn save<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        input: &'a PortalQuickAccessSaveInput,
        now: i64,
    ) -> PortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
        Box::pin(async move {
            let work_input = SaveQuickAccessInput {
                user_id: input.user_id.clone(),
                surface: input.surface.clone(),
                context_key: input.context_key.clone(),
                pinned_ids: input.pinned_ids.clone(),
                expected_version: input.expected_version,
                available_ids: input.available_ids.clone(),
                request_key: input.request_key.clone(),
            };
            let saved = save_quick_access(connection, &work_input, now)
                .await
                .map_err(quick_access_store_business)?;
            Ok(QuickAccessPreferenceWire {
                pinned_ids: saved.pinned_ids,
                version: saved.version,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::{HoldingOrigin, ProductOrigin};
    use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};

    fn policy() -> AccountPolicy {
        AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: false,
            holdings: vec![
                HoldingOrigin {
                    origin: "https://acme.example.test".into(),
                    host: "acme.example.test".into(),
                    audience: "holding:development:h001:acme.example.test".into(),
                },
                HoldingOrigin {
                    origin: "https://other.example.test".into(),
                    host: "other.example.test".into(),
                    audience: "holding:development:h002:other.example.test".into(),
                },
            ],
            products: vec![ProductOrigin {
                origin: "https://portal.example.test".into(),
                host: "portal.example.test".into(),
                audience: "portal".into(),
                holding_id: HoldingId::new("h001").unwrap(),
            }],
        }
    }

    fn products() -> Vec<(String, String)> {
        vec![("portal.example.test".into(), "portal".into())]
    }

    fn cookies(values: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(
                HeaderName::from_static("cookie"),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        headers
    }

    #[test]
    fn holding_and_product_hosts_resolve_exact_audiences() {
        let policy = policy();
        assert_eq!(
            portal_audience(&policy, "h001", &products(), "acme.example.test"),
            Some(PortalAudience::Holding(
                "holding:development:h001:acme.example.test".into()
            ))
        );
        assert_eq!(
            portal_audience(&policy, "h001", &products(), "portal.example.test"),
            Some(PortalAudience::Product("portal".into()))
        );
        assert_eq!(portal_audience(&policy, "h001", &products(), "other.example.test"), None);
        assert_eq!(portal_audience(&policy, "h001", &products(), "account.example.test"), None);
        assert_eq!(portal_audience(&policy, "h001", &products(), "unknown.example.test"), None);
        assert_eq!(portal_audience(&policy, "h002", &products(), "acme.example.test"), None);
    }

    #[test]
    fn product_cookie_requires_one_nonempty_value() {
        assert_eq!(
            cookie_token(&cookies(&["theme=dark; __Host-erpx-product=tok-1"])).unwrap(),
            "tok-1"
        );
        for headers in [
            cookies(&[]),
            cookies(&["theme=dark"]),
            cookies(&["__Host-erpx-product="]),
            cookies(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
            cookies(&["__Host-erpx-product=tok-1", "__Host-erpx-product=tok-1"]),
        ] {
            let error = cookie_token(&headers).unwrap_err();
            assert_eq!(error.code, "CUSTOMER_PORTAL_SESSION_REQUIRED");
            assert_eq!(error.kind, FailureKind::Unauthenticated);
        }
    }

    fn header_values(headers: &HeaderMap, name: &str) -> Vec<Vec<u8>> {
        headers
            .get_all(name)
            .iter()
            .map(|value| value.as_bytes().to_vec())
            .collect()
    }

    #[test]
    fn quick_access_header_map_round_trips_snapshot_duplicates_and_binary() {
        let mut original = HeaderMap::new();
        original.append(
            HeaderName::from_static("cookie"),
            HeaderValue::from_str("__Host-erpx-product=tok-1").unwrap(),
        );
        original.append(
            HeaderName::from_static("cookie"),
            HeaderValue::from_str("__Host-erpx-product=tok-2").unwrap(),
        );
        original.append(
            HeaderName::from_static("x-test"),
            HeaderValue::from_bytes(&[0xff, 0xfe]).unwrap(),
        );
        let rebuilt = portal_quick_access_header_map(&portal_quick_access_headers(&original));
        assert_eq!(
            header_values(&rebuilt, "cookie"),
            vec![
                b"__Host-erpx-product=tok-1".to_vec(),
                b"__Host-erpx-product=tok-2".to_vec(),
            ]
        );
        assert_eq!(header_values(&rebuilt, "x-test"), vec![vec![0xff, 0xfe]]);
        let error = cookie_token(&rebuilt).unwrap_err();
        assert_eq!(error.code, "CUSTOMER_PORTAL_SESSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }

    #[test]
    fn quick_access_header_map_case_insensitive_first_value_is_binary() {
        let rebuilt = portal_quick_access_header_map(&QuickAccessHeaders(vec![
            ("X-Test".into(), vec![0xff, 0xfe]),
            ("x-test".into(), b"second".to_vec()),
        ]));
        assert_eq!(rebuilt.get("X-TEST").unwrap().as_bytes(), &[0xff, 0xfe][..]);
        assert_eq!(
            header_values(&rebuilt, "x-test"),
            vec![vec![0xff, 0xfe], b"second".to_vec()]
        );
    }

    #[test]
    fn quick_access_header_map_drops_malformed_handbuilt_entries() {
        let rebuilt = portal_quick_access_header_map(&QuickAccessHeaders(vec![
            ("good".into(), b"one".to_vec()),
            ("bad name".into(), b"dropped".to_vec()),
            ("".into(), b"dropped".to_vec()),
            ("bad:name".into(), b"dropped".to_vec()),
            ("badvalue".into(), b"bad\nvalue".to_vec()),
            ("nulvalue".into(), b"bad\0value".to_vec()),
            ("good".into(), b"two".to_vec()),
        ]));
        assert_eq!(
            header_values(&rebuilt, "good"),
            vec![b"one".to_vec(), b"two".to_vec()]
        );
        assert!(!rebuilt.contains_key("badvalue"));
        assert!(!rebuilt.contains_key("nulvalue"));
        assert_eq!(rebuilt.keys().count(), 1);
        assert!(portal_quick_access_header_map(&QuickAccessHeaders::default()).is_empty());
    }
}





