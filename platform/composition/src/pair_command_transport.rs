use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use erpx_identity_access_server::public::field_sharing::{
    CommandEnvelope, CommandIntent, CommandReceipt, FieldSharingError, FieldSharingKey,
    PairCommandRepository, PairCommandTransport, PairDirection, PairFuture, PgFieldSharing,
    ProjectedField, ReceiptOutcome, TransportReply, admit_field_write, admits,
    command_payload_hash, cross_company_forbidden, decide_field_sharing, field_not_registered,
    field_write_denied, fingerprint_mismatch, project_publication, transport_command_not_found,
    transport_invalid,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, RecordId};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const INSTALLATION_ID_HEADER: &str = "x-erpx-installation-id";
pub const INSTALLATION_FINGERPRINT_HEADER: &str = "x-erpx-installation-fingerprint";
pub const INSTALLATION_PUBLIC_KEY_HEADER: &str = "x-erpx-installation-public-key";
const BODY_LIMIT: usize = 128_000;

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or(0)
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAIR_TRANSPORT_UNAVAILABLE",
        "The peer installation did not answer.",
    )
}

fn destination_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAIR_DESTINATION_UNAVAILABLE",
        "The destination installation is unavailable.",
    )
}

fn pair_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "INSTALLATION_PAIR_NOT_FOUND",
        "Installation pair not found for this Company.",
    )
}

fn sender_unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PAIR_SENDER_UNAUTHENTICATED",
        "The sending installation is not authenticated for this pair.",
    )
}

fn hex64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn business(error: FieldSharingError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => destination_unavailable(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairInstallationIdentity {
    pub installation_id: String,
    pub fingerprint: String,
    pub public_key: String,
}

#[cfg(feature = "private-field-api")]
impl PairInstallationIdentity {
    pub fn from_local(
        identity: &crate::private_development_api::LocalInstallationIdentity,
    ) -> Self {
        Self {
            installation_id: identity.installation_id().to_owned(),
            fingerprint: identity.fingerprint().to_owned(),
            public_key: identity.public_key().to_owned(),
        }
    }
}

impl PairInstallationIdentity {
    fn headers(&self) -> Vec<(String, String)> {
        vec![
            (
                INSTALLATION_ID_HEADER.to_owned(),
                self.installation_id.clone(),
            ),
            (
                INSTALLATION_FINGERPRINT_HEADER.to_owned(),
                self.fingerprint.clone(),
            ),
            (
                INSTALLATION_PUBLIC_KEY_HEADER.to_owned(),
                self.public_key.clone(),
            ),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairSenderIdentity {
    pub installation_id: String,
    pub fingerprint: String,
    pub public_key: Option<String>,
}

fn single_header(headers: &HeaderMap, name: &str) -> Option<String> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    first.to_str().ok().map(ToOwned::to_owned)
}

impl PairSenderIdentity {
    pub fn from_headers(headers: &HeaderMap) -> Result<Self, BusinessError> {
        Ok(Self {
            installation_id: single_header(headers, INSTALLATION_ID_HEADER)
                .filter(|value| !value.is_empty())
                .ok_or_else(sender_unauthenticated)?,
            fingerprint: single_header(headers, INSTALLATION_FINGERPRINT_HEADER)
                .filter(|value| !value.is_empty())
                .ok_or_else(sender_unauthenticated)?,
            public_key: single_header(headers, INSTALLATION_PUBLIC_KEY_HEADER),
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairCommandFieldWire {
    pub app_id: String,
    pub module_id: String,
    pub record_type: String,
    pub field_id: String,
    pub value: i64,
    pub masked: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairCommandEnvelopeWire {
    pub command_id: String,
    pub pair_id: String,
    pub company_id: String,
    pub package_id: String,
    pub kind: String,
    pub purpose: String,
    pub payload_hash: String,
    pub grant_revision: String,
    pub prepared_at: i64,
    pub fields: Vec<PairCommandFieldWire>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairCommandReceiptWire {
    pub command_id: String,
    pub pair_id: String,
    pub package_id: String,
    pub kind: String,
    pub payload_hash: String,
    pub outcome: String,
    pub reason: Option<String>,
    pub recorded_at: i64,
    pub checked_at: i64,
}

pub fn envelope_wire(envelope: &CommandEnvelope) -> PairCommandEnvelopeWire {
    PairCommandEnvelopeWire {
        command_id: envelope.command_id.clone(),
        pair_id: envelope.pair_id.as_str().to_owned(),
        company_id: envelope.company_id.as_str().to_owned(),
        package_id: envelope.package_id.clone(),
        kind: envelope.kind.clone(),
        purpose: envelope.purpose.clone(),
        payload_hash: envelope.payload_hash.clone(),
        grant_revision: envelope.grant_revision.clone(),
        prepared_at: envelope.prepared_at,
        fields: envelope
            .fields
            .iter()
            .map(|field| PairCommandFieldWire {
                app_id: field.key.app_id.clone(),
                module_id: field.key.module_id.clone(),
                record_type: field.key.record_type.clone(),
                field_id: field.key.field_id.clone(),
                value: field.value,
                masked: field.masked,
            })
            .collect(),
    }
}

pub fn envelope_from_wire(
    wire: &PairCommandEnvelopeWire,
) -> Result<CommandEnvelope, BusinessError> {
    Ok(CommandEnvelope {
        command_id: wire.command_id.clone(),
        pair_id: RecordId::new(wire.pair_id.clone()).map_err(|_| transport_invalid())?,
        company_id: CompanyId::new(wire.company_id.clone()).map_err(|_| transport_invalid())?,
        package_id: wire.package_id.clone(),
        kind: wire.kind.clone(),
        purpose: wire.purpose.clone(),
        payload_hash: wire.payload_hash.clone(),
        grant_revision: wire.grant_revision.clone(),
        prepared_at: wire.prepared_at,
        fields: wire
            .fields
            .iter()
            .map(|field| ProjectedField {
                key: FieldSharingKey {
                    app_id: field.app_id.clone(),
                    module_id: field.module_id.clone(),
                    record_type: field.record_type.clone(),
                    field_id: field.field_id.clone(),
                },
                value: field.value,
                masked: field.masked,
            })
            .collect(),
    })
}

pub fn receipt_wire(receipt: &CommandReceipt) -> PairCommandReceiptWire {
    PairCommandReceiptWire {
        command_id: receipt.command_id.clone(),
        pair_id: receipt.pair_id.as_str().to_owned(),
        package_id: receipt.package_id.clone(),
        kind: receipt.kind.clone(),
        payload_hash: receipt.payload_hash.clone(),
        outcome: receipt.outcome.as_str().to_owned(),
        reason: receipt.reason.clone(),
        recorded_at: receipt.recorded_at,
        checked_at: receipt.checked_at,
    }
}

pub fn receipt_from_wire(wire: &PairCommandReceiptWire) -> Result<CommandReceipt, BusinessError> {
    Ok(CommandReceipt {
        command_id: wire.command_id.clone(),
        pair_id: RecordId::new(wire.pair_id.clone()).map_err(|_| transport_invalid())?,
        package_id: wire.package_id.clone(),
        kind: wire.kind.clone(),
        payload_hash: wire.payload_hash.clone(),
        outcome: ReceiptOutcome::parse(&wire.outcome).ok_or_else(transport_invalid)?,
        reason: wire.reason.clone(),
        recorded_at: wire.recorded_at,
        checked_at: wire.checked_at,
    })
}

pub type PairOwnerFuture<'a> =
    Pin<Box<dyn Future<Output = (ReceiptOutcome, Option<String>)> + Send + 'a>>;

pub trait PairCommandOwner: Send + Sync {
    fn execute<'a>(&'a self, envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a>;
}

pub struct DeniedPairCommandOwner;

impl PairCommandOwner for DeniedPairCommandOwner {
    fn execute<'a>(&'a self, _envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
        Box::pin(async {
            (
                ReceiptOutcome::Denied,
                Some("PAIR_DESTINATION_OWNER_NOT_CONFIGURED".to_owned()),
            )
        })
    }
}

fn authenticate_sender(
    pair: &erpx_identity_access_server::public::field_sharing::InstallationPair,
    sender: &PairSenderIdentity,
    local: Option<&PairInstallationIdentity>,
) -> Result<(), BusinessError> {
    if !hex64(&sender.fingerprint) {
        return Err(sender_unauthenticated());
    }
    if sender
        .public_key
        .as_deref()
        .is_some_and(|value| !hex64(value))
    {
        return Err(sender_unauthenticated());
    }
    let is_initiator = sender.installation_id == pair.initiator_installation_id.as_str();
    let is_peer = sender.installation_id == pair.peer_installation_id.as_str();
    if !is_initiator && !is_peer {
        return Err(sender_unauthenticated());
    }
    if is_peer && sender.fingerprint != pair.peer_fingerprint {
        return Err(fingerprint_mismatch());
    }
    if let Some(local) = local {
        if sender.installation_id == local.installation_id {
            return Err(sender_unauthenticated());
        }
        let local_is_peer = local.installation_id == pair.peer_installation_id.as_str();
        let local_is_initiator = local.installation_id == pair.initiator_installation_id.as_str();
        if !local_is_peer && !local_is_initiator {
            return Err(sender_unauthenticated());
        }
        if local_is_peer && local.fingerprint != pair.peer_fingerprint {
            return Err(sender_unauthenticated());
        }
    }
    Ok(())
}

async fn destination_gate<R>(
    repo: &mut R,
    pair: &erpx_identity_access_server::public::field_sharing::InstallationPair,
    envelope: &CommandEnvelope,
    now: i64,
) -> Result<(), FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
{
    if envelope.company_id != pair.company_id
        || pair.initiator_company_id != pair.company_id
        || pair.peer_company_id != pair.company_id
    {
        return Err(cross_company_forbidden().into());
    }
    if envelope.grant_revision != pair.grant_revision {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "FIELD_SHARING_POLICY_STALE",
            "This field sharing policy is not at the current grant revision.",
        )
        .into());
    }
    let grants = repo.load_app_grants(pair.id.as_str()).await?;
    admits(pair, &grants, &envelope.package_id, PairDirection::Transact)?;
    let registry = repo
        .load_publication_registry(pair.id.as_str())
        .await?
        .ok_or_else(field_not_registered)?;
    let input_fields: Vec<(FieldSharingKey, i64)> = envelope
        .fields
        .iter()
        .map(|field| (field.key.clone(), field.value))
        .collect();
    let projected = project_publication(pair, &registry, &envelope.purpose, now, &input_fields)?;
    if projected != envelope.fields {
        return Err(field_not_registered().into());
    }
    let recomputed = command_payload_hash(
        &pair.id,
        &envelope.package_id,
        &envelope.kind,
        &envelope.purpose,
        &envelope.fields,
    )?;
    if recomputed != envelope.payload_hash {
        return Err(transport_invalid().into());
    }
    let policies = repo.load_policies(pair.id.as_str()).await?;
    let access_grants = repo.load_field_access(pair.id.as_str()).await?;
    for field in &envelope.fields {
        decide_field_sharing(
            pair,
            &policies,
            &field.key,
            &envelope.purpose,
            &pair.grant_revision,
            now,
        )?;
        let policy = policies
            .iter()
            .find(|row| row.pair_id == pair.id && row.key() == field.key)
            .ok_or_else(field_not_registered)?;
        let access = access_grants
            .iter()
            .find(|grant| grant.key == field.key)
            .map(|grant| &grant.access)
            .ok_or_else(field_write_denied)?;
        admit_field_write(pair, policy, access, field.value, &pair.grant_revision, now)?;
    }
    Ok(())
}

pub async fn execute_pair_command_destination<R>(
    repo: &mut R,
    owner: &dyn PairCommandOwner,
    sender: &PairSenderIdentity,
    local: Option<&PairInstallationIdentity>,
    pair_id: &str,
    envelope: &CommandEnvelope,
    now: i64,
) -> Result<CommandReceipt, FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
{
    envelope.validate()?;
    if envelope.pair_id.as_str() != pair_id {
        return Err(transport_invalid().into());
    }
    let pair = repo
        .load_pair(pair_id)
        .await?
        .ok_or_else(|| -> FieldSharingError { pair_not_found().into() })?;
    authenticate_sender(&pair, sender, local)?;
    if let Some(existing) = repo.load_command_receipt(&envelope.command_id).await? {
        return Ok(existing);
    }
    let existing_intent = repo.load_command_intent(&envelope.command_id).await?;
    let conflict = existing_intent.as_ref().is_some_and(|intent| {
        intent.payload_hash != envelope.payload_hash || intent.pair_id != envelope.pair_id
    });
    let intent = CommandIntent {
        command_id: envelope.command_id.clone(),
        pair_id: envelope.pair_id.clone(),
        company_id: envelope.company_id.clone(),
        package_id: envelope.package_id.clone(),
        kind: envelope.kind.clone(),
        purpose: envelope.purpose.clone(),
        payload_hash: envelope.payload_hash.clone(),
        grant_revision: envelope.grant_revision.clone(),
        prepared_at: envelope.prepared_at,
        sent_at: Some(now),
        fields: envelope.fields.clone(),
    };
    repo.save_command_intent(&intent).await?;
    let (outcome, reason) = if conflict {
        (
            ReceiptOutcome::Conflicted,
            Some("PAIR_COMMAND_CONFLICTED".to_owned()),
        )
    } else {
        match destination_gate(repo, &pair, envelope, now).await {
            Ok(()) => owner.execute(envelope).await,
            Err(FieldSharingError::Business(error)) => {
                (ReceiptOutcome::Denied, Some(error.code.to_owned()))
            }
            Err(error) => return Err(error),
        }
    };
    let receipt = CommandReceipt {
        command_id: envelope.command_id.clone(),
        pair_id: envelope.pair_id.clone(),
        package_id: envelope.package_id.clone(),
        kind: envelope.kind.clone(),
        payload_hash: envelope.payload_hash.clone(),
        outcome,
        reason,
        recorded_at: now,
        checked_at: now,
    };
    receipt.validate()?;
    repo.save_command_receipt(&receipt).await?;
    Ok(repo
        .load_command_receipt(&envelope.command_id)
        .await?
        .unwrap_or(receipt))
}

pub async fn lookup_pair_command_destination<R>(
    repo: &mut R,
    sender: &PairSenderIdentity,
    local: Option<&PairInstallationIdentity>,
    pair_id: &str,
    command_id: &str,
) -> Result<Option<CommandReceipt>, FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
{
    let pair = repo
        .load_pair(pair_id)
        .await?
        .ok_or_else(|| -> FieldSharingError { pair_not_found().into() })?;
    authenticate_sender(&pair, sender, local)?;
    let receipt = repo.load_command_receipt(command_id).await?;
    Ok(receipt.filter(|row| row.pair_id.as_str() == pair_id))
}

pub type PairDestinationFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait PairCommandDestination: Send + Sync {
    fn execute<'a>(
        &'a self,
        pair_id: &'a str,
        sender: &'a PairSenderIdentity,
        envelope: &'a CommandEnvelope,
        now: i64,
    ) -> PairDestinationFuture<'a, CommandReceipt>;

    fn lookup<'a>(
        &'a self,
        pair_id: &'a str,
        command_id: &'a str,
        sender: &'a PairSenderIdentity,
        now: i64,
    ) -> PairDestinationFuture<'a, Option<CommandReceipt>>;
}

pub struct PairCommandBackend {
    holdings: BTreeMap<String, DatabasePool>,
    owner: Arc<dyn PairCommandOwner>,
    local: Option<PairInstallationIdentity>,
    peers: BTreeMap<String, String>,
}

impl PairCommandBackend {
    pub fn new(
        holdings: impl IntoIterator<Item = (String, DatabasePool)>,
        owner: Arc<dyn PairCommandOwner>,
        local: Option<PairInstallationIdentity>,
        peers: BTreeMap<String, String>,
    ) -> Self {
        Self {
            holdings: holdings.into_iter().collect(),
            owner,
            local,
            peers,
        }
    }

    pub fn transport(&self) -> HttpPairCommandTransport {
        HttpPairCommandTransport::new(self.peers.clone(), self.local.clone())
    }

    async fn pool_for_pair(&self, pair_id: &str) -> Result<DatabasePool, BusinessError> {
        let mut failed = false;
        for pool in self.holdings.values() {
            let pair_id = pair_id.to_owned();
            let found = PgUnitOfWork::new(pool.clone())
                .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let pair_id = pair_id.clone();
                    Box::pin(async move {
                        let mut repo = PgFieldSharing::new(&mut *connection);
                        Ok(repo.load_pair(&pair_id).await?.is_some())
                    })
                })
                .await;
            match found {
                Ok(true) => return Ok(pool.clone()),
                Ok(false) => {}
                Err(_) => failed = true,
            }
        }
        if failed {
            Err(destination_unavailable())
        } else {
            Err(pair_not_found())
        }
    }
}

impl PairCommandDestination for PairCommandBackend {
    fn execute<'a>(
        &'a self,
        pair_id: &'a str,
        sender: &'a PairSenderIdentity,
        envelope: &'a CommandEnvelope,
        now: i64,
    ) -> PairDestinationFuture<'a, CommandReceipt> {
        Box::pin(async move {
            let pool = self.pool_for_pair(pair_id).await?;
            let owner = self.owner.clone();
            let local = self.local.clone();
            let sender = sender.clone();
            let envelope = envelope.clone();
            let pair_id = pair_id.to_owned();
            PgUnitOfWork::new(pool)
                .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let owner = owner.clone();
                    let local = local.clone();
                    let sender = sender.clone();
                    let envelope = envelope.clone();
                    let pair_id = pair_id.clone();
                    Box::pin(async move {
                        let mut repo = PgFieldSharing::new(&mut *connection);
                        execute_pair_command_destination(
                            &mut repo,
                            owner.as_ref(),
                            &sender,
                            local.as_ref(),
                            &pair_id,
                            &envelope,
                            now,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn lookup<'a>(
        &'a self,
        pair_id: &'a str,
        command_id: &'a str,
        sender: &'a PairSenderIdentity,
        now: i64,
    ) -> PairDestinationFuture<'a, Option<CommandReceipt>> {
        let _ = now;
        Box::pin(async move {
            let pool = self.pool_for_pair(pair_id).await?;
            let local = self.local.clone();
            let sender = sender.clone();
            let pair_id = pair_id.to_owned();
            let command_id = command_id.to_owned();
            PgUnitOfWork::new(pool)
                .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let local = local.clone();
                    let sender = sender.clone();
                    let pair_id = pair_id.clone();
                    let command_id = command_id.clone();
                    Box::pin(async move {
                        let mut repo = PgFieldSharing::new(&mut *connection);
                        lookup_pair_command_destination(
                            &mut repo,
                            &sender,
                            local.as_ref(),
                            &pair_id,
                            &command_id,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }
}

fn tls_config() -> Result<rustls::ClientConfig, FieldSharingError> {
    Ok(rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| unavailable())?
    .with_root_certificates(rustls::RootCertStore::from_iter(
        webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
    ))
    .with_no_client_auth())
}

fn loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "::1" | "[::1]" | "localhost")
}

fn segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn peer_url(
    base: &str,
    pair_id: &str,
    command_id: Option<&str>,
) -> Result<String, FieldSharingError> {
    let parsed = url::Url::parse(base).map_err(|_| unavailable())?;
    let host = parsed.host_str().ok_or_else(unavailable)?;
    let allowed = parsed.scheme() == "https" || (parsed.scheme() == "http" && loopback_host(host));
    if !allowed {
        return Err(unavailable().into());
    }
    let root = base.trim_end_matches('/');
    let mut url = format!("{root}/internal/installation-pairs/{}", segment(pair_id));
    if let Some(command_id) = command_id {
        url.push_str(&format!("/commands/{}", segment(command_id)));
    }
    Ok(url)
}

async fn peer_request(
    method: reqwest::Method,
    url: &str,
    identity: Option<&PairInstallationIdentity>,
    body: Option<&PairCommandEnvelopeWire>,
) -> Result<(u16, Vec<u8>), FieldSharingError> {
    let parsed = url::Url::parse(url).map_err(|_| unavailable())?;
    let mut builder = reqwest::Client::builder()
        .tls_backend_preconfigured(tls_config()?)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .referer(false)
        .connect_timeout(Duration::from_secs(5))
        .pool_max_idle_per_host(1);
    if parsed.scheme() == "https" {
        builder = builder.https_only(true);
    }
    let client = builder.build().map_err(|_| unavailable())?;
    let mut request = client.request(method, url).timeout(Duration::from_secs(10));
    if let Some(identity) = identity {
        for (name, value) in identity.headers() {
            request = request.header(name, value);
        }
    }
    if let Some(body) = body {
        request = request.json(body);
    }
    let mut response = request.send().await.map_err(|_| unavailable())?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        if bytes.len() + chunk.len() > BODY_LIMIT {
            return Err(unavailable().into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((status, bytes))
}

pub struct HttpPairCommandTransport {
    peers: BTreeMap<String, String>,
    identity: Option<PairInstallationIdentity>,
    known: BTreeMap<String, String>,
}

impl HttpPairCommandTransport {
    pub fn new(
        peers: BTreeMap<String, String>,
        identity: Option<PairInstallationIdentity>,
    ) -> Self {
        Self {
            peers: peers
                .into_iter()
                .map(|(pair_id, base)| (pair_id, base.trim_end_matches('/').to_owned()))
                .collect(),
            identity,
            known: BTreeMap::new(),
        }
    }
}

impl PairCommandTransport for HttpPairCommandTransport {
    type Error = FieldSharingError;

    fn send<'a>(
        &'a mut self,
        envelope: &'a CommandEnvelope,
    ) -> PairFuture<'a, TransportReply, Self::Error> {
        Box::pin(async move {
            let pair_id = envelope.pair_id.as_str().to_owned();
            let base = self
                .peers
                .get(&pair_id)
                .ok_or_else(|| -> FieldSharingError { unavailable().into() })?
                .clone();
            let url = peer_url(&base, &pair_id, None)?;
            let base_url = format!("{}/commands", url.trim_end_matches('/'));
            let wire = envelope_wire(envelope);
            let (status, bytes) = peer_request(
                reqwest::Method::POST,
                &base_url,
                self.identity.as_ref(),
                Some(&wire),
            )
            .await?;
            self.known.insert(envelope.command_id.clone(), pair_id);
            if status != 200 {
                return Err(unavailable().into());
            }
            let receipt_wire: PairCommandReceiptWire =
                serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
            let receipt = receipt_from_wire(&receipt_wire).map_err(FieldSharingError::from)?;
            Ok(TransportReply::Receipt(receipt))
        })
    }

    fn lookup_receipt<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
        Box::pin(async move {
            if self.peers.is_empty() {
                return Err(unavailable().into());
            }
            let mut candidates: Vec<String> = Vec::new();
            if let Some(pair_id) = self.known.get(command_id) {
                candidates.push(pair_id.clone());
            }
            for pair_id in self.peers.keys() {
                if !candidates.contains(pair_id) {
                    candidates.push(pair_id.clone());
                }
            }
            let mut failed = false;
            for pair_id in candidates {
                let base = self
                    .peers
                    .get(&pair_id)
                    .expect("candidate configured")
                    .clone();
                let url = match peer_url(&base, &pair_id, Some(command_id)) {
                    Ok(url) => url,
                    Err(_) => {
                        failed = true;
                        continue;
                    }
                };
                match peer_request(reqwest::Method::GET, &url, self.identity.as_ref(), None).await {
                    Ok((200, bytes)) => {
                        let receipt_wire: PairCommandReceiptWire =
                            serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
                        let receipt =
                            receipt_from_wire(&receipt_wire).map_err(FieldSharingError::from)?;
                        return Ok(Some(receipt));
                    }
                    Ok((404, _)) => {}
                    Ok(_) => failed = true,
                    Err(_) => failed = true,
                }
            }
            if failed {
                Err(unavailable().into())
            } else {
                Ok(None)
            }
        })
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        StatusCode::from_u16(match error.kind {
            FailureKind::InvalidInput => 422,
            FailureKind::Unauthenticated => 401,
            FailureKind::Forbidden => 403,
            FailureKind::NotFound => 404,
            FailureKind::Conflict => 409,
            FailureKind::Unavailable => 503,
        })
        .unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

async fn execute_pair_command(
    State(backend): State<Arc<dyn PairCommandDestination>>,
    Path(pair_id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<PairCommandEnvelopeWire>,
) -> Response {
    let envelope = match envelope_from_wire(&body) {
        Ok(envelope) => envelope,
        Err(error) => return error_response(error),
    };
    let sender = match PairSenderIdentity::from_headers(&headers) {
        Ok(sender) => sender,
        Err(error) => return error_response(error),
    };
    match backend
        .execute(&pair_id, &sender, &envelope, now_millis())
        .await
    {
        Ok(receipt) => Json(receipt_wire(&receipt)).into_response(),
        Err(error) => error_response(error),
    }
}

async fn lookup_pair_command(
    State(backend): State<Arc<dyn PairCommandDestination>>,
    Path((pair_id, command_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let sender = match PairSenderIdentity::from_headers(&headers) {
        Ok(sender) => sender,
        Err(error) => return error_response(error),
    };
    match backend
        .lookup(&pair_id, &command_id, &sender, now_millis())
        .await
    {
        Ok(Some(receipt)) => Json(receipt_wire(&receipt)).into_response(),
        Ok(None) => error_response(transport_command_not_found()),
        Err(error) => error_response(error),
    }
}

pub fn pair_command_router(backend: Arc<dyn PairCommandDestination>) -> Router {
    Router::new()
        .route(
            "/internal/installation-pairs/{pair_id}/commands",
            post(execute_pair_command),
        )
        .route(
            "/internal/installation-pairs/{pair_id}/commands/{command_id}",
            get(lookup_pair_command),
        )
        .with_state(backend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::field_sharing::{
        CommandInput, CommandStatus, FieldAccess, FieldAccessGrant, FieldClass, FieldDisposition,
        FieldSharingPolicy, InstallationId, InstallationPair, PairAppGrant, PairAppGrantState,
        PairState, PublicationRegistry, PublishedField, SharingDisposition, SnapshotFreshness,
        prepare_and_send_pair_command,
    };
    use erpx_platform_shared_server::public::{HoldingId, UserId};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn revision() -> String {
        "a".repeat(64)
    }

    fn pair() -> InstallationPair {
        InstallationPair {
            id: RecordId::new("pair-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            initiator_company_id: CompanyId::new("company-1").unwrap(),
            peer_company_id: CompanyId::new("company-1").unwrap(),
            initiator_installation_id: InstallationId::new("install-a").unwrap(),
            peer_installation_id: InstallationId::new("install-b").unwrap(),
            peer_fingerprint: "b".repeat(64),
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: revision(),
            state: PairState::Active,
            version: 2,
            initiator_person_id: "person-initiator".to_owned(),
            initiator_user_id: UserId::new("user-initiator").unwrap(),
            peer_approver_person_id: Some("person-peer".to_owned()),
            peer_approver_user_id: Some(UserId::new("user-peer").unwrap()),
            proposed_at: 100,
            effective_at: Some(200),
            expires_at: None,
            decided_at: Some(200),
            terminal_at: None,
        }
    }

    fn key() -> FieldSharingKey {
        FieldSharingKey {
            app_id: "pos".to_owned(),
            module_id: "pos".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: "room_charge.amount".to_owned(),
        }
    }

    fn registry() -> PublicationRegistry {
        PublicationRegistry {
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            source_installation_id: InstallationId::new("install-a").unwrap(),
            target_installation_id: InstallationId::new("install-b").unwrap(),
            grant_revision: revision(),
            freshness: SnapshotFreshness {
                source_installation_id: InstallationId::new("install-a").unwrap(),
                version: 1,
                captured_at: 100,
                fresh_until: i64::MAX / 2,
                digest: "e".repeat(64),
            },
            fields: vec![PublishedField {
                key: key(),
                sharing: SharingDisposition::Shareable,
                purpose: "charge".to_owned(),
                kind: FieldClass::Normal,
                effective_at: 150,
            }],
        }
    }

    fn policy() -> FieldSharingPolicy {
        FieldSharingPolicy {
            pair_id: RecordId::new("pair-1").unwrap(),
            app_id: "pos".to_owned(),
            module_id: "pos".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: "room_charge.amount".to_owned(),
            sharing: SharingDisposition::Shareable,
            purpose: "charge".to_owned(),
            approver_person_id: "person-peer".to_owned(),
            effective_at: 150,
            grant_revision: revision(),
            version: 1,
            field_class: None,
            fresh_until: Some(i64::MAX / 2),
        }
    }

    fn access() -> FieldAccessGrant {
        FieldAccessGrant {
            key: key(),
            access: FieldAccess {
                disposition: FieldDisposition::Ranged {
                    min: 0,
                    max: 100_000,
                },
                can_read: true,
                can_write: true,
                can_export: true,
            },
        }
    }

    fn grant() -> PairAppGrant {
        PairAppGrant {
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            directions: vec![PairDirection::Transact],
            permission_ids: vec!["pos.charge".to_owned()],
            grant_revision: revision(),
            state: PairAppGrantState::Active,
            version: 1,
        }
    }

    fn envelope() -> CommandEnvelope {
        let fields = vec![ProjectedField {
            key: key(),
            value: 1500,
            masked: false,
        }];
        CommandEnvelope {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            payload_hash: command_payload_hash(
                &RecordId::new("pair-1").unwrap(),
                "pos",
                "charge_to_room",
                "charge",
                &fields,
            )
            .unwrap(),
            grant_revision: revision(),
            prepared_at: 200,
            fields,
        }
    }

    fn sender() -> PairSenderIdentity {
        PairSenderIdentity {
            installation_id: "install-a".to_owned(),
            fingerprint: "c".repeat(64),
            public_key: None,
        }
    }

    fn local() -> PairInstallationIdentity {
        PairInstallationIdentity {
            installation_id: "install-b".to_owned(),
            fingerprint: "b".repeat(64),
            public_key: "d".repeat(64),
        }
    }

    fn input() -> CommandInput {
        CommandInput {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            fields: vec![(key(), 1500)],
        }
    }

    #[derive(Default)]
    struct FakeRepo {
        pair: Option<InstallationPair>,
        grants: Vec<PairAppGrant>,
        policies: Vec<FieldSharingPolicy>,
        registry: Option<PublicationRegistry>,
        access: Vec<FieldAccessGrant>,
        intents: Vec<CommandIntent>,
        receipts: Vec<CommandReceipt>,
    }

    fn repo() -> FakeRepo {
        FakeRepo {
            pair: Some(pair()),
            grants: vec![grant()],
            policies: vec![policy()],
            registry: Some(registry()),
            access: vec![access()],
            ..FakeRepo::default()
        }
    }

    impl PairCommandRepository for FakeRepo {
        type Error = FieldSharingError;

        fn load_pair<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
            Box::pin(async move { Ok(self.pair.clone()) })
        }

        fn load_app_grants<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<PairAppGrant>, Self::Error> {
            Box::pin(async move { Ok(self.grants.clone()) })
        }

        fn load_policies<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error> {
            Box::pin(async move { Ok(self.policies.clone()) })
        }

        fn load_publication_registry<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Option<PublicationRegistry>, Self::Error> {
            Box::pin(async move { Ok(self.registry.clone()) })
        }

        fn load_field_access<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldAccessGrant>, Self::Error> {
            Box::pin(async move { Ok(self.access.clone()) })
        }

        fn load_command_intent<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandIntent>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .intents
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }

        fn save_command_intent<'a>(
            &'a mut self,
            intent: &'a CommandIntent,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                match self
                    .intents
                    .iter_mut()
                    .find(|row| row.command_id == intent.command_id)
                {
                    Some(row) if row.payload_hash == intent.payload_hash => *row = intent.clone(),
                    Some(_) => {}
                    None => self.intents.push(intent.clone()),
                }
                Ok(())
            })
        }

        fn load_command_receipt<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .receipts
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }

        fn save_command_receipt<'a>(
            &'a mut self,
            receipt: &'a CommandReceipt,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                if !self
                    .receipts
                    .iter()
                    .any(|row| row.command_id == receipt.command_id)
                {
                    self.receipts.push(receipt.clone());
                }
                Ok(())
            })
        }
    }

    struct CountingOwner {
        calls: Arc<AtomicUsize>,
        outcome: ReceiptOutcome,
    }

    impl PairCommandOwner for CountingOwner {
        fn execute<'a>(&'a self, _envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
            let calls = self.calls.clone();
            let outcome = self.outcome;
            Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                (outcome, None)
            })
        }
    }

    fn error_code(error: &FieldSharingError) -> &'static str {
        match error {
            FieldSharingError::Business(error) => error.code,
            FieldSharingError::Persistence(_) => "PERSISTENCE",
        }
    }

    #[tokio::test]
    async fn pair_command_destination_confirms_once_and_replays_receipt() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let local = local();
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let replayed = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            400,
        )
        .await
        .unwrap();
        assert_eq!(replayed, receipt);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.intents.len(), 1);
    }

    #[tokio::test]
    async fn pair_command_destination_locked_field_denied_before_owner() {
        let mut fake = repo();
        fake.access = vec![FieldAccessGrant {
            key: key(),
            access: FieldAccess {
                disposition: FieldDisposition::Locked,
                can_read: true,
                can_write: true,
                can_export: true,
            },
        }];
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(receipt.reason.as_deref(), Some("FIELD_SHARING_LOCKED"));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.receipts.len(), 1);
    }

    #[tokio::test]
    async fn pair_command_destination_cross_company_denied_before_owner() {
        let mut fake = repo();
        let mut stored = pair();
        stored.peer_company_id = CompanyId::new("company-2").unwrap();
        fake.pair = Some(stored);
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(
            receipt.reason.as_deref(),
            Some("CROSS_COMPANY_PAIRING_FORBIDDEN")
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn pair_command_destination_sender_mismatch_records_nothing() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let mut stranger = sender();
        stranger.installation_id = "install-x".to_owned();
        let error = execute_pair_command_destination(
            &mut fake,
            &owner,
            &stranger,
            Some(&local()),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "PAIR_SENDER_UNAUTHENTICATED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(fake.intents.is_empty());
        assert!(fake.receipts.is_empty());
    }

    #[tokio::test]
    async fn pair_command_destination_lookup_unknown_creates_nothing() {
        let mut fake = repo();
        let found = lookup_pair_command_destination(
            &mut fake,
            &sender(),
            Some(&local()),
            "pair-1",
            "cmd-missing",
        )
        .await
        .unwrap();
        assert!(found.is_none());
        assert!(fake.intents.is_empty());
        assert!(fake.receipts.is_empty());
    }

    struct FakeDestination {
        fake: Arc<tokio::sync::Mutex<FakeRepo>>,
        owner: Arc<CountingOwner>,
        local: PairInstallationIdentity,
    }

    impl PairCommandDestination for FakeDestination {
        fn execute<'a>(
            &'a self,
            pair_id: &'a str,
            sender: &'a PairSenderIdentity,
            envelope: &'a CommandEnvelope,
            now: i64,
        ) -> PairDestinationFuture<'a, CommandReceipt> {
            Box::pin(async move {
                let mut fake = self.fake.lock().await;
                execute_pair_command_destination(
                    &mut *fake,
                    self.owner.as_ref(),
                    sender,
                    Some(&self.local),
                    pair_id,
                    envelope,
                    now,
                )
                .await
                .map_err(business)
            })
        }

        fn lookup<'a>(
            &'a self,
            pair_id: &'a str,
            command_id: &'a str,
            sender: &'a PairSenderIdentity,
            _now: i64,
        ) -> PairDestinationFuture<'a, Option<CommandReceipt>> {
            Box::pin(async move {
                let mut fake = self.fake.lock().await;
                lookup_pair_command_destination(
                    &mut *fake,
                    sender,
                    Some(&self.local),
                    pair_id,
                    command_id,
                )
                .await
                .map_err(business)
            })
        }
    }

    #[tokio::test]
    async fn pair_command_routes_post_get_replay_and_unknown_lookup() {
        use axum::http::Request;
        use tower::ServiceExt;
        let fake = Arc::new(tokio::sync::Mutex::new(repo()));
        let calls = Arc::new(AtomicUsize::new(0));
        let dest: Arc<dyn PairCommandDestination> = Arc::new(FakeDestination {
            fake: fake.clone(),
            owner: Arc::new(CountingOwner {
                calls: calls.clone(),
                outcome: ReceiptOutcome::Confirmed,
            }),
            local: local(),
        });
        let app = pair_command_router(dest);
        let body = serde_json::to_string(&envelope_wire(&envelope())).unwrap();
        let post = |body: String| {
            Request::builder()
                .method("POST")
                .uri("/internal/installation-pairs/pair-1/commands")
                .header(INSTALLATION_ID_HEADER, "install-a")
                .header(INSTALLATION_FINGERPRINT_HEADER, "c".repeat(64))
                .header("content-type", "application/json")
                .body(axum::body::Body::from(body))
                .unwrap()
        };
        let response = app.clone().oneshot(post(body.clone())).await.unwrap();
        assert_eq!(response.status(), 200);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let wire: PairCommandReceiptWire = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(wire.outcome, "confirmed");
        assert_eq!(wire.command_id, "cmd-0001");
        let replay = app.clone().oneshot(post(body)).await.unwrap();
        assert_eq!(replay.status(), 200);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let get = |uri: &str| {
            Request::builder()
                .method("GET")
                .uri(uri)
                .header(INSTALLATION_ID_HEADER, "install-a")
                .header(INSTALLATION_FINGERPRINT_HEADER, "c".repeat(64))
                .body(axum::body::Body::empty())
                .unwrap()
        };
        let found = app
            .clone()
            .oneshot(get("/internal/installation-pairs/pair-1/commands/cmd-0001"))
            .await
            .unwrap();
        assert_eq!(found.status(), 200);
        let missing = app
            .clone()
            .oneshot(get(
                "/internal/installation-pairs/pair-1/commands/cmd-missing",
            ))
            .await
            .unwrap();
        assert_eq!(missing.status(), 404);
        let refused = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/internal/installation-pairs/pair-1/commands")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::to_string(&envelope_wire(&envelope())).unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(refused.status(), 403);
        let stored = fake.lock().await;
        assert_eq!(stored.receipts.len(), 1);
        assert_eq!(stored.intents.len(), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[derive(Clone, Copy, PartialEq)]
    enum StubMode {
        Confirm,
        HashMismatch,
        NotFound,
        Drop,
    }

    fn receipt_wire_for(body: &str, hash: &str) -> PairCommandReceiptWire {
        let sent: PairCommandEnvelopeWire = serde_json::from_str(body).unwrap();
        PairCommandReceiptWire {
            command_id: sent.command_id,
            pair_id: sent.pair_id,
            package_id: sent.package_id,
            kind: sent.kind,
            payload_hash: hash.to_owned(),
            outcome: "confirmed".to_owned(),
            reason: None,
            recorded_at: 250,
            checked_at: 250,
        }
    }

    async fn read_request(socket: &mut tokio::net::TcpStream) -> (String, String) {
        let mut buf = Vec::new();
        let mut chunk = [0_u8; 4096];
        loop {
            let read = socket.read(&mut chunk).await.unwrap_or(0);
            if read == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..read]);
            if let Some(pos) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..pos]).to_string();
                let len = head
                    .lines()
                    .filter_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|value| value.trim().parse::<usize>().unwrap_or(0))
                    })
                    .next()
                    .unwrap_or(0);
                if buf.len() >= pos + 4 + len {
                    return (
                        head,
                        String::from_utf8_lossy(&buf[pos + 4..pos + 4 + len]).to_string(),
                    );
                }
            }
        }
        (String::from_utf8_lossy(&buf).to_string(), String::new())
    }

    async fn stub_server(mode: StubMode) -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests: Arc<std::sync::Mutex<Vec<String>>> =
            Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = requests.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let captured = captured.clone();
                tokio::spawn(async move {
                    let (head, body) = read_request(&mut socket).await;
                    captured.lock().unwrap().push(format!("{head}\n{body}"));
                    if mode == StubMode::Drop {
                        return;
                    }
                    let (code, payload) = match mode {
                        StubMode::Confirm => {
                            let sent: PairCommandEnvelopeWire =
                                serde_json::from_str(&body).unwrap();
                            (
                                200,
                                serde_json::to_string(&receipt_wire_for(
                                    &body,
                                    &sent.payload_hash.clone(),
                                ))
                                .unwrap(),
                            )
                        }
                        StubMode::HashMismatch => (
                            200,
                            serde_json::to_string(&receipt_wire_for(&body, &"f".repeat(64)))
                                .unwrap(),
                        ),
                        StubMode::NotFound => (
                            404,
                            "{\"error\":{\"code\":\"PAIR_COMMAND_NOT_FOUND\"}}".to_owned(),
                        ),
                        StubMode::Drop => unreachable!(),
                    };
                    let reason = if code == 200 { "OK" } else { "Not Found" };
                    let response = format!(
                        "HTTP/1.1 {code} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{payload}",
                        payload.len()
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                });
            }
        });
        (format!("http://127.0.0.1:{port}"), requests)
    }

    fn source_identity() -> PairInstallationIdentity {
        PairInstallationIdentity {
            installation_id: "install-a".to_owned(),
            fingerprint: "c".repeat(64),
            public_key: "d".repeat(64),
        }
    }

    fn transport_to(base: String) -> HttpPairCommandTransport {
        HttpPairCommandTransport::new(
            BTreeMap::from([("pair-1".to_owned(), base)]),
            Some(source_identity()),
        )
    }

    #[tokio::test]
    async fn pair_command_transport_send_confirms_through_prepare() {
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let mut fake = repo();
        let mut transport = transport_to(base);
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.intents.len(), 1);
        assert_eq!(fake.intents[0].sent_at, Some(200));
        let sent = requests.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].contains("/internal/installation-pairs/pair-1/commands"));
        assert!(sent[0].contains("install-a"));
        assert!(sent[0].contains(&"c".repeat(64)));
    }

    #[tokio::test]
    async fn pair_command_transport_lookup_not_found_is_none() {
        let (base, _requests) = stub_server(StubMode::NotFound).await;
        let mut transport = transport_to(base);
        let found = transport.lookup_receipt("cmd-missing").await.unwrap();
        assert!(found.is_none());
    }

    #[tokio::test]
    async fn pair_command_lost_reply_stays_awaiting_outcome() {
        let (base, _requests) = stub_server(StubMode::Drop).await;
        let mut fake = repo();
        let mut transport = transport_to(base);
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(outcome.receipt.is_none());
        assert!(fake.receipts.is_empty());
        assert_eq!(fake.intents[0].sent_at, Some(200));
    }

    #[tokio::test]
    async fn pair_command_hash_mismatch_receipt_conflicted_unsaved() {
        let (base, _requests) = stub_server(StubMode::HashMismatch).await;
        let mut fake = repo();
        let mut transport = transport_to(base);
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert!(fake.receipts.is_empty());
    }

    #[tokio::test]
    async fn pair_command_absent_peer_config_fails_closed() {
        let mut fake = repo();
        let mut transport = HttpPairCommandTransport::new(BTreeMap::new(), Some(source_identity()));
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(fake.receipts.is_empty());
        assert_eq!(fake.intents.len(), 1);
    }

    #[tokio::test]
    async fn pair_command_nonloopback_http_peer_rejected() {
        let mut transport = transport_to("http://example.com:9999".to_owned());
        let error = transport.send(&envelope()).await.unwrap_err();
        assert_eq!(error_code(&error), "PAIR_TRANSPORT_UNAVAILABLE");
    }
}
