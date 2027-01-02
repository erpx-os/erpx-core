use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;

pub const CHANGED_CODE: &str = "TALENT_FILE_READ_CHANGED";
pub const TX_REQUIRED_CODE: &str = "TALENT_FILE_READ_TRANSACTION_REQUIRED";
pub const ATTACHMENT_CHANGED_CODE: &str = "ATTACHMENT_FILE_READ_CHANGED";
pub const NOT_AVAILABLE_CODE: &str = "ATTACHMENT_NOT_AVAILABLE";
pub const FILE_UNAVAILABLE_CODE: &str = "FILE_UNAVAILABLE";

pub type PortFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TalentTarget {
    Candidate,
    Offer,
}

impl TalentTarget {
    pub fn from_type(value: &str) -> Option<Self> {
        match value {
            "talent_candidate" => Some(Self::Candidate),
            "talent_offer" => Some(Self::Offer),
            _ => None,
        }
    }

    pub fn type_str(self) -> &'static str {
        match self {
            Self::Candidate => "talent_candidate",
            Self::Offer => "talent_offer",
        }
    }

    pub fn image_kind(self) -> &'static str {
        match self {
            Self::Candidate => "talent_rd_attachment_read_candidate",
            Self::Offer => "talent_rd_attachment_read_offer",
        }
    }
}

pub fn is_talent_target(value: &str) -> bool {
    TalentTarget::from_type(value).is_some()
}

fn token(value: &str) -> bool {
    !value.is_empty() && !value.chars().any(char::is_control)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Route {
    pub set_id: String,
    pub target: TalentTarget,
    pub target_id: String,
    pub purpose_key: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
}

impl Route {
    pub fn new(
        set_id: String,
        target: TalentTarget,
        target_id: String,
        purpose_key: String,
        component_kind: String,
        component_ref: Option<String>,
    ) -> Result<Self, LeaseError> {
        if !token(&set_id)
            || !token(&target_id)
            || !token(&purpose_key)
            || !token(&component_kind)
            || component_ref.as_deref().is_some_and(|v| !token(v))
        {
            return Err(LeaseError::Changed);
        }
        Ok(Self {
            set_id,
            target,
            target_id,
            purpose_key,
            component_kind,
            component_ref,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Source {
    pub route: Route,
    pub witness: String,
}

impl Source {
    pub fn new(route: Route, witness: String) -> Result<Self, LeaseError> {
        if !token(&witness) {
            return Err(LeaseError::Changed);
        }
        Ok(Self { route, witness })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActorRef {
    pub company_id: String,
    pub user_id: String,
}

impl ActorRef {
    pub fn new(company_id: String, user_id: String) -> Result<Self, LeaseError> {
        if !token(&company_id) || !token(&user_id) {
            return Err(LeaseError::Changed);
        }
        Ok(Self {
            company_id,
            user_id,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActorIdentity(pub String);

impl ActorIdentity {
    pub fn new(value: String) -> Result<Self, LeaseError> {
        if !token(&value) {
            return Err(LeaseError::Changed);
        }
        Ok(Self(value))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Image(pub String);

impl Image {
    pub fn new(value: String) -> Result<Self, LeaseError> {
        if !token(&value) {
            return Err(LeaseError::Changed);
        }
        Ok(Self(value))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeniedAudit {
    pub id: String,
    pub reason: String,
    pub witness: String,
}

impl DeniedAudit {
    pub fn new(id: String, reason: String, witness: String) -> Result<Self, LeaseError> {
        if !token(&id) || !token(&reason) || !token(&witness) {
            return Err(LeaseError::Changed);
        }
        Ok(Self {
            id,
            reason,
            witness,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadDenial {
    pub status: u16,
    pub code: String,
}

impl ReadDenial {
    pub fn new(status: u16, code: String) -> Result<Self, LeaseError> {
        if !token(&code) {
            return Err(LeaseError::Changed);
        }
        Ok(Self { status, code })
    }

    pub fn qualifies(&self) -> bool {
        self.status == 403
            || self.status == 404
            || (self.status == 423 && self.code == NOT_AVAILABLE_CODE)
            || (self.status == 503 && self.code == FILE_UNAVAILABLE_CODE)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReadFault {
    Denial(ReadDenial),
    Failure(BusinessError),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LeaseError {
    Changed,
    TransactionRequired,
    Rethrow(ReadDenial),
    Failure(BusinessError),
}

impl LeaseError {
    pub const fn changed_error() -> BusinessError {
        BusinessError::new(
            FailureKind::Conflict,
            CHANGED_CODE,
            "The original Recruitment evidence, candidate privacy or accepted hire source or current account changed during its private read.",
        )
    }

    pub const fn transaction_required_error() -> BusinessError {
        BusinessError::new(
            FailureKind::Unavailable,
            TX_REQUIRED_CODE,
            "Private Recruitment bytes require their complete fresh source-leased read transaction.",
        )
    }

    pub fn business(&self) -> Option<BusinessError> {
        match self {
            Self::Changed => Some(Self::changed_error()),
            Self::TransactionRequired => Some(Self::transaction_required_error()),
            Self::Failure(e) => Some(e.clone()),
            Self::Rethrow(_) => None,
        }
    }
}

impl From<BusinessError> for LeaseError {
    fn from(value: BusinessError) -> Self {
        Self::Failure(value)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LeaseOutcome {
    Released(Vec<u8>),
    Denied(ReadDenial),
}

pub fn assert_route(selected: &Route, actual: Option<&Route>) -> Result<(), LeaseError> {
    match actual {
        Some(actual) if actual == selected => Ok(()),
        _ => Err(LeaseError::Changed),
    }
}

pub fn single_new_denial(
    checkpoint: &HashSet<String>,
    audits: &[DeniedAudit],
    denial: &ReadDenial,
) -> Option<DeniedAudit> {
    if !denial.qualifies() {
        return None;
    }
    let fresh: Vec<&DeniedAudit> = audits
        .iter()
        .filter(|audit| !checkpoint.contains(&audit.id))
        .collect();
    match fresh.as_slice() {
        [only] if only.reason == denial.code => Some((*only).clone()),
        _ => None,
    }
}

pub fn denial_authority_matches(captured: Option<&str>, fresh: Option<&str>) -> bool {
    match (captured, fresh) {
        (Some(a), Some(b)) => token(a) && a == b,
        _ => false,
    }
}

pub fn assert_unchanged(
    source: &Source,
    after: Option<&Source>,
    image_before: Option<&Image>,
    image_after: Option<&Image>,
) -> Result<(), LeaseError> {
    let after = after.ok_or(LeaseError::Changed)?;
    assert_route(&source.route, Some(&after.route))?;
    if after.witness != source.witness || image_after != image_before {
        return Err(LeaseError::Changed);
    }
    Ok(())
}

pub trait AttachmentLeasePort: Send + Sync {
    fn is_transactional(&self) -> bool;
    fn lock_purchase_first<'a>(&'a self, actor: &'a ActorRef) -> PortFuture<'a, ()>;
    fn lock_settlement<'a>(&'a self) -> PortFuture<'a, ()>;
    fn lock_sources_batch<'a>(&'a self) -> PortFuture<'a, ()>;
    fn lock_queued_authority<'a>(&'a self) -> PortFuture<'a, ()>;
    fn lock_scheduled<'a>(&'a self) -> PortFuture<'a, ()>;
    fn lock_purchase_rest<'a>(&'a self) -> PortFuture<'a, ()>;
    fn read_source<'a>(
        &'a self,
        actor: &'a ActorRef,
        link_id: &'a str,
    ) -> PortFuture<'a, Option<Source>>;
    fn read_image<'a>(
        &'a self,
        actor: &'a ActorRef,
        target: TalentTarget,
        target_id: &'a str,
    ) -> PortFuture<'a, Option<Image>>;
    fn actor_scope_exists<'a>(&'a self, actor: &'a ActorRef) -> PortFuture<'a, bool>;
    fn denial_authority_witness<'a>(
        &'a self,
        actor: &'a ActorRef,
    ) -> PortFuture<'a, Option<String>>;
    fn denied_audits<'a>(
        &'a self,
        actor: &'a ActorRef,
        link_id: &'a str,
    ) -> PortFuture<'a, Vec<DeniedAudit>>;
    fn flush_effects<'a>(&'a self) -> PortFuture<'a, ()>;
    fn require_reader_current<'a>(&'a self, actor: &'a ActorRef) -> PortFuture<'a, ()>;
    fn authorize_source<'a>(&'a self, source: &'a Source) -> PortFuture<'a, ()>;
    fn actor_identity_now<'a>(&'a self) -> PortFuture<'a, ActorIdentity>;
    fn read_bytes<'a>(
        &'a self,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, ReadFault>> + Send + 'a>>;
}

struct Checks<'a> {
    initially_current: bool,
    captured_witness: Option<&'a str>,
    authorize: bool,
    denial: bool,
}

async fn revalidate<P: AttachmentLeasePort>(
    port: &P,
    actor: &ActorRef,
    identity: &ActorIdentity,
    link_id: &str,
    source: &Source,
    image_before: Option<&Image>,
    checks: Checks<'_>,
) -> Result<(), LeaseError> {
    if port.actor_identity_now().await? != *identity {
        return Err(LeaseError::Changed);
    }
    if checks.denial && !checks.initially_current {
        let fresh = port.denial_authority_witness(actor).await?;
        if !denial_authority_matches(checks.captured_witness, fresh.as_deref()) {
            return Err(LeaseError::Changed);
        }
    } else {
        match port.require_reader_current(actor).await {
            Ok(()) => {}
            Err(e) if e.code == ATTACHMENT_CHANGED_CODE => return Err(LeaseError::Changed),
            Err(e) => return Err(LeaseError::Failure(e)),
        }
    }
    if checks.authorize {
        port.authorize_source(source).await?;
    }
    let after = port.read_source(actor, link_id).await?;
    let after_ref = after.as_ref();
    match after_ref {
        Some(a) if a.witness == source.witness && a.route == source.route => {}
        _ => return Err(LeaseError::Changed),
    }
    let image_after = port
        .read_image(actor, source.route.target, &source.route.target_id)
        .await?;
    assert_unchanged(source, after_ref, image_before, image_after.as_ref())
}

pub async fn run_attachment_lease<P: AttachmentLeasePort>(
    port: &P,
    actor: &ActorRef,
    identity: &ActorIdentity,
    link_id: &str,
    selected: &Route,
) -> Result<LeaseOutcome, LeaseError> {
    if !port.is_transactional() {
        return Err(LeaseError::TransactionRequired);
    }
    port.lock_purchase_first(actor).await?;
    port.lock_settlement().await?;
    port.lock_sources_batch().await?;
    port.lock_queued_authority().await?;
    port.lock_scheduled().await?;
    port.lock_purchase_rest().await?;
    let source = port.read_source(actor, link_id).await?;
    assert_route(selected, source.as_ref().map(|s| &s.route))?;
    let source = source.ok_or(LeaseError::Changed)?;
    let before = port
        .read_image(actor, source.route.target, &source.route.target_id)
        .await?;
    let initially_current = port.actor_scope_exists(actor).await?;
    let captured_witness = if initially_current {
        None
    } else {
        port.denial_authority_witness(actor).await?
    };
    let checkpoint: HashSet<String> = port
        .denied_audits(actor, link_id)
        .await?
        .into_iter()
        .map(|audit| audit.id)
        .collect();
    match port.read_bytes().await {
        Ok(bytes) => {
            if before.is_none() {
                return Err(LeaseError::Changed);
            }
            port.flush_effects().await?;
            revalidate(
                port,
                actor,
                identity,
                link_id,
                &source,
                before.as_ref(),
                Checks {
                    initially_current,
                    captured_witness: captured_witness.as_deref(),
                    authorize: true,
                    denial: false,
                },
            )
            .await?;
            Ok(LeaseOutcome::Released(bytes))
        }
        Err(ReadFault::Failure(e)) => Err(LeaseError::Failure(e)),
        Err(ReadFault::Denial(denial)) => {
            if !denial.qualifies() {
                return Err(LeaseError::Rethrow(denial));
            }
            let audits = port.denied_audits(actor, link_id).await?;
            let only = single_new_denial(&checkpoint, &audits, &denial)
                .ok_or_else(|| LeaseError::Rethrow(denial.clone()))?;
            port.flush_effects().await?;
            revalidate(
                port,
                actor,
                identity,
                link_id,
                &source,
                before.as_ref(),
                Checks {
                    initially_current,
                    captured_witness: captured_witness.as_deref(),
                    authorize: false,
                    denial: true,
                },
            )
            .await?;
            let again = port.denied_audits(actor, link_id).await?;
            let witness_ok = again
                .iter()
                .find(|audit| audit.id == only.id)
                .is_some_and(|audit| audit.witness == only.witness);
            if !witness_ok {
                return Err(LeaseError::Changed);
            }
            Ok(LeaseOutcome::Denied(denial))
        }
    }
}
