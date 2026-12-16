//! Owner-local purchase gates for the Support read paths (TS
//! `requirePurchase` / `purchase` in `getSupportTicket`
//! (`support.tickets`, history), the evidence adapter
//! (`support.evidence`, history + settle-existing post-map),
//! incident reads (`support.incidents`, history + new-work
//! post-map), SLA reads (`support.sla`, history + settle
//! post-map), ticket recipients (`support.tickets`,
//! settle-existing), and the soft history gates (calendar /
//! executive evidence reads: denied history maps to the empty
//! result, never a refusal) — see `adapters/read-runtime.ts` for
//! the shared runtime semantics.
//!
//! Retained order mirrored exactly: the gate runs **before** the
//! ticket read (and before the read's authorize/visibility
//! collapse in the Files decision layer), with purpose `history`
//! by default. Mode resolution mirrors
//! `supportPackageEnforcementMode`: `ERPX_SUPPORT_PACKAGE_ENFORCEMENT`
//! unset/invalid handling, `ERPX_ENVIRONMENT` must be `local` for
//! any non-disabled mode. `readPurchasedAccesses` semantics are
//! mirrored: `disabled` grants everything without consulting the
//! port, `shadow` grants everything (decisions still computed by
//! the port for telemetry-shaped facts), `enforced` denies on the
//! purpose axis with the decision's closed code.
//!
//! This crate has no Commercial dependency: purchased facts come
//! through [`SupportTicketPurchasePort`], which composition binds
//! to the Commercial purchase reader (`readPurchasedAccesses`
//! equivalent: raw per-purpose decisions + revision). The
//! fail-loud default refuses shadow/enforced reads when unbound;
//! `disabled` never consults the port, exactly as retained.
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// `PackageEnforcementMode` mirror (TS development-package-enforcement).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SupportPackageEnforcementMode {
    Disabled,
    Shadow,
    Enforced,
}

/// Closed purchase-decision codes (TS `PackageDecision["code"]`),
/// mapped 1:1 by composition from the Commercial decision enum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SupportTicketPurchaseCode {
    Granted,
    PackageRequired,
    PackageDraining,
    PackageInactive,
    DependencyRequired,
}

impl SupportTicketPurchaseCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Granted => "GRANTED",
            Self::PackageRequired => "PACKAGE_REQUIRED",
            Self::PackageDraining => "PACKAGE_DRAINING",
            Self::PackageInactive => "PACKAGE_INACTIVE",
            Self::DependencyRequired => "DEPENDENCY_REQUIRED",
        }
    }
}

/// One raw per-purpose purchase decision (TS `purchasedCapability`
/// result): allowance plus its closed code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SupportTicketPurchaseDecision {
    pub allowed: bool,
    pub code: SupportTicketPurchaseCode,
}

/// Raw purchased-access facts for one capability (TS
/// `PurchasedAccess` pre-mode shape): per-purpose decisions plus
/// the snapshot revision. Mode forcing (disabled/shadow) is
/// applied by this module's gate, as `readPurchasedAccesses` does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportTicketPurchaseFacts {
    pub new_work: SupportTicketPurchaseDecision,
    pub settle_existing: SupportTicketPurchaseDecision,
    pub history: SupportTicketPurchaseDecision,
    pub revision: String,
}

/// Purchased-access port. Composition binds the Commercial reader
/// on the caller's connection; the returned facts are raw
/// per-purpose decisions (mode forcing happens in the gate).
pub trait SupportTicketPurchasePort: Sync {
    fn purchased_access<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError>;
}

impl<V: SupportTicketPurchasePort + ?Sized> SupportTicketPurchasePort for &V {
    fn purchased_access<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError> {
        (**self).purchased_access(c, company_id)
    }
}

fn port_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPORT_TICKET_PURCHASE_PORT_UNAVAILABLE",
        "The Support ticket purchase access is unavailable.",
    )
}

/// Fail-loud default port for unbound compositions. `disabled`
/// mode never consults it (the gate short-circuits first).
pub struct NoSupportTicketPurchasePort;

impl SupportTicketPurchasePort for NoSupportTicketPurchasePort {
    fn purchased_access<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError> {
        Box::pin(async move { Err(Error::from(port_unavailable())) })
    }
}

/// Pure `supportPackageEnforcementMode` mirror over injected env
/// values: unset enforcement is `disabled`; an unknown value is
/// the retained 503 configuration refusal; any non-disabled mode
/// outside `local` is the retained 503 environment refusal.
pub fn support_package_enforcement_mode_with(
    enforcement: Option<&str>,
    environment: Option<&str>,
) -> Result<SupportPackageEnforcementMode, BusinessError> {
    let mode = match enforcement {
        None | Some("disabled") => SupportPackageEnforcementMode::Disabled,
        Some("shadow") => SupportPackageEnforcementMode::Shadow,
        Some("enforced") => SupportPackageEnforcementMode::Enforced,
        Some(_) => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != SupportPackageEnforcementMode::Disabled && environment != Some("local") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable.",
        ));
    }
    Ok(mode)
}

/// `supportPackageEnforcementMode()` with the process environment
/// read at call time, as retained.
pub fn support_package_enforcement_mode() -> Result<SupportPackageEnforcementMode, BusinessError> {
    support_package_enforcement_mode_with(
        std::env::var("ERPX_SUPPORT_PACKAGE_ENFORCEMENT")
            .ok()
            .as_deref(),
        std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
    )
}

fn purchase_history_decision(
    mode: SupportPackageEnforcementMode,
    facts: &SupportTicketPurchaseFacts,
) -> Result<(), BusinessError> {
    if mode != SupportPackageEnforcementMode::Enforced {
        return Ok(());
    }
    if facts.history.allowed {
        return Ok(());
    }
    Err(BusinessError::new(
        FailureKind::Forbidden,
        facts.history.code.as_str(),
        "This package does not permit the requested work.",
    ))
}

/// Pure `requirePurchase("support.tickets")` history-purpose
/// decision over already-mode-applied facts: `disabled`/`shadow`
/// grant, `enforced` denies with the history decision's closed
/// code and the retained message.
pub fn support_ticket_purchase_decision(
    mode: SupportPackageEnforcementMode,
    facts: &SupportTicketPurchaseFacts,
) -> Result<(), BusinessError> {
    purchase_history_decision(mode, facts)
}

/// Pure `requirePurchase("support.evidence")` history-purpose
/// decision (TS `supportEvidence` adapter gate before the
/// evidence read): identical axis/code/message semantics to the
/// ticket gate, capability `support.evidence`.
pub fn support_evidence_purchase_decision(
    mode: SupportPackageEnforcementMode,
    facts: &SupportTicketPurchaseFacts,
) -> Result<(), BusinessError> {
    purchase_history_decision(mode, facts)
}

/// Pure settle-existing post-map axis (`access.settleExisting`
/// after mode forcing): `disabled`/`shadow` grant, `enforced`
/// reads the raw settle decision. The evidence adapter ANDs
/// this into `canChange`/`canShare` exactly as retained.
pub fn support_evidence_settle_existing(
    mode: SupportPackageEnforcementMode,
    facts: &SupportTicketPurchaseFacts,
) -> bool {
    mode != SupportPackageEnforcementMode::Enforced || facts.settle_existing.allowed
}

/// Pure `requirePurchase("support.incidents")` history decision
/// (incident workspace/detail/get order: gate before reads).
pub fn support_incidents_purchase_decision(
    mode: SupportPackageEnforcementMode,
    facts: &SupportTicketPurchaseFacts,
) -> Result<(), BusinessError> {
    purchase_history_decision(mode, facts)
}

/// Pure `requirePurchase("support.sla")` history decision (SLA
/// alerts/policy reads gate before their rows).
pub fn support_sla_purchase_decision(
    mode: SupportPackageEnforcementMode,
    facts: &SupportTicketPurchaseFacts,
) -> Result<(), BusinessError> {
    purchase_history_decision(mode, facts)
}

/// Pure new-work axis after mode forcing (incident workspace
/// post-map: `canManage && access.newWork`, tickets list gated
/// on the same axis).
pub fn support_incidents_new_work_allowed(
    mode: SupportPackageEnforcementMode,
    facts: &SupportTicketPurchaseFacts,
) -> bool {
    mode != SupportPackageEnforcementMode::Enforced || facts.new_work.allowed
}

/// Pure settle-existing denial (`requirePurchase(capability,
/// "settle-existing")`, retained recipients call): `enforced`
/// without the settle grant refuses with the settle decision's
/// closed code and the retained message.
pub fn support_recipients_settle_decision(
    mode: SupportPackageEnforcementMode,
    facts: &SupportTicketPurchaseFacts,
) -> Result<(), BusinessError> {
    if mode == SupportPackageEnforcementMode::Enforced && !facts.settle_existing.allowed {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            facts.settle_existing.code.as_str(),
            "This package does not permit the requested work.",
        ));
    }
    Ok(())
}

/// Pure SLA `can_ack` post-map (`supportAlerts` adapter:
/// `can_ack: access.settleExisting ? row.can_ack : 0` after mode
/// forcing).
pub fn support_sla_can_ack(
    mode: SupportPackageEnforcementMode,
    facts: &SupportTicketPurchaseFacts,
    raw_can_ack: i64,
) -> i64 {
    if support_evidence_settle_existing(mode, facts) {
        raw_can_ack
    } else {
        0
    }
}

/// One shadow-mode purchase observation record (TS
/// `commercial.purchase.shadow` log line): phase is always
/// `"read"` on the support read paths (the command-boundary
/// `"checked"` phase stays composition's command duty).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportPurchaseObservation {
    pub event: &'static str,
    pub phase: &'static str,
    pub company_id: String,
    pub capability: &'static str,
    pub purpose: &'static str,
    pub code: SupportTicketPurchaseCode,
    pub purchase_revision: String,
}

impl SupportPurchaseObservation {
    /// Exact TS log-line JSON shape (`console.info` payload).
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::json!({
            "event": self.event,
            "phase": self.phase,
            "companyId": self.company_id,
            "capability": self.capability,
            "purpose": self.purpose,
            "code": self.code.as_str(),
            "purchaseRevision": self.purchase_revision,
        })
    }
}

/// Pure shadow observation builder: in `shadow` mode the retained
/// reader emits one record per purpose in `new-work`,
/// `settle-existing`, `history` order with the raw decision codes
/// and the snapshot revision; every other mode emits nothing.
pub fn support_purchase_observations(
    mode: SupportPackageEnforcementMode,
    capability: &'static str,
    company_id: &str,
    facts: &SupportTicketPurchaseFacts,
) -> Vec<SupportPurchaseObservation> {
    if mode != SupportPackageEnforcementMode::Shadow {
        return Vec::new();
    }
    [
        ("new-work", facts.new_work.code),
        ("settle-existing", facts.settle_existing.code),
        ("history", facts.history.code),
    ]
    .into_iter()
    .map(|(purpose, code)| SupportPurchaseObservation {
        event: "commercial.purchase.shadow",
        phase: "read",
        company_id: company_id.to_owned(),
        capability,
        purpose,
        code,
        purchase_revision: facts.revision.clone(),
    })
    .collect()
}

/// Shadow observation sink. Composition binds its logger here;
/// outcomes never depend on the sink (fail-silent by contract:
/// implementations must not panic or refuse).
pub trait SupportPurchaseObservePort: Sync {
    fn observe(&self, record: &SupportPurchaseObservation);
}

impl<V: SupportPurchaseObservePort + ?Sized> SupportPurchaseObservePort for &V {
    fn observe(&self, record: &SupportPurchaseObservation) {
        (**self).observe(record)
    }
}

/// No-op sink preserving pre-observe helper behavior exactly.
pub struct NoopSupportPurchaseObservePort;

impl SupportPurchaseObservePort for NoopSupportPurchaseObservePort {
    fn observe(&self, _record: &SupportPurchaseObservation) {}
}

/// Collecting sink for tests and bounded diagnostics.
#[derive(Default)]
pub struct CollectingSupportPurchaseObservePort {
    records: std::sync::Mutex<Vec<SupportPurchaseObservation>>,
}

impl CollectingSupportPurchaseObservePort {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn records(&self) -> Vec<SupportPurchaseObservation> {
        self.records.lock().unwrap().clone()
    }

    pub fn len(&self) -> usize {
        self.records.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl SupportPurchaseObservePort for CollectingSupportPurchaseObservePort {
    fn observe(&self, record: &SupportPurchaseObservation) {
        self.records.lock().unwrap().push(record.clone());
    }
}

/// Fetch purchased facts for one capability, emitting shadow
/// observations when the mode is `shadow`. `disabled` short-
/// circuits to `None` without consulting the port, exactly as
/// the retained reader does.
async fn observed_facts<Fut>(
    mode: SupportPackageEnforcementMode,
    capability: &'static str,
    company_id: &str,
    observe: &dyn SupportPurchaseObservePort,
    fetch: impl FnOnce() -> Fut,
) -> Result<Option<SupportTicketPurchaseFacts>, Error>
where
    Fut: std::future::Future<Output = Result<SupportTicketPurchaseFacts, Error>>,
{
    if mode == SupportPackageEnforcementMode::Disabled {
        return Ok(None);
    }
    let facts = fetch().await?;
    for record in support_purchase_observations(mode, capability, company_id, &facts) {
        observe.observe(&record);
    }
    Ok(Some(facts))
}

/// Require the `support.tickets` history purchase under an
/// explicitly resolved mode: `disabled` passes without consulting
/// the port (retained `readPurchasedAccesses` shortcut), otherwise
/// the port's raw facts decide through
/// [`support_ticket_purchase_decision`].
pub async fn require_support_ticket_purchase_with_observe<P: SupportTicketPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    observe: &dyn SupportPurchaseObservePort,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<(), Error> {
    let facts = observed_facts(mode, "support.tickets", company_id, observe, || {
        purchases.purchased_access(c, company_id)
    })
    .await?;
    match facts {
        None => Ok(()),
        Some(facts) => support_ticket_purchase_decision(mode, &facts).map_err(Error::from),
    }
}

pub async fn require_support_ticket_purchase_with_mode<P: SupportTicketPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<(), Error> {
    require_support_ticket_purchase_with_observe(c, purchases, &NoopSupportPurchaseObservePort, company_id, mode).await
}

/// `requirePurchase("support.tickets")` with the process-env mode
/// resolved at call time, exactly as the TS read runtime does.
pub async fn require_support_ticket_purchase<P: SupportTicketPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
) -> Result<(), Error> {
    let mode = support_package_enforcement_mode().map_err(Error::from)?;
    require_support_ticket_purchase_with_mode(c, purchases, company_id, mode).await
}

/// Gate-then-read composition mirroring TS `getSupportTicket`
/// order (purchase gate first, then the landed ticket read):
/// a denial refuses before any ticket SQL runs; a grant returns
/// the read's facts unchanged. The Files decision layer's
/// authorize/missing/source collapse runs after this read in
/// composition, exactly as retained.
pub async fn read_support_ticket_after_purchase_gate<P, V>(
    c: &mut PgConnection,
    purchases: &P,
    facts: &crate::adapters::support_ticket_files_facts::PgSupportTicketFilesFacts<V>,
    actor: &crate::adapters::support_ticket_files_facts::SupportTicketFilesActor,
    target_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<Option<crate::adapters::support_ticket_files_facts::SupportTicketFilesFacts>, Error>
where
    P: SupportTicketPurchasePort,
    V: crate::adapters::support_ticket_files_facts::SupportTicketSourceVisibilityPort,
{
    read_support_ticket_after_purchase_gate_with_observe(c, purchases, &NoopSupportPurchaseObservePort, facts, actor, target_id, mode).await
}

/// Observe-emitting form of [`read_support_ticket_after_purchase_gate`].
pub async fn read_support_ticket_after_purchase_gate_with_observe<P, V>(
    c: &mut PgConnection,
    purchases: &P,
    observe: &dyn SupportPurchaseObservePort,
    facts: &crate::adapters::support_ticket_files_facts::PgSupportTicketFilesFacts<V>,
    actor: &crate::adapters::support_ticket_files_facts::SupportTicketFilesActor,
    target_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<Option<crate::adapters::support_ticket_files_facts::SupportTicketFilesFacts>, Error>
where
    P: SupportTicketPurchasePort,
    V: crate::adapters::support_ticket_files_facts::SupportTicketSourceVisibilityPort,
{
    require_support_ticket_purchase_with_observe(c, purchases, observe, &actor.company_id, mode).await?;
    facts.read_ticket(c, actor, target_id).await
}

/// Purchased-access port for capability `support.evidence`
/// (same raw-facts shape as the ticket port; composition binds
/// the Commercial reader for this capability).
pub trait SupportEvidencePurchasePort: Sync {
    fn purchased_access<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError>;
}

impl<V: SupportEvidencePurchasePort + ?Sized> SupportEvidencePurchasePort for &V {
    fn purchased_access<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError> {
        (**self).purchased_access(c, company_id)
    }
}

fn evidence_port_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPORT_EVIDENCE_PURCHASE_PORT_UNAVAILABLE",
        "The Support evidence purchase access is unavailable.",
    )
}

/// Fail-loud default evidence purchase port for unbound
/// compositions. `disabled` mode never consults it.
pub struct NoSupportEvidencePurchasePort;

impl SupportEvidencePurchasePort for NoSupportEvidencePurchasePort {
    fn purchased_access<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError> {
        Box::pin(async move { Err(Error::from(evidence_port_unavailable())) })
    }
}

/// Require the `support.evidence` history purchase under an
/// explicitly resolved mode (TS `requirePurchase("support.evidence")`
/// in the evidence adapter, before the ticket read).
pub async fn require_support_evidence_purchase_with_observe<P: SupportEvidencePurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    observe: &dyn SupportPurchaseObservePort,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<(), Error> {
    let facts = observed_facts(mode, "support.evidence", company_id, observe, || {
        purchases.purchased_access(c, company_id)
    })
    .await?;
    match facts {
        None => Ok(()),
        Some(facts) => support_evidence_purchase_decision(mode, &facts).map_err(Error::from),
    }
}

pub async fn require_support_evidence_purchase_with_mode<P: SupportEvidencePurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<(), Error> {
    require_support_evidence_purchase_with_observe(c, purchases, &NoopSupportPurchaseObservePort, company_id, mode).await
}

/// `requirePurchase("support.evidence")` with the process-env
/// mode resolved at call time.
pub async fn require_support_evidence_purchase<P: SupportEvidencePurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
) -> Result<(), Error> {
    let mode = support_package_enforcement_mode().map_err(Error::from)?;
    require_support_evidence_purchase_with_mode(c, purchases, company_id, mode).await
}

/// Mode-applied settle-existing fact for the evidence post-map:
/// `disabled` grants without consulting the port, otherwise the
/// port's raw facts decide through
/// [`support_evidence_settle_existing`].
pub async fn support_evidence_settle_allowed_with_observe<P: SupportEvidencePurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    observe: &dyn SupportPurchaseObservePort,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<bool, Error> {
    let facts = observed_facts(mode, "support.evidence", company_id, observe, || {
        purchases.purchased_access(c, company_id)
    })
    .await?;
    Ok(match facts {
        None => true,
        Some(facts) => support_evidence_settle_existing(mode, &facts),
    })
}

pub async fn support_evidence_settle_allowed_with_mode<P: SupportEvidencePurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<bool, Error> {
    support_evidence_settle_allowed_with_observe(c, purchases, &NoopSupportPurchaseObservePort, company_id, mode).await
}

/// Evidence gate-then-read composition mirroring the retained
/// `supportEvidence` adapter order: `support.evidence` history
/// gate → `support.tickets` history gate → landed
/// `read_evidence_ticket`. Either denial refuses before the
/// ticket SQL runs; a grant returns the read unchanged (`None`
/// when the ticket is absent in scope). The settle-existing
/// post-map stays the caller's (`support_evidence_settle_allowed_with_mode`).
pub async fn read_support_evidence_ticket_after_gates<E, T>(
    c: &mut PgConnection,
    evidence_purchases: &E,
    ticket_purchases: &T,
    scope: &crate::adapters::support_ticket_read::SupportReadScope,
    target_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<Option<serde_json::Value>, Error>
where
    E: SupportEvidencePurchasePort,
    T: SupportTicketPurchasePort,
{
    read_support_evidence_ticket_after_gates_with_observe(
        c,
        evidence_purchases,
        ticket_purchases,
        &NoopSupportPurchaseObservePort,
        scope,
        target_id,
        mode,
    )
    .await
}

/// Observe-emitting form of [`read_support_evidence_ticket_after_gates`]:
/// shadow observations emit in gate order (evidence, then tickets).
pub async fn read_support_evidence_ticket_after_gates_with_observe<E, T>(
    c: &mut PgConnection,
    evidence_purchases: &E,
    ticket_purchases: &T,
    observe: &dyn SupportPurchaseObservePort,
    scope: &crate::adapters::support_ticket_read::SupportReadScope,
    target_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<Option<serde_json::Value>, Error>
where
    E: SupportEvidencePurchasePort,
    T: SupportTicketPurchasePort,
{
    require_support_evidence_purchase_with_observe(
        c,
        evidence_purchases,
        observe,
        scope.company_id.as_str(),
        mode,
    )
    .await?;
    require_support_ticket_purchase_with_observe(
        c,
        ticket_purchases,
        observe,
        scope.company_id.as_str(),
        mode,
    )
    .await?;
    crate::adapters::support_ticket_read::read_evidence_ticket(c, scope, target_id).await
}

/// Purchased-access port for capability `support.incidents`.
pub trait SupportIncidentsPurchasePort: Sync {
    fn purchased_access<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError>;
}

impl<V: SupportIncidentsPurchasePort + ?Sized> SupportIncidentsPurchasePort for &V {
    fn purchased_access<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError> {
        (**self).purchased_access(c, company_id)
    }
}

/// Fail-loud default incidents purchase port. `disabled` mode
/// never consults it.
pub struct NoSupportIncidentsPurchasePort;

impl SupportIncidentsPurchasePort for NoSupportIncidentsPurchasePort {
    fn purchased_access<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError> {
        Box::pin(async move {
            Err(Error::from(BusinessError::new(
                FailureKind::Unavailable,
                "SUPPORT_INCIDENTS_PURCHASE_PORT_UNAVAILABLE",
                "The Support incidents purchase access is unavailable.",
            )))
        })
    }
}

/// Purchased-access port for capability `support.sla`.
pub trait SupportSlaPurchasePort: Sync {
    fn purchased_access<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError>;
}

impl<V: SupportSlaPurchasePort + ?Sized> SupportSlaPurchasePort for &V {
    fn purchased_access<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError> {
        (**self).purchased_access(c, company_id)
    }
}

/// Fail-loud default SLA purchase port. `disabled` mode never
/// consults it.
pub struct NoSupportSlaPurchasePort;

impl SupportSlaPurchasePort for NoSupportSlaPurchasePort {
    fn purchased_access<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError> {
        Box::pin(async move {
            Err(Error::from(BusinessError::new(
                FailureKind::Unavailable,
                "SUPPORT_SLA_PURCHASE_PORT_UNAVAILABLE",
                "The Support SLA purchase access is unavailable.",
            )))
        })
    }
}

/// Require the `support.incidents` history purchase under an
/// explicitly resolved mode.
pub async fn require_support_incidents_purchase_with_observe<P: SupportIncidentsPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    observe: &dyn SupportPurchaseObservePort,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<(), Error> {
    let facts = observed_facts(mode, "support.incidents", company_id, observe, || {
        purchases.purchased_access(c, company_id)
    })
    .await?;
    match facts {
        None => Ok(()),
        Some(facts) => support_incidents_purchase_decision(mode, &facts).map_err(Error::from),
    }
}

pub async fn require_support_incidents_purchase_with_mode<P: SupportIncidentsPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<(), Error> {
    require_support_incidents_purchase_with_observe(c, purchases, &NoopSupportPurchaseObservePort, company_id, mode).await
}

/// `requirePurchase("support.incidents")` with process-env mode.
pub async fn require_support_incidents_purchase<P: SupportIncidentsPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
) -> Result<(), Error> {
    let mode = support_package_enforcement_mode().map_err(Error::from)?;
    require_support_incidents_purchase_with_mode(c, purchases, company_id, mode).await
}

/// Require the `support.sla` history purchase under an
/// explicitly resolved mode.
pub async fn require_support_sla_purchase_with_observe<P: SupportSlaPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    observe: &dyn SupportPurchaseObservePort,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<(), Error> {
    let facts = observed_facts(mode, "support.sla", company_id, observe, || {
        purchases.purchased_access(c, company_id)
    })
    .await?;
    match facts {
        None => Ok(()),
        Some(facts) => support_sla_purchase_decision(mode, &facts).map_err(Error::from),
    }
}

pub async fn require_support_sla_purchase_with_mode<P: SupportSlaPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<(), Error> {
    require_support_sla_purchase_with_observe(c, purchases, &NoopSupportPurchaseObservePort, company_id, mode).await
}

/// `requirePurchase("support.sla")` with process-env mode.
pub async fn require_support_sla_purchase<P: SupportSlaPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
) -> Result<(), Error> {
    let mode = support_package_enforcement_mode().map_err(Error::from)?;
    require_support_sla_purchase_with_mode(c, purchases, company_id, mode).await
}

/// Require the `support.tickets` settle-existing purchase (TS
/// `supportTicketRecipients` gate) under an explicitly resolved
/// mode: `disabled` passes without consulting the port.
pub async fn require_support_recipients_settle_with_observe<P: SupportTicketPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    observe: &dyn SupportPurchaseObservePort,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<(), Error> {
    let facts = observed_facts(mode, "support.tickets", company_id, observe, || {
        purchases.purchased_access(c, company_id)
    })
    .await?;
    match facts {
        None => Ok(()),
        Some(facts) => support_recipients_settle_decision(mode, &facts).map_err(Error::from),
    }
}

pub async fn require_support_recipients_settle_with_mode<P: SupportTicketPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<(), Error> {
    require_support_recipients_settle_with_observe(c, purchases, &NoopSupportPurchaseObservePort, company_id, mode).await
}

/// Mode-applied SLA `can_ack` post-map over one raw count:
/// `disabled` returns the raw count without consulting the port.
pub async fn support_sla_can_ack_with_observe<P: SupportSlaPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    observe: &dyn SupportPurchaseObservePort,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
    raw_can_ack: i64,
) -> Result<i64, Error> {
    let facts = observed_facts(mode, "support.sla", company_id, observe, || {
        purchases.purchased_access(c, company_id)
    })
    .await?;
    Ok(match facts {
        None => raw_can_ack,
        Some(facts) => support_sla_can_ack(mode, &facts, raw_can_ack),
    })
}

pub async fn support_sla_can_ack_with_mode<P: SupportSlaPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
    raw_can_ack: i64,
) -> Result<i64, Error> {
    support_sla_can_ack_with_observe(c, purchases, &NoopSupportPurchaseObservePort, company_id, mode, raw_can_ack).await
}

/// Incident workspace gate-then-read mirroring TS
/// `incidentWorkspace` order: `support.incidents` history gate
/// first, then the landed workspace read (its SERIALIZABLE duty
/// stays the caller's transaction, as landed). The new-work
/// post-map (`canManage && newWork`, tickets list) stays the
/// caller's via [`support_incidents_new_work_allowed`].
pub async fn read_incident_workspace_after_purchase_gate<P: SupportIncidentsPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    scope: &crate::adapters::support_ticket_read::SupportReadScope,
    mode: SupportPackageEnforcementMode,
) -> Result<Vec<serde_json::Value>, Error> {
    read_incident_workspace_after_purchase_gate_with_observe(
        c,
        purchases,
        &NoopSupportPurchaseObservePort,
        scope,
        mode,
    )
    .await
}

/// Observe-emitting form of [`read_incident_workspace_after_purchase_gate`].
pub async fn read_incident_workspace_after_purchase_gate_with_observe<
    P: SupportIncidentsPurchasePort,
>(
    c: &mut PgConnection,
    purchases: &P,
    observe: &dyn SupportPurchaseObservePort,
    scope: &crate::adapters::support_ticket_read::SupportReadScope,
    mode: SupportPackageEnforcementMode,
) -> Result<Vec<serde_json::Value>, Error> {
    require_support_incidents_purchase_with_observe(c, purchases, observe, scope.company_id.as_str(), mode)
        .await?;
    crate::adapters::support_ticket_read::read_incident_workspace(c, scope).await
}

/// Recipients gate-then-read mirroring TS
/// `supportTicketRecipients`: `support.tickets` settle-existing
/// gate first, then the landed recipients read.
pub async fn read_ticket_recipients_after_settle_gate<P: SupportTicketPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    scope: &crate::adapters::support_ticket_read::SupportReadScope,
    ticket_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<Vec<crate::adapters::support_ticket_read::SupportRecipient>, Error> {
    read_ticket_recipients_after_settle_gate_with_observe(
        c,
        purchases,
        &NoopSupportPurchaseObservePort,
        scope,
        ticket_id,
        mode,
    )
    .await
}

/// Observe-emitting form of [`read_ticket_recipients_after_settle_gate`].
pub async fn read_ticket_recipients_after_settle_gate_with_observe<P: SupportTicketPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    observe: &dyn SupportPurchaseObservePort,
    scope: &crate::adapters::support_ticket_read::SupportReadScope,
    ticket_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<Vec<crate::adapters::support_ticket_read::SupportRecipient>, Error> {
    require_support_recipients_settle_with_observe(
        c,
        purchases,
        observe,
        scope.company_id.as_str(),
        mode,
    )
    .await?;
    crate::adapters::support_ticket_read::read_ticket_recipients(c, scope, ticket_id).await
}

/// Pure soft-history axis (`purchase(capability).history` after
/// mode forcing): `disabled`/`shadow` grant, `enforced` reads the
/// raw history decision. Soft sites map `false` to their empty
/// result instead of denying.
pub fn support_soft_history_allowed(
    mode: SupportPackageEnforcementMode,
    facts: &SupportTicketPurchaseFacts,
) -> bool {
    mode != SupportPackageEnforcementMode::Enforced || facts.history.allowed
}

/// Executive metric ids and their purchase capabilities (TS
/// `metricCapabilities` closed table).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SupportMetricId {
    OpenSupportTickets,
    OverdueSupportSla,
    ActiveSupportIncidents,
}

impl SupportMetricId {
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "open-support-tickets" => Some(Self::OpenSupportTickets),
            "overdue-support-sla" => Some(Self::OverdueSupportSla),
            "active-support-incidents" => Some(Self::ActiveSupportIncidents),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenSupportTickets => "open-support-tickets",
            Self::OverdueSupportSla => "overdue-support-sla",
            Self::ActiveSupportIncidents => "active-support-incidents",
        }
    }
}

/// Soft-history allowed for `support.tickets` under an explicitly
/// resolved mode: `disabled` grants without consulting the port,
/// otherwise the port's raw history axis decides.
pub async fn support_tickets_soft_history_allowed_with_observe<P: SupportTicketPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    observe: &dyn SupportPurchaseObservePort,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<bool, Error> {
    let facts = observed_facts(mode, "support.tickets", company_id, observe, || {
        purchases.purchased_access(c, company_id)
    })
    .await?;
    Ok(match facts {
        None => true,
        Some(facts) => support_soft_history_allowed(mode, &facts),
    })
}

pub async fn support_tickets_soft_history_allowed_with_mode<P: SupportTicketPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<bool, Error> {
    support_tickets_soft_history_allowed_with_observe(c, purchases, &NoopSupportPurchaseObservePort, company_id, mode).await
}

/// Soft-history allowed for `support.tickets` with the
/// process-env mode resolved at call time.
pub async fn support_tickets_soft_history_allowed<P: SupportTicketPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
) -> Result<bool, Error> {
    let mode = support_package_enforcement_mode().map_err(Error::from)?;
    support_tickets_soft_history_allowed_with_mode(c, purchases, company_id, mode).await
}

/// Soft-history allowed for `support.incidents` under an
/// explicitly resolved mode (calendar read2 / executive incident
/// search soft sites).
pub async fn support_incidents_soft_history_allowed_with_observe<P: SupportIncidentsPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    observe: &dyn SupportPurchaseObservePort,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<bool, Error> {
    let facts = observed_facts(mode, "support.incidents", company_id, observe, || {
        purchases.purchased_access(c, company_id)
    })
    .await?;
    Ok(match facts {
        None => true,
        Some(facts) => support_soft_history_allowed(mode, &facts),
    })
}

pub async fn support_incidents_soft_history_allowed_with_mode<P: SupportIncidentsPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<bool, Error> {
    support_incidents_soft_history_allowed_with_observe(c, purchases, &NoopSupportPurchaseObservePort, company_id, mode).await
}

/// Soft-history allowed for `support.incidents` with process-env mode.
pub async fn support_incidents_soft_history_allowed<P: SupportIncidentsPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
) -> Result<bool, Error> {
    let mode = support_package_enforcement_mode().map_err(Error::from)?;
    support_incidents_soft_history_allowed_with_mode(c, purchases, company_id, mode).await
}

/// Soft-history allowed for `support.sla` under an explicitly
/// resolved mode (executive overdue soft sites).
pub async fn support_sla_soft_history_allowed_with_observe<P: SupportSlaPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    observe: &dyn SupportPurchaseObservePort,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<bool, Error> {
    let facts = observed_facts(mode, "support.sla", company_id, observe, || {
        purchases.purchased_access(c, company_id)
    })
    .await?;
    Ok(match facts {
        None => true,
        Some(facts) => support_soft_history_allowed(mode, &facts),
    })
}

pub async fn support_sla_soft_history_allowed_with_mode<P: SupportSlaPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<bool, Error> {
    support_sla_soft_history_allowed_with_observe(c, purchases, &NoopSupportPurchaseObservePort, company_id, mode).await
}

/// Soft-history allowed for `support.sla` with process-env mode.
pub async fn support_sla_soft_history_allowed<P: SupportSlaPurchasePort>(
    c: &mut PgConnection,
    purchases: &P,
    company_id: &str,
) -> Result<bool, Error> {
    let mode = support_package_enforcement_mode().map_err(Error::from)?;
    support_sla_soft_history_allowed_with_mode(c, purchases, company_id, mode).await
}

pub struct SupportMetricPurchasePorts<'a, T, S, I> {
    pub ticket_purchases: &'a T,
    pub sla_purchases: &'a S,
    pub incident_purchases: &'a I,
}

/// Hard metric gate (`readExecutiveMetricProjection`:
/// `requirePurchase(metricCapabilities[id])`, history purpose)
/// dispatched over the three capability ports by closed metric id
/// under an explicitly resolved mode.
pub async fn require_support_metric_purchase_with_observe<
    T: SupportTicketPurchasePort,
    S: SupportSlaPurchasePort,
    I: SupportIncidentsPurchasePort,
>(
    c: &mut PgConnection,
    ports: &SupportMetricPurchasePorts<'_, T, S, I>,
    observe: &dyn SupportPurchaseObservePort,
    company_id: &str,
    metric: SupportMetricId,
    mode: SupportPackageEnforcementMode,
) -> Result<(), Error> {
    match metric {
        SupportMetricId::OpenSupportTickets => {
            require_support_ticket_purchase_with_observe(c, ports.ticket_purchases, observe, company_id, mode)
                .await
        }
        SupportMetricId::OverdueSupportSla => {
            require_support_sla_purchase_with_observe(c, ports.sla_purchases, observe, company_id, mode).await
        }
        SupportMetricId::ActiveSupportIncidents => {
            require_support_incidents_purchase_with_observe(c, ports.incident_purchases, observe, company_id, mode)
                .await
        }
    }
}

pub async fn require_support_metric_purchase_with_mode<
    T: SupportTicketPurchasePort,
    S: SupportSlaPurchasePort,
    I: SupportIncidentsPurchasePort,
>(
    c: &mut PgConnection,
    ticket_purchases: &T,
    sla_purchases: &S,
    incident_purchases: &I,
    company_id: &str,
    metric: SupportMetricId,
    mode: SupportPackageEnforcementMode,
) -> Result<(), Error> {
    require_support_metric_purchase_with_observe(
        c,
        &SupportMetricPurchasePorts {
            ticket_purchases,
            sla_purchases,
            incident_purchases,
        },
        &NoopSupportPurchaseObservePort,
        company_id,
        metric,
        mode,
    )
    .await
}

/// Soft metric history map (`supportMetricHistoryAccess`): the
/// mode-applied history allowance per closed metric id, in TS
/// table order. `disabled` grants all without consulting ports;
/// otherwise each capability port is consulted once in table
/// order and the first port failure propagates.
pub async fn support_metric_history_access_with_observe<
    T: SupportTicketPurchasePort,
    S: SupportSlaPurchasePort,
    I: SupportIncidentsPurchasePort,
>(
    c: &mut PgConnection,
    ticket_purchases: &T,
    sla_purchases: &S,
    incident_purchases: &I,
    observe: &dyn SupportPurchaseObservePort,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<[bool; 3], Error> {
    Ok([
        support_tickets_soft_history_allowed_with_observe(c, ticket_purchases, observe, company_id, mode)
            .await?,
        support_sla_soft_history_allowed_with_observe(c, sla_purchases, observe, company_id, mode).await?,
        support_incidents_soft_history_allowed_with_observe(c, incident_purchases, observe, company_id, mode)
            .await?,
    ])
}

pub async fn support_metric_history_access_with_mode<
    T: SupportTicketPurchasePort,
    S: SupportSlaPurchasePort,
    I: SupportIncidentsPurchasePort,
>(
    c: &mut PgConnection,
    ticket_purchases: &T,
    sla_purchases: &S,
    incident_purchases: &I,
    company_id: &str,
    mode: SupportPackageEnforcementMode,
) -> Result<[bool; 3], Error> {
    support_metric_history_access_with_observe(
        c,
        ticket_purchases,
        sla_purchases,
        incident_purchases,
        &NoopSupportPurchaseObservePort,
        company_id,
        mode,
    )
    .await
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::support_ticket_files_facts::{
        PgSupportTicketFilesFacts, SupportTicketFilesActor, SupportTicketSourceVisibilityPort,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn granted() -> SupportTicketPurchaseFacts {
        let decision = SupportTicketPurchaseDecision {
            allowed: true,
            code: SupportTicketPurchaseCode::Granted,
        };
        SupportTicketPurchaseFacts {
            new_work: decision,
            settle_existing: decision,
            history: decision,
            revision: "rev-1".into(),
        }
    }

    fn denied_history(code: SupportTicketPurchaseCode) -> SupportTicketPurchaseFacts {
        let mut facts = granted();
        facts.history = SupportTicketPurchaseDecision {
            allowed: false,
            code,
        };
        facts
    }

    struct StubPurchases {
        facts: SupportTicketPurchaseFacts,
        calls: AtomicUsize,
    }

    impl SupportTicketPurchasePort for StubPurchases {
        fn purchased_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _company_id: &'a str,
        ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(self.facts.clone())
            })
        }
    }

    struct StubVisibility {
        calls: AtomicUsize,
    }

    impl SupportTicketSourceVisibilityPort for StubVisibility {
        fn source_visible<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a SupportTicketFilesActor,
            _source: &'a crate::adapters::support_ticket_read::SupportSourceReference,
        ) -> PgWorkFuture<'a, bool, BusinessError> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(true)
            })
        }
    }

    #[test]
    fn mode_resolution_matches_retained_env_rules() {
        use SupportPackageEnforcementMode::*;
        assert_eq!(support_package_enforcement_mode_with(None, None), Ok(Disabled));
        assert_eq!(
            support_package_enforcement_mode_with(Some("disabled"), Some("production")),
            Ok(Disabled)
        );
        assert_eq!(
            support_package_enforcement_mode_with(Some("shadow"), Some("local")),
            Ok(Shadow)
        );
        assert_eq!(
            support_package_enforcement_mode_with(Some("enforced"), Some("local")),
            Ok(Enforced)
        );
        let invalid = support_package_enforcement_mode_with(Some("loud"), Some("local"))
            .unwrap_err();
        assert_eq!(invalid.code, "PACKAGE_ENFORCEMENT_CONFIGURATION");
        assert_eq!(invalid.kind, FailureKind::Unavailable);
        for mode_value in ["shadow", "enforced"] {
            let refused = support_package_enforcement_mode_with(Some(mode_value), Some("production"))
                .unwrap_err();
            assert_eq!(refused.code, "PACKAGE_ENFORCEMENT_ENVIRONMENT", "{mode_value}");
            assert_eq!(refused.kind, FailureKind::Unavailable);
        }
    }

    #[test]
    fn purchase_decision_matrix_matches_require_purchase() {
        use SupportPackageEnforcementMode::*;
        for code in [
            SupportTicketPurchaseCode::PackageRequired,
            SupportTicketPurchaseCode::PackageDraining,
            SupportTicketPurchaseCode::PackageInactive,
            SupportTicketPurchaseCode::DependencyRequired,
        ] {
            let facts = denied_history(code);
            // Disabled/shadow grant regardless of raw decisions.
            assert!(support_ticket_purchase_decision(Disabled, &facts).is_ok(), "{code:?}");
            assert!(support_ticket_purchase_decision(Shadow, &facts).is_ok(), "{code:?}");
            let error = support_ticket_purchase_decision(Enforced, &facts).unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden, "{code:?}");
            assert_eq!(error.code, code.as_str(), "{code:?}");
            assert_eq!(error.message, "This package does not permit the requested work.");
        }
        assert!(support_ticket_purchase_decision(Enforced, &granted()).is_ok());
    }

    fn actor() -> SupportTicketFilesActor {
        SupportTicketFilesActor {
            user_id: "owner-user".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            assignment_id: "a-owner".into(),
            role: "support_agent".into(),
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('person-owner','owner-user','company','Owner','TH','active',1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('eng-owner','person-owner','company','employee','salaried','active','2020-01-01',NULL,'Support','THB',1,'fixture',0,0);\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','owner-user','local:owner-user','person-owner','active','local',1);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind,scope_node_id) VALUES \
             ('a-owner','owner-user','support_agent','[\"support\"]','company',0,9007199254740991,1,'holding',NULL);\
             INSERT INTO support_tickets(id,company_id,branch_id,department_id,title,issue,owner_id,due_date,status,version,created_by,created_at,updated_at,source_kind,source_record_json) VALUES \
             ('ticket-general','company','branch-1','dept-1','General','Issue','owner-user','2999-01-01','open',3,'owner-user',1,1,'general',NULL);\
             INSERT INTO support_incidents(id,company_id,branch_id,department_id,title,impact,severity,owner_id,due_date,created_by,version,created_at,updated_at) VALUES \
             ('incident-1','company','branch-1','dept-1','Outage','Many users','high','owner-user','2027-01-01','owner-user',1,10,100)"
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn gate_denies_before_read_and_grants_through_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let visibility = StubVisibility {
                calls: AtomicUsize::new(0),
            };
            let facts = PgSupportTicketFilesFacts::new(&visibility);
            let actor = actor();

            // Enforced denial: gate refuses before any read SQL
            // (visibility stub untouched), with the closed code.
            let denied = StubPurchases {
                facts: denied_history(SupportTicketPurchaseCode::PackageDraining),
                calls: AtomicUsize::new(0),
            };
            let error = read_support_ticket_after_purchase_gate(
                &mut transaction,
                &denied,
                &facts,
                &actor,
                "ticket-general",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap_err();
            match error {
                Error::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PACKAGE_DRAINING");
                    assert_eq!(error.message, "This package does not permit the requested work.");
                }
                other => panic!("expected business refusal, got {other:?}"),
            }
            assert_eq!(denied.calls.load(Ordering::SeqCst), 1);
            assert_eq!(visibility.calls.load(Ordering::SeqCst), 0);

            // Disabled: gate passes without consulting the port
            // (fail-loud default stays silent), read unchanged.
            let read = read_support_ticket_after_purchase_gate(
                &mut transaction,
                &NoSupportTicketPurchasePort,
                &facts,
                &actor,
                "ticket-general",
                SupportPackageEnforcementMode::Disabled,
            )
            .await
            .unwrap()
            .expect("disabled gate admits the landed read");
            assert_eq!(read.version, 3);
            assert!(read.source_visible);

            // Enforced grant: port consulted once, read unchanged.
            let granted_port = StubPurchases {
                facts: granted(),
                calls: AtomicUsize::new(0),
            };
            let read = read_support_ticket_after_purchase_gate(
                &mut transaction,
                &granted_port,
                &facts,
                &actor,
                "ticket-general",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap()
            .expect("granted gate admits the landed read");
            assert_eq!(read.owner_id.as_deref(), Some("owner-user"));
            assert_eq!(granted_port.calls.load(Ordering::SeqCst), 1);

            // Shadow: raw denial still grants (mode forcing).
            let shadow_port = StubPurchases {
                facts: denied_history(SupportTicketPurchaseCode::PackageRequired),
                calls: AtomicUsize::new(0),
            };
            let read = read_support_ticket_after_purchase_gate(
                &mut transaction,
                &shadow_port,
                &facts,
                &actor,
                "ticket-general",
                SupportPackageEnforcementMode::Shadow,
            )
            .await
            .unwrap()
            .expect("shadow mode grants at the gate");
            assert_eq!(read.status, "open");
            assert_eq!(shadow_port.calls.load(Ordering::SeqCst), 1);

            // Fail-loud default under enforced: unavailable, and
            // still no read happened.
            let error = require_support_ticket_purchase_with_mode(
                &mut transaction,
                &NoSupportTicketPurchasePort,
                "company",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap_err();
            match error {
                Error::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "SUPPORT_TICKET_PURCHASE_PORT_UNAVAILABLE");
                }
                other => panic!("expected business unavailable, got {other:?}"),
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }
    impl SupportEvidencePurchasePort for StubPurchases {
        fn purchased_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _company_id: &'a str,
        ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(self.facts.clone())
            })
        }
    }

    #[test]
    fn evidence_settle_existing_matrix_matches_mode_forcing() {
        use SupportPackageEnforcementMode::*;
        let mut denied_settle = granted();
        denied_settle.settle_existing = SupportTicketPurchaseDecision {
            allowed: false,
            code: SupportTicketPurchaseCode::PackageRequired,
        };
        // Disabled/shadow grant the settle axis regardless.
        assert!(support_evidence_settle_existing(Disabled, &denied_settle));
        assert!(support_evidence_settle_existing(Shadow, &denied_settle));
        assert!(!support_evidence_settle_existing(Enforced, &denied_settle));
        assert!(support_evidence_settle_existing(Enforced, &granted()));
        // History decision is axis-identical to the ticket gate.
        assert!(support_evidence_purchase_decision(Shadow, &denied_history(
            SupportTicketPurchaseCode::PackageInactive
        ))
        .is_ok());
        let error = support_evidence_purchase_decision(
            Enforced,
            &denied_history(SupportTicketPurchaseCode::PackageInactive),
        )
        .unwrap_err();
        assert_eq!(error.code, "PACKAGE_INACTIVE");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn evidence_gates_deny_in_order_before_read_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let scope = crate::adapters::support_ticket_read::SupportReadScope {
                company_id: erpx_platform_shared_server::public::CompanyId::new("company")
                    .unwrap(),
                branch_id: Some("branch-1".into()),
                department_id: Some("dept-1".into()),
                user_id: "owner-user".into(),
                assignment_id: "a-owner".into(),
                role: "support_agent".into(),
                support_read: true,
                records_read: true,
                support_create: false,
                support_work: true,
                support_manage: false,
                commerce_read: false,
            };

            // Evidence-history denial fires first: ticket port and
            // read never run despite the ticket existing.
            let evidence_denied = StubPurchases {
                facts: denied_history(SupportTicketPurchaseCode::PackageRequired),
                calls: AtomicUsize::new(0),
            };
            let ticket_port = StubPurchases {
                facts: granted(),
                calls: AtomicUsize::new(0),
            };
            let error = read_support_evidence_ticket_after_gates(
                &mut transaction,
                &evidence_denied,
                &ticket_port,
                &scope,
                "ticket-general",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap_err();
            match error {
                Error::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PACKAGE_REQUIRED");
                }
                other => panic!("expected business refusal, got {other:?}"),
            }
            assert_eq!(evidence_denied.calls.load(Ordering::SeqCst), 1);
            assert_eq!(ticket_port.calls.load(Ordering::SeqCst), 0);

            // Tickets-history denial fires second, still pre-read.
            let evidence_granted = StubPurchases {
                facts: granted(),
                calls: AtomicUsize::new(0),
            };
            let ticket_denied = StubPurchases {
                facts: denied_history(SupportTicketPurchaseCode::DependencyRequired),
                calls: AtomicUsize::new(0),
            };
            let error = read_support_evidence_ticket_after_gates(
                &mut transaction,
                &evidence_granted,
                &ticket_denied,
                &scope,
                "ticket-general",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap_err();
            match error {
                Error::Business(error) => assert_eq!(error.code, "DEPENDENCY_REQUIRED"),
                other => panic!("expected business refusal, got {other:?}"),
            }
            assert_eq!(evidence_granted.calls.load(Ordering::SeqCst), 1);
            assert_eq!(ticket_denied.calls.load(Ordering::SeqCst), 1);

            // Both granted: landed evidence read unchanged.
            let row = read_support_evidence_ticket_after_gates(
                &mut transaction,
                &evidence_granted,
                &ticket_port,
                &scope,
                "ticket-general",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap()
            .expect("granted gates admit the landed read");
            assert_eq!(row["id"], "ticket-general");
            assert_eq!(row["owner_id"], "owner-user");

            // Disabled: fail-loud defaults stay silent, read runs.
            let row = read_support_evidence_ticket_after_gates(
                &mut transaction,
                &NoSupportEvidencePurchasePort,
                &NoSupportTicketPurchasePort,
                &scope,
                "ticket-general",
                SupportPackageEnforcementMode::Disabled,
            )
            .await
            .unwrap()
            .expect("disabled gates admit without ports");
            assert_eq!(row["id"], "ticket-general");

            // Settle-existing facts: enforced reads the raw axis,
            // shadow forces grant, disabled skips the port.
            let mut settle_denied = granted();
            settle_denied.settle_existing = SupportTicketPurchaseDecision {
                allowed: false,
                code: SupportTicketPurchaseCode::PackageRequired,
            };
            let settle_port = StubPurchases {
                facts: settle_denied,
                calls: AtomicUsize::new(0),
            };
            assert!(!support_evidence_settle_allowed_with_mode(
                &mut transaction,
                &settle_port,
                "company",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap());
            assert!(support_evidence_settle_allowed_with_mode(
                &mut transaction,
                &settle_port,
                "company",
                SupportPackageEnforcementMode::Shadow,
            )
            .await
            .unwrap());
            assert!(support_evidence_settle_allowed_with_mode(
                &mut transaction,
                &NoSupportEvidencePurchasePort,
                "company",
                SupportPackageEnforcementMode::Disabled,
            )
            .await
            .unwrap());
            assert_eq!(settle_port.calls.load(Ordering::SeqCst), 2);

            // Fail-loud evidence default under enforced.
            let error = require_support_evidence_purchase_with_mode(
                &mut transaction,
                &NoSupportEvidencePurchasePort,
                "company",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap_err();
            match error {
                Error::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "SUPPORT_EVIDENCE_PURCHASE_PORT_UNAVAILABLE");
                }
                other => panic!("expected business unavailable, got {other:?}"),
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }
    impl SupportIncidentsPurchasePort for StubPurchases {
        fn purchased_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _company_id: &'a str,
        ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(self.facts.clone())
            })
        }
    }

    impl SupportSlaPurchasePort for StubPurchases {
        fn purchased_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _company_id: &'a str,
        ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(self.facts.clone())
            })
        }
    }

    #[test]
    fn incidents_sla_recipients_and_new_work_matrices_match_require_purchase() {
        use SupportPackageEnforcementMode::*;
        // History gates share the ticket decision core.
        let denied = denied_history(SupportTicketPurchaseCode::PackageInactive);
        for decision in [
            support_incidents_purchase_decision(Enforced, &denied),
            support_sla_purchase_decision(Enforced, &denied),
        ] {
            let error = decision.unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "PACKAGE_INACTIVE");
            assert_eq!(error.message, "This package does not permit the requested work.");
        }
        assert!(support_incidents_purchase_decision(Shadow, &denied).is_ok());
        assert!(support_sla_purchase_decision(Disabled, &denied).is_ok());

        // Recipients settle denial carries the settle code.
        let mut settle_denied = granted();
        settle_denied.settle_existing = SupportTicketPurchaseDecision {
            allowed: false,
            code: SupportTicketPurchaseCode::DependencyRequired,
        };
        let error = support_recipients_settle_decision(Enforced, &settle_denied).unwrap_err();
        assert_eq!(error.code, "DEPENDENCY_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(support_recipients_settle_decision(Shadow, &settle_denied).is_ok());

        // New-work axis + SLA can_ack post-maps follow mode forcing.
        let mut new_work_denied = granted();
        new_work_denied.new_work = SupportTicketPurchaseDecision {
            allowed: false,
            code: SupportTicketPurchaseCode::PackageRequired,
        };
        assert!(!support_incidents_new_work_allowed(Enforced, &new_work_denied));
        assert!(support_incidents_new_work_allowed(Shadow, &new_work_denied));
        assert!(support_incidents_new_work_allowed(Disabled, &new_work_denied));
        assert_eq!(support_sla_can_ack(Enforced, &settle_denied, 3), 0);
        assert_eq!(support_sla_can_ack(Shadow, &settle_denied, 3), 3);
        assert_eq!(support_sla_can_ack(Enforced, &granted(), 3), 3);
    }

    #[tokio::test]
    async fn incidents_recipients_and_sla_gates_order_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let scope = crate::adapters::support_ticket_read::SupportReadScope {
                company_id: erpx_platform_shared_server::public::CompanyId::new("company")
                    .unwrap(),
                branch_id: Some("branch-1".into()),
                department_id: Some("dept-1".into()),
                user_id: "owner-user".into(),
                assignment_id: "a-owner".into(),
                role: "support_agent".into(),
                support_read: true,
                records_read: true,
                support_create: false,
                support_work: true,
                support_manage: false,
                commerce_read: false,
            };

            // Incidents denial fires before the workspace read.
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let denied = StubPurchases {
                facts: denied_history(SupportTicketPurchaseCode::PackageRequired),
                calls: AtomicUsize::new(0),
            };
            let error = read_incident_workspace_after_purchase_gate(
                &mut transaction,
                &denied,
                &scope,
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap_err();
            match error {
                Error::Business(error) => assert_eq!(error.code, "PACKAGE_REQUIRED"),
                other => panic!("expected business refusal, got {other:?}"),
            }
            assert_eq!(denied.calls.load(Ordering::SeqCst), 1);
            transaction.rollback().await.unwrap();

            // Granted incidents gate admits the landed read.
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let granted_port = StubPurchases {
                facts: granted(),
                calls: AtomicUsize::new(0),
            };
            let rows = read_incident_workspace_after_purchase_gate(
                &mut transaction,
                &granted_port,
                &scope,
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["id"], "incident-1");

            // Recipients settle denial: enforced settle-denied
            // facts refuse before the recipients read.
            let mut settle_denied = granted();
            settle_denied.settle_existing = SupportTicketPurchaseDecision {
                allowed: false,
                code: SupportTicketPurchaseCode::PackageDraining,
            };
            let settle_port = StubPurchases {
                facts: settle_denied.clone(),
                calls: AtomicUsize::new(0),
            };
            let error = read_ticket_recipients_after_settle_gate(
                &mut transaction,
                &settle_port,
                &scope,
                "ticket-general",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap_err();
            match error {
                Error::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PACKAGE_DRAINING");
                }
                other => panic!("expected business refusal, got {other:?}"),
            }
            // Granted settle admits the landed recipients read.
            let recipients = read_ticket_recipients_after_settle_gate(
                &mut transaction,
                &granted_port,
                &scope,
                "ticket-general",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap();
            assert!(recipients.iter().any(|r| r.id == "owner-user"));

            // SLA can_ack post-map over the wire: enforced settle
            // denial zeroes, shadow passes the raw count through.
            assert_eq!(
                support_sla_can_ack_with_mode(
                    &mut transaction,
                    &settle_port,
                    "company",
                    SupportPackageEnforcementMode::Enforced,
                    7,
                )
                .await
                .unwrap(),
                0
            );
            assert_eq!(
                support_sla_can_ack_with_mode(
                    &mut transaction,
                    &settle_port,
                    "company",
                    SupportPackageEnforcementMode::Shadow,
                    7,
                )
                .await
                .unwrap(),
                7
            );
            assert_eq!(
                support_sla_can_ack_with_mode(
                    &mut transaction,
                    &NoSupportSlaPurchasePort,
                    "company",
                    SupportPackageEnforcementMode::Disabled,
                    7,
                )
                .await
                .unwrap(),
                7
            );

            // Fail-loud defaults under enforced, both capabilities.
            for (label, result) in [
                (
                    "incidents",
                    require_support_incidents_purchase_with_mode(
                        &mut transaction,
                        &NoSupportIncidentsPurchasePort,
                        "company",
                        SupportPackageEnforcementMode::Enforced,
                    )
                    .await,
                ),
                (
                    "sla",
                    require_support_sla_purchase_with_mode(
                        &mut transaction,
                        &NoSupportSlaPurchasePort,
                        "company",
                        SupportPackageEnforcementMode::Enforced,
                    )
                    .await,
                ),
            ] {
                match result.unwrap_err() {
                    Error::Business(error) => {
                        assert_eq!(error.kind, FailureKind::Unavailable, "{label}");
                        assert!(
                            error.code.ends_with("_PURCHASE_PORT_UNAVAILABLE"),
                            "{label}: {}",
                            error.code
                        );
                    }
                    other => panic!("expected business unavailable, got {other:?}"),
                }
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[test]
    fn soft_history_axis_and_metric_ids_match_retained_tables() {
        use SupportPackageEnforcementMode::*;
        let denied = denied_history(SupportTicketPurchaseCode::PackageRequired);
        assert!(support_soft_history_allowed(Disabled, &denied));
        assert!(support_soft_history_allowed(Shadow, &denied));
        assert!(!support_soft_history_allowed(Enforced, &denied));
        assert!(support_soft_history_allowed(Enforced, &granted()));
        for (wire, metric) in [
            ("open-support-tickets", SupportMetricId::OpenSupportTickets),
            ("overdue-support-sla", SupportMetricId::OverdueSupportSla),
            ("active-support-incidents", SupportMetricId::ActiveSupportIncidents),
        ] {
            assert_eq!(SupportMetricId::from_wire(wire), Some(metric));
            assert_eq!(metric.as_str(), wire);
        }
        assert_eq!(SupportMetricId::from_wire("support.tickets"), None);
    }

    #[tokio::test]
    async fn soft_gates_empty_instead_of_denying_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let denied = StubPurchases {
                facts: denied_history(SupportTicketPurchaseCode::PackageRequired),
                calls: AtomicUsize::new(0),
            };
            // Enforced denied history: soft false per capability,
            // port consulted exactly once each.
            assert!(!support_tickets_soft_history_allowed_with_mode(
                &mut transaction,
                &denied,
                "company",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap());
            assert!(!support_incidents_soft_history_allowed_with_mode(
                &mut transaction,
                &denied,
                "company",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap());
            assert!(!support_sla_soft_history_allowed_with_mode(
                &mut transaction,
                &denied,
                "company",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap());
            assert_eq!(denied.calls.load(Ordering::SeqCst), 3);

            // Shadow forces the soft axis true despite raw denial.
            assert!(support_tickets_soft_history_allowed_with_mode(
                &mut transaction,
                &denied,
                "company",
                SupportPackageEnforcementMode::Shadow,
            )
            .await
            .unwrap());

            // Disabled: fail-loud defaults stay silent, all true.
            assert!(support_tickets_soft_history_allowed_with_mode(
                &mut transaction,
                &NoSupportTicketPurchasePort,
                "company",
                SupportPackageEnforcementMode::Disabled,
            )
            .await
            .unwrap());
            assert!(support_incidents_soft_history_allowed_with_mode(
                &mut transaction,
                &NoSupportIncidentsPurchasePort,
                "company",
                SupportPackageEnforcementMode::Disabled,
            )
            .await
            .unwrap());
            assert!(support_sla_soft_history_allowed_with_mode(
                &mut transaction,
                &NoSupportSlaPurchasePort,
                "company",
                SupportPackageEnforcementMode::Disabled,
            )
            .await
            .unwrap());

            // Metric hard gate dispatches per capability: sla
            // denial carries its code; tickets port untouched.
            let sla_denied = StubPurchases {
                facts: denied_history(SupportTicketPurchaseCode::PackageInactive),
                calls: AtomicUsize::new(0),
            };
            let error = require_support_metric_purchase_with_mode(
                &mut transaction,
                &denied,
                &sla_denied,
                &denied,
                "company",
                SupportMetricId::OverdueSupportSla,
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap_err();
            match error {
                Error::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PACKAGE_INACTIVE");
                }
                other => panic!("expected business refusal, got {other:?}"),
            }
            assert_eq!(sla_denied.calls.load(Ordering::SeqCst), 1);

            // Metric soft map in table order [tickets, sla, incidents].
            let map = support_metric_history_access_with_mode(
                &mut transaction,
                &StubPurchases {
                    facts: granted(),
                    calls: AtomicUsize::new(0),
                },
                &sla_denied,
                &StubPurchases {
                    facts: granted(),
                    calls: AtomicUsize::new(0),
                },
                "company",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap();
            assert_eq!(map, [true, false, true]);
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[test]
    fn shadow_observations_carry_exact_retained_shape() {
        use SupportPackageEnforcementMode::*;
        let mut facts = granted();
        facts.new_work = SupportTicketPurchaseDecision {
            allowed: false,
            code: SupportTicketPurchaseCode::PackageRequired,
        };
        facts.settle_existing = SupportTicketPurchaseDecision {
            allowed: false,
            code: SupportTicketPurchaseCode::PackageDraining,
        };
        facts.history = SupportTicketPurchaseDecision {
            allowed: false,
            code: SupportTicketPurchaseCode::DependencyRequired,
        };
        let records = support_purchase_observations(Shadow, "support.tickets", "company", &facts);
        assert_eq!(records.len(), 3);
        assert_eq!(
            records
                .iter()
                .map(|r| (r.purpose, r.code.as_str()))
                .collect::<Vec<_>>(),
            [
                ("new-work", "PACKAGE_REQUIRED"),
                ("settle-existing", "PACKAGE_DRAINING"),
                ("history", "DEPENDENCY_REQUIRED"),
            ]
        );
        assert!(records.iter().all(|r| r.event == "commercial.purchase.shadow" && r.phase == "read"));
        assert!(records.iter().all(|r| r.capability == "support.tickets" && r.company_id == "company"));
        assert!(records.iter().all(|r| r.purchase_revision == "rev-1"));
        assert_eq!(
            records[0].to_value(),
            serde_json::json!({
                "event": "commercial.purchase.shadow",
                "phase": "read",
                "companyId": "company",
                "capability": "support.tickets",
                "purpose": "new-work",
                "code": "PACKAGE_REQUIRED",
                "purchaseRevision": "rev-1",
            })
        );
        // Non-shadow modes emit nothing, whatever the facts.
        assert!(support_purchase_observations(Enforced, "support.tickets", "company", &facts).is_empty());
        assert!(support_purchase_observations(Disabled, "support.tickets", "company", &facts).is_empty());
    }

    #[tokio::test]
    async fn shadow_observations_emit_without_changing_outcomes_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let sink = CollectingSupportPurchaseObservePort::new();

            // Shadow ticket gate: emits 3 records, still grants.
            let denied_history = StubPurchases {
                facts: denied_history(SupportTicketPurchaseCode::PackageRequired),
                calls: AtomicUsize::new(0),
            };
            require_support_ticket_purchase_with_observe(
                &mut transaction,
                &denied_history,
                &sink,
                "company",
                SupportPackageEnforcementMode::Shadow,
            )
            .await
            .unwrap();
            assert_eq!(sink.len(), 3);
            assert_eq!(sink.records()[2].purpose, "history");
            assert_eq!(sink.records()[2].code.as_str(), "PACKAGE_REQUIRED");

            // Enforced denial emits nothing and still denies.
            sink.records.lock().unwrap().clear();
            let error = require_support_ticket_purchase_with_observe(
                &mut transaction,
                &denied_history,
                &sink,
                "company",
                SupportPackageEnforcementMode::Enforced,
            )
            .await
            .unwrap_err();
            match error {
                Error::Business(error) => assert_eq!(error.code, "PACKAGE_REQUIRED"),
                other => panic!("expected business refusal, got {other:?}"),
            }
            assert!(sink.is_empty(), "enforced emits no shadow records");

            // Disabled: no port consultation, no records.
            let before = denied_history.calls.load(Ordering::SeqCst);
            require_support_ticket_purchase_with_observe(
                &mut transaction,
                &denied_history,
                &sink,
                "company",
                SupportPackageEnforcementMode::Disabled,
            )
            .await
            .unwrap();
            assert!(sink.is_empty());
            assert_eq!(denied_history.calls.load(Ordering::SeqCst), before);

            // Soft shadow path emits for its capability too.
            assert!(support_tickets_soft_history_allowed_with_observe(
                &mut transaction,
                &denied_history,
                &sink,
                "company",
                SupportPackageEnforcementMode::Shadow,
            )
            .await
            .unwrap());
            assert_eq!(sink.len(), 3);
            assert!(sink.records().iter().all(|r| r.capability == "support.tickets"));
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
