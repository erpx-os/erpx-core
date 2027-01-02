//! Native Billing evidence upload/download use cases.
//!
//! Mirrors the retained TypeScript `evidence` actions exactly: download is
//! Platform-private and audits denied/allowed access; upload passes the
//! read-only/freeze gates, content detection, idempotent replay/conflict,
//! account and scanner gates, then stores into quarantine and retains the
//! evidence, storage ledger, first scan attempt and quarantine event.
//! Byte store, detection and intake gates are ports composition must bind;
//! the fail-closed defaults deny intake and report the store unavailable.
use super::BillingFuture;
use crate::domain::access_event::{AccessOutcome, ValidatedAccessEvent};
use crate::domain::actor::BillingActor;
use crate::domain::evidence_transfer::{
    DownloadEvidence, EvidenceSource, UploadEvidence, attachment_upload_freeze,
    attachments_read_only, evidence_account_required, evidence_file_unavailable,
    evidence_key_conflict, evidence_not_available, evidence_not_found,
    ValidatedUpload, evidence_store_unavailable, invalid_file, quarantine_object_key,
    scanner_unavailable,
};
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};

pub trait BillingEvidenceTransferRepository: Send {
    type Error: From<BusinessError> + Send;

    fn digest_text<'a>(&'a mut self, value: &'a str) -> BillingFuture<'a, String, Self::Error>;
    fn digest_bytes<'a>(&'a mut self, bytes: &'a [u8]) -> BillingFuture<'a, String, Self::Error>;
    fn scoped_evidence<'a>(
        &'a mut self,
        evidence_id: &'a str,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<EvidenceSource>, Self::Error>;
    fn existing_evidence<'a>(
        &'a mut self,
        evidence_id: &'a str,
    ) -> BillingFuture<'a, Option<EvidenceSource>, Self::Error>;
    fn billing_account_exists<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn retain_quarantine<'a>(
        &'a mut self,
        facts: &'a RetainQuarantine<'a>,
    ) -> BillingFuture<'a, (), Self::Error>;
    fn append_access<'a>(
        &'a mut self,
        event: &'a ValidatedAccessEvent,
        actor: &'a BillingActor,
        target: &'a HoldingId,
        now: TimestampMillis,
    ) -> BillingFuture<'a, (), Self::Error>;
}

#[derive(Clone, Debug)]
pub struct RetainQuarantine<'a> {
    pub id: &'a str,
    pub holding_id: &'a str,
    pub filename: &'a str,
    pub mime: &'a str,
    pub size: i64,
    pub sha: &'a str,
    pub actor_id: &'a str,
    pub now: TimestampMillis,
    pub object_key: &'a str,
    pub detected: &'a str,
}

/// Object byte storage. Composition binds the platform file store; the
/// retained `put` is create-only (`etagDoesNotMatch: "*"`).
pub trait EvidenceByteStore: Send + Sync {
    fn get<'a>(&'a self, key: &'a str) -> BillingFuture<'a, Option<Vec<u8>>, BusinessError>;
    fn head_sha<'a>(&'a self, key: &'a str) -> BillingFuture<'a, Option<String>, BusinessError>;
    fn put_if_absent<'a>(
        &'a self,
        key: &'a str,
        bytes: &'a [u8],
        mime: &'a str,
        sha: &'a str,
    ) -> BillingFuture<'a, bool, BusinessError>;
}

/// Fail-closed byte store used until composition binds the real store.
pub struct UnavailableEvidenceByteStore;

impl EvidenceByteStore for UnavailableEvidenceByteStore {
    fn get<'a>(&'a self, _key: &'a str) -> BillingFuture<'a, Option<Vec<u8>>, BusinessError> {
        Box::pin(async { Err(evidence_store_unavailable()) })
    }
    fn head_sha<'a>(&'a self, _key: &'a str) -> BillingFuture<'a, Option<String>, BusinessError> {
        Box::pin(async { Err(evidence_store_unavailable()) })
    }
    fn put_if_absent<'a>(
        &'a self,
        _key: &'a str,
        _bytes: &'a [u8],
        _mime: &'a str,
        _sha: &'a str,
    ) -> BillingFuture<'a, bool, BusinessError> {
        Box::pin(async { Err(evidence_store_unavailable()) })
    }
}

/// Intake gates and content detection composition must bind.
pub trait EvidenceIntakePorts: Send + Sync {
    fn read_only(&self) -> bool;
    fn uploads_frozen(&self) -> bool;
    fn scanner_ready<'a>(&'a self) -> BillingFuture<'a, bool, BusinessError>;
    fn detect(&self, bytes: &[u8], mime: &str) -> Option<String>;
}

/// Fail-closed intake: read-only rollback state, scanner never ready.
pub struct FailClosedEvidenceIntake;

impl EvidenceIntakePorts for FailClosedEvidenceIntake {
    fn read_only(&self) -> bool {
        true
    }
    fn uploads_frozen(&self) -> bool {
        false
    }
    fn scanner_ready<'a>(&'a self) -> BillingFuture<'a, bool, BusinessError> {
        Box::pin(async { Ok(false) })
    }
    fn detect(&self, _bytes: &[u8], _mime: &str) -> Option<String> {
        None
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadedEvidence {
    pub bytes: Vec<u8>,
    pub mime: String,
    pub filename: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DownloadOutcome {
    Allowed(DownloadedEvidence),
    Denied(BusinessError),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UploadOutcome {
    Created { id: String },
    Replay { id: String, state: String, pending: bool },
}

impl UploadOutcome {
    pub fn http_status(&self) -> u16 {
        match self {
            UploadOutcome::Created { .. } => 202,
            UploadOutcome::Replay { pending: true, .. } => 202,
            UploadOutcome::Replay { pending: false, .. } => 200,
        }
    }
    pub fn id(&self) -> &str {
        match self {
            UploadOutcome::Created { id } => id,
            UploadOutcome::Replay { id, .. } => id,
        }
    }
    pub fn state(&self) -> &str {
        match self {
            UploadOutcome::Created { .. } => "quarantined",
            UploadOutcome::Replay { state, .. } => state,
        }
    }
}

fn access_event(
    event_id: &str,
    evidence_id: &str,
    outcome: AccessOutcome,
    reason: &str,
) -> ValidatedAccessEvent {
    ValidatedAccessEvent {
        key: String::new(),
        event_id: event_id.to_owned(),
        evidence_id: evidence_id.to_owned(),
        outcome: outcome.as_str(),
        reason: reason.to_owned(),
    }
}

pub(crate) fn same_source(left: &EvidenceSource, right: &EvidenceSource) -> bool {
    left.id == right.id
        && left.holding_id == right.holding_id
        && left.object_key == right.object_key
        && left.size == right.size
        && left.sha256 == right.sha256
        && left.source_state == right.source_state
        && left.mime == right.mime
        && left.filename == right.filename
}

pub(crate) enum DownloadPreparation {
    Denied(DownloadOutcome),
    Ready(EvidenceSource),
}

pub(crate) async fn prepare_download<R: BillingEvidenceTransferRepository>(
    repository: &mut R,
    actor: &BillingActor,
    target: &HoldingId,
    command: &DownloadEvidence,
    event_id: &str,
    now: TimestampMillis,
) -> Result<DownloadPreparation, R::Error> {
    actor.require_evidence_download(target, now)?;
    let evidence_id = command.validate()?;
    let row = repository
        .scoped_evidence(&evidence_id, target)
        .await?
        .filter(|row| row.holding_id == target.as_str())
        .ok_or_else(evidence_not_found)?;
    if row.source_state != "available" {
        repository
            .append_access(
                &access_event(event_id, &row.id, AccessOutcome::Denied, "EVIDENCE_NOT_AVAILABLE"),
                actor,
                target,
                now,
            )
            .await?;
        return Ok(DownloadPreparation::Denied(DownloadOutcome::Denied(
            evidence_not_available(),
        )));
    }
    Ok(DownloadPreparation::Ready(row))
}

pub(crate) async fn fetch_download<S: EvidenceByteStore + ?Sized>(
    store: &S,
    row: &EvidenceSource,
) -> Result<Option<Vec<u8>>, BusinessError> {
    store.get(&row.stored_key()).await
}

pub(crate) async fn finish_download<R: BillingEvidenceTransferRepository>(
    repository: &mut R,
    actor: &BillingActor,
    target: &HoldingId,
    row: &EvidenceSource,
    bytes: Option<Vec<u8>>,
    event_id: &str,
    now: TimestampMillis,
) -> Result<DownloadOutcome, R::Error> {
    actor.require_evidence_download(target, now)?;
    let fresh = repository
        .scoped_evidence(&row.id, target)
        .await?
        .filter(|fresh| fresh.holding_id == target.as_str())
        .ok_or_else(evidence_not_found)?;
    if !same_source(&fresh, row) {
        return Err(evidence_not_available().into());
    }
    let Some(bytes) = bytes else {
        repository
            .append_access(
                &access_event(event_id, &row.id, AccessOutcome::Denied, "FILE_UNAVAILABLE"),
                actor,
                target,
                now,
            )
            .await?;
        return Ok(DownloadOutcome::Denied(evidence_file_unavailable()));
    };
    repository
        .append_access(
            &access_event(event_id, &row.id, AccessOutcome::Allowed, ""),
            actor,
            target,
            now,
        )
        .await?;
    Ok(DownloadOutcome::Allowed(DownloadedEvidence {
        bytes,
        mime: row.mime.clone(),
        filename: row.filename.clone(),
    }))
}

pub async fn download_evidence<
    R: BillingEvidenceTransferRepository,
    S: EvidenceByteStore + ?Sized,
>(
    repository: &mut R,
    store: &S,
    actor: &BillingActor,
    target: &HoldingId,
    command: &DownloadEvidence,
    event_id: &str,
    now: TimestampMillis,
) -> Result<DownloadOutcome, R::Error> {
    match prepare_download(repository, actor, target, command, event_id, now).await? {
        DownloadPreparation::Denied(outcome) => Ok(outcome),
        DownloadPreparation::Ready(row) => {
            let bytes = fetch_download(store, &row).await.map_err(R::Error::from)?;
            finish_download(repository, actor, target, &row, bytes, event_id, now).await
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PreparedUpload {
    pub id: String,
    pub sha: String,
    pub validated: ValidatedUpload,
    pub object_key: String,
}

pub(crate) enum UploadPreparation {
    Replay(UploadOutcome),
    Ready(PreparedUpload),
}

fn replay_match(
    old: &EvidenceSource,
    target: &HoldingId,
    sha: &str,
    validated: &ValidatedUpload,
    command: &UploadEvidence,
) -> Result<UploadOutcome, BusinessError> {
    if old.holding_id != target.as_str()
        || old.size != i64::try_from(command.bytes.len()).unwrap_or(i64::MAX)
        || old.sha256 != sha
        || old.filename != validated.filename
        || old.mime != validated.mime
    {
        return Err(evidence_key_conflict());
    }
    Ok(UploadOutcome::Replay {
        id: old.id.clone(),
        state: old.source_state.clone(),
        pending: old.is_pending(),
    })
}

pub(crate) async fn prepare_upload<
    R: BillingEvidenceTransferRepository,
    P: EvidenceIntakePorts + ?Sized,
>(
    repository: &mut R,
    intake: &P,
    actor: &BillingActor,
    target: &HoldingId,
    command: &UploadEvidence,
    now: TimestampMillis,
) -> Result<UploadPreparation, R::Error> {
    actor.require_evidence_upload(target, now)?;
    if intake.read_only() {
        return Err(attachments_read_only().into());
    }
    if intake.uploads_frozen() {
        return Err(attachment_upload_freeze().into());
    }
    let validated = command.validate()?;
    let detected = intake
        .detect(&command.bytes, &validated.mime)
        .ok_or_else(|| invalid_file("The file contents do not match its type."))?;
    if detected != validated.mime {
        return Err(invalid_file("The file contents do not match its type.").into());
    }
    let identity = format!(
        "{}:{}:{}",
        target.as_str(),
        actor.user_id.as_str(),
        validated.key
    );
    let id = repository.digest_text(&identity).await?;
    let sha = repository.digest_bytes(&command.bytes).await?;
    if let Some(old) = repository.existing_evidence(&id).await? {
        let outcome = replay_match(&old, target, &sha, &validated, command)
            .map_err(R::Error::from)?;
        return Ok(UploadPreparation::Replay(outcome));
    }
    if !repository.billing_account_exists(target).await? {
        return Err(evidence_account_required().into());
    }
    let object_key = quarantine_object_key(target.as_str(), &id);
    Ok(UploadPreparation::Ready(PreparedUpload {
        id,
        sha,
        validated,
        object_key,
    }))
}

pub(crate) async fn store_upload<
    S: EvidenceByteStore + ?Sized,
    P: EvidenceIntakePorts + ?Sized,
>(
    store: &S,
    intake: &P,
    prepared: &PreparedUpload,
    command: &UploadEvidence,
) -> Result<(), BusinessError> {
    if !intake.scanner_ready().await? {
        return Err(scanner_unavailable());
    }
    let saved = store
        .put_if_absent(
            &prepared.object_key,
            &command.bytes,
            &prepared.validated.mime,
            &prepared.sha,
        )
        .await?;
    if !saved {
        let existing = store.head_sha(&prepared.object_key).await?;
        if existing.as_deref() != Some(prepared.sha.as_str()) {
            return Err(evidence_key_conflict());
        }
    }
    Ok(())
}

pub(crate) async fn retain_upload<R: BillingEvidenceTransferRepository>(
    repository: &mut R,
    actor: &BillingActor,
    target: &HoldingId,
    prepared: &PreparedUpload,
    command: &UploadEvidence,
    now: TimestampMillis,
) -> Result<UploadOutcome, R::Error> {
    actor.require_evidence_upload(target, now)?;
    if let Some(old) = repository.existing_evidence(&prepared.id).await? {
        let outcome = replay_match(&old, target, &prepared.sha, &prepared.validated, command)
            .map_err(R::Error::from)?;
        return Ok(outcome);
    }
    if !repository.billing_account_exists(target).await? {
        return Err(evidence_account_required().into());
    }
    repository
        .retain_quarantine(&RetainQuarantine {
            id: &prepared.id,
            holding_id: target.as_str(),
            filename: &prepared.validated.filename,
            mime: &prepared.validated.mime,
            size: i64::try_from(command.bytes.len()).unwrap_or(i64::MAX),
            sha: &prepared.sha,
            actor_id: actor.user_id.as_str(),
            now,
            object_key: &prepared.object_key,
            detected: &prepared.validated.mime,
        })
        .await?;
    Ok(UploadOutcome::Created {
        id: prepared.id.clone(),
    })
}

pub async fn upload_evidence<
    R: BillingEvidenceTransferRepository,
    S: EvidenceByteStore + ?Sized,
    P: EvidenceIntakePorts + ?Sized,
>(
    repository: &mut R,
    store: &S,
    intake: &P,
    actor: &BillingActor,
    target: &HoldingId,
    command: &UploadEvidence,
    now: TimestampMillis,
) -> Result<UploadOutcome, R::Error> {
    match prepare_upload(repository, intake, actor, target, command, now).await? {
        UploadPreparation::Replay(outcome) => Ok(outcome),
        UploadPreparation::Ready(prepared) => {
            store_upload(store, intake, &prepared, command)
                .await
                .map_err(R::Error::from)?;
            retain_upload(repository, actor, target, &prepared, command, now).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::evidence_transfer::EvidenceSource;
    use erpx_platform_shared_server::public::{AssignmentId, RecordId, UserId};
    use std::sync::Mutex;

    struct FakeRepo {
        scoped: Option<EvidenceSource>,
        existing: Option<EvidenceSource>,
        account: bool,
        retained: Mutex<Vec<String>>,
        access: Mutex<Vec<String>>,
    }

    impl BillingEvidenceTransferRepository for FakeRepo {
        type Error = BusinessError;
        fn digest_text<'a>(&'a mut self, value: &'a str) -> BillingFuture<'a, String, BusinessError> {
            Box::pin(async move { Ok(format!("id-{value}")) })
        }
        fn digest_bytes<'a>(&'a mut self, bytes: &'a [u8]) -> BillingFuture<'a, String, BusinessError> {
            Box::pin(async move { Ok(format!("sha{}", bytes.len())) })
        }
        fn scoped_evidence<'a>(
            &'a mut self,
            _id: &'a str,
            _h: &'a HoldingId,
        ) -> BillingFuture<'a, Option<EvidenceSource>, BusinessError> {
            Box::pin(async move { Ok(self.scoped.clone()) })
        }
        fn existing_evidence<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> BillingFuture<'a, Option<EvidenceSource>, BusinessError> {
            Box::pin(async move { Ok(self.existing.clone()) })
        }
        fn billing_account_exists<'a>(
            &'a mut self,
            _h: &'a HoldingId,
        ) -> BillingFuture<'a, bool, BusinessError> {
            Box::pin(async move { Ok(self.account) })
        }
        fn retain_quarantine<'a>(
            &'a mut self,
            facts: &'a RetainQuarantine<'a>,
        ) -> BillingFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.retained
                    .lock()
                    .unwrap()
                    .push(format!("{}:{}", facts.id, facts.object_key));
                Ok(())
            })
        }
        fn append_access<'a>(
            &'a mut self,
            event: &'a ValidatedAccessEvent,
            _a: &'a BillingActor,
            _t: &'a HoldingId,
            _n: TimestampMillis,
        ) -> BillingFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.access
                    .lock()
                    .unwrap()
                    .push(format!("{}:{}", event.outcome, event.reason));
                Ok(())
            })
        }
    }

    struct FakeStore {
        object: Option<Vec<u8>>,
        saved: bool,
        head: Option<String>,
    }

    impl EvidenceByteStore for FakeStore {
        fn get<'a>(&'a self, _k: &'a str) -> BillingFuture<'a, Option<Vec<u8>>, BusinessError> {
            Box::pin(async move { Ok(self.object.clone()) })
        }
        fn head_sha<'a>(&'a self, _k: &'a str) -> BillingFuture<'a, Option<String>, BusinessError> {
            Box::pin(async move { Ok(self.head.clone()) })
        }
        fn put_if_absent<'a>(
            &'a self,
            _k: &'a str,
            _b: &'a [u8],
            _m: &'a str,
            _s: &'a str,
        ) -> BillingFuture<'a, bool, BusinessError> {
            Box::pin(async move { Ok(self.saved) })
        }
    }

    struct FakeIntake {
        read_only: bool,
        frozen: bool,
        scanner: bool,
        detected: Option<String>,
    }

    impl EvidenceIntakePorts for FakeIntake {
        fn read_only(&self) -> bool {
            self.read_only
        }
        fn uploads_frozen(&self) -> bool {
            self.frozen
        }
        fn scanner_ready<'a>(&'a self) -> BillingFuture<'a, bool, BusinessError> {
            Box::pin(async move { Ok(self.scanner) })
        }
        fn detect(&self, _b: &[u8], _m: &str) -> Option<String> {
            self.detected.clone()
        }
    }

    fn now() -> TimestampMillis {
        TimestampMillis::new(1_700_000_000_000)
    }

    fn actor(platform: bool, role: &str) -> BillingActor {
        BillingActor {
            user_id: UserId::new("u-admin").unwrap(),
            assignment_id: AssignmentId::new("a-1").unwrap(),
            holding_id: Some(HoldingId::new("h001").unwrap()),
            platform,
            role: role.into(),
            expires_at: None,
        }
    }

    fn source(state: &str) -> EvidenceSource {
        EvidenceSource {
            id: "ev-1".into(),
            holding_id: "h001".into(),
            object_key: Some("h001/quarantine/ev-1/original".into()),
            size: 3,
            sha256: "sha3".into(),
            source_state: state.into(),
            mime: "application/pdf".into(),
            filename: "a.pdf".into(),
        }
    }

    fn repo(scoped: Option<EvidenceSource>) -> FakeRepo {
        FakeRepo {
            scoped,
            existing: None,
            account: true,
            retained: Mutex::new(Vec::new()),
            access: Mutex::new(Vec::new()),
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn upload_cmd() -> UploadEvidence {
        UploadEvidence {
            key: erpx_platform_shared_server::public::CommandKey::new("billing:evidence:1").unwrap(),
            mime: "application/pdf".into(),
            filename: "a.pdf".into(),
            bytes: vec![1, 2, 3],
        }
    }

    fn intake() -> FakeIntake {
        FakeIntake {
            read_only: false,
            frozen: false,
            scanner: true,
            detected: Some("application/pdf".into()),
        }
    }

    #[test]
    fn download_audits_denied_unavailable_and_allowed() {
        let target = HoldingId::new("h001").unwrap();
        let cmd = DownloadEvidence { evidence_id: "ev-1".into() };
        let mut denied = repo(Some(source("quarantined")));
        let outcome = block_on(download_evidence(
            &mut denied,
            &FakeStore { object: Some(vec![9]), saved: true, head: None },
            &actor(true, "platform_admin"),
            &target,
            &cmd,
            "billing-access-1",
            now(),
        ))
        .unwrap();
        assert_eq!(outcome, DownloadOutcome::Denied(evidence_not_available()));
        assert_eq!(denied.access.lock().unwrap().as_slice(), ["denied:EVIDENCE_NOT_AVAILABLE"]);

        let mut allowed = repo(Some(source("available")));
        let got = block_on(download_evidence(
            &mut allowed,
            &FakeStore { object: Some(vec![9]), saved: true, head: None },
            &actor(true, "platform_auditor"),
            &target,
            &cmd,
            "billing-access-2",
            now(),
        ))
        .unwrap();
        let DownloadOutcome::Allowed(got) = got else {
            panic!("expected allowed download");
        };
        assert_eq!(got.bytes, vec![9]);
        assert_eq!(allowed.access.lock().unwrap().as_slice(), ["allowed:"]);
    }

    #[test]
    fn download_missing_file_and_holding_owner_denied() {
        let target = HoldingId::new("h001").unwrap();
        let cmd = DownloadEvidence { evidence_id: "ev-1".into() };
        let mut missing = repo(Some(source("available")));
        let outcome = block_on(download_evidence(
            &mut missing,
            &FakeStore { object: None, saved: true, head: None },
            &actor(true, "platform_admin"),
            &target,
            &cmd,
            "billing-access-3",
            now(),
        ))
        .unwrap();
        assert_eq!(outcome, DownloadOutcome::Denied(evidence_file_unavailable()));
        assert_eq!(missing.access.lock().unwrap().as_slice(), ["denied:FILE_UNAVAILABLE"]);

        let mut owner = repo(Some(source("available")));
        let err = block_on(download_evidence(
            &mut owner,
            &FakeStore { object: Some(vec![9]), saved: true, head: None },
            &actor(false, "holding_owner"),
            &target,
            &cmd,
            "billing-access-4",
            now(),
        ))
        .unwrap_err();
        assert_eq!(err.message, "Evidence is private to Platform billing.");
    }

    #[test]
    fn upload_created_replay_conflict_and_gates() {
        let target = HoldingId::new("h001").unwrap();
        let store = FakeStore { object: None, saved: true, head: None };
        let mut created = repo(None);
        let outcome = block_on(upload_evidence(
            &mut created, &store, &intake(), &actor(true, "platform_admin"), &target, &upload_cmd(), now(),
        ))
        .unwrap();
        assert_eq!(outcome.http_status(), 202);
        assert_eq!(outcome.state(), "quarantined");
        assert_eq!(created.retained.lock().unwrap().len(), 1);

        let mut replay = repo(None);
        replay.existing = Some(source("available"));
        replay.existing.as_mut().unwrap().sha256 = "sha3".into();
        // Fake digest_text yields "id-h001:u-admin:billing:evidence:1"; replay id is old.id.
        let outcome = block_on(upload_evidence(
            &mut replay, &store, &intake(), &actor(true, "platform_admin"), &target, &upload_cmd(), now(),
        ))
        .unwrap();
        assert_eq!(outcome, UploadOutcome::Replay { id: "ev-1".into(), state: "available".into(), pending: false });
        assert_eq!(outcome.http_status(), 200);

        let mut conflict = repo(None);
        let mut old = source("available");
        old.sha256 = "other".into();
        conflict.existing = Some(old);
        let err = block_on(upload_evidence(
            &mut conflict, &store, &intake(), &actor(true, "platform_admin"), &target, &upload_cmd(), now(),
        ))
        .unwrap_err();
        assert_eq!(err.code, "KEY_CONFLICT");

        let mut no_account = repo(None);
        no_account.account = false;
        let err = block_on(upload_evidence(
            &mut no_account, &store, &intake(), &actor(true, "platform_admin"), &target, &upload_cmd(), now(),
        ))
        .unwrap_err();
        assert_eq!(err.code, "ACCOUNT_REQUIRED");

        let frozen = FakeIntake { frozen: true, ..intake() };
        let mut gated = repo(None);
        let err = block_on(upload_evidence(
            &mut gated, &store, &frozen, &actor(true, "platform_admin"), &target, &upload_cmd(), now(),
        ))
        .unwrap_err();
        assert_eq!(err.code, "ATTACHMENT_UPLOAD_FREEZE");
    }

    #[test]
    fn upload_replay_rejects_foreign_holding_and_stale_size() {
        let target = HoldingId::new("h001").unwrap();
        let store = FakeStore { object: None, saved: true, head: None };

        let mut foreign = repo(None);
        let mut old = source("available");
        old.holding_id = "h002".into();
        foreign.existing = Some(old);
        let err = block_on(upload_evidence(
            &mut foreign, &store, &intake(), &actor(true, "platform_admin"), &target, &upload_cmd(), now(),
        ))
        .unwrap_err();
        assert_eq!(err.code, "KEY_CONFLICT");
        assert!(foreign.retained.lock().unwrap().is_empty());

        let mut stale = repo(None);
        let mut old = source("available");
        old.size = 4;
        stale.existing = Some(old);
        let err = block_on(upload_evidence(
            &mut stale, &store, &intake(), &actor(true, "platform_admin"), &target, &upload_cmd(), now(),
        ))
        .unwrap_err();
        assert_eq!(err.code, "KEY_CONFLICT");
        assert!(stale.retained.lock().unwrap().is_empty());

        let mut foreign_download = repo(Some(source("available")));
        foreign_download.scoped.as_mut().unwrap().holding_id = "h002".into();
        let err = block_on(download_evidence(
            &mut foreign_download,
            &FakeStore { object: Some(vec![9]), saved: true, head: None },
            &actor(true, "platform_admin"),
            &target,
            &DownloadEvidence { evidence_id: "ev-1".into() },
            "billing-access-foreign",
            now(),
        ))
        .unwrap_err();
        assert_eq!(err.code, "NOT_FOUND");
        assert!(foreign_download.access.lock().unwrap().is_empty());
    }

    #[test]
    fn fail_closed_defaults_deny_intake_and_store() {
        let target = HoldingId::new("h001").unwrap();
        let mut r = repo(None);
        let err = block_on(upload_evidence(
            &mut r,
            &UnavailableEvidenceByteStore,
            &FailClosedEvidenceIntake,
            &actor(true, "platform_admin"),
            &target,
            &upload_cmd(),
            now(),
        ))
        .unwrap_err();
        assert_eq!(err.code, "ATTACHMENTS_READ_ONLY");

        let mut r2 = repo(Some(source("available")));
        let err = block_on(download_evidence(
            &mut r2,
            &UnavailableEvidenceByteStore,
            &actor(true, "platform_admin"),
            &target,
            &DownloadEvidence { evidence_id: "ev-1".into() },
            "billing-access-9",
            now(),
        ))
        .unwrap_err();
        assert_eq!(err.code, "BILLING_EVIDENCE_STORE_UNAVAILABLE");
        let _ = RecordId::new("x").unwrap();
    }
}
