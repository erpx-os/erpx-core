use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_talent_server::public::attachment_lease::{
    ActorIdentity, ActorRef, AttachmentLeasePort, DeniedAudit, Image, LeaseError, LeaseOutcome,
    PortFuture, ReadDenial, ReadFault, Route, Source, TalentTarget, assert_route,
    denial_authority_matches, is_talent_target, run_attachment_lease, single_new_denial,
};
use std::collections::{HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

fn route() -> Route {
    Route::new(
        "set-1".into(),
        TalentTarget::Candidate,
        "cand-1".into(),
        "cv".into(),
        "document".into(),
        None,
    )
    .unwrap()
}

fn source() -> Source {
    Source::new(route(), "witness-1".into()).unwrap()
}

fn actor() -> ActorRef {
    ActorRef::new("company-1".into(), "user-1".into()).unwrap()
}

fn identity() -> ActorIdentity {
    ActorIdentity::new("actor-json-1".into()).unwrap()
}

fn audit(id: &str, reason: &str, witness: &str) -> DeniedAudit {
    DeniedAudit::new(id.into(), reason.into(), witness.into()).unwrap()
}

fn denial(status: u16, code: &str) -> ReadDenial {
    ReadDenial::new(status, code.into()).unwrap()
}

struct Fake {
    transactional: bool,
    events: Mutex<Vec<&'static str>>,
    sources: Mutex<VecDeque<Option<Source>>>,
    images: Mutex<VecDeque<Option<Image>>>,
    witnesses: Mutex<VecDeque<Option<String>>>,
    audits: Mutex<VecDeque<Vec<DeniedAudit>>>,
    identities: Mutex<VecDeque<ActorIdentity>>,
    scope: bool,
    read: Result<Vec<u8>, ReadFault>,
    authorize_err: Option<BusinessError>,
    reader_err: Option<BusinessError>,
}

impl Fake {
    fn base() -> Self {
        Self {
            transactional: true,
            events: Mutex::new(Vec::new()),
            sources: Mutex::new(VecDeque::from([Some(source()), Some(source())])),
            images: Mutex::new(VecDeque::from([
                Some(Image("image-1".into())),
                Some(Image("image-1".into())),
            ])),
            witnesses: Mutex::new(VecDeque::new()),
            audits: Mutex::new(VecDeque::from([vec![]])),
            identities: Mutex::new(VecDeque::from([identity(), identity(), identity()])),
            scope: true,
            read: Ok(b"bytes".to_vec()),
            authorize_err: None,
            reader_err: None,
        }
    }

    fn mark(&self, name: &'static str) {
        self.events.lock().unwrap().push(name);
    }

    fn events(&self) -> Vec<&'static str> {
        self.events.lock().unwrap().clone()
    }
}

fn ok<'a, T: Send + 'a>(value: T) -> PortFuture<'a, T> {
    Box::pin(async move { Ok(value) })
}

impl AttachmentLeasePort for Fake {
    fn is_transactional(&self) -> bool {
        self.transactional
    }
    fn lock_purchase_first<'a>(&'a self, _actor: &'a ActorRef) -> PortFuture<'a, ()> {
        self.mark("purchase_first");
        ok(())
    }
    fn lock_settlement<'a>(&'a self) -> PortFuture<'a, ()> {
        self.mark("settlement");
        ok(())
    }
    fn lock_sources_batch<'a>(&'a self) -> PortFuture<'a, ()> {
        self.mark("sources_batch");
        ok(())
    }
    fn lock_queued_authority<'a>(&'a self) -> PortFuture<'a, ()> {
        self.mark("queued");
        ok(())
    }
    fn lock_scheduled<'a>(&'a self) -> PortFuture<'a, ()> {
        self.mark("scheduled");
        ok(())
    }
    fn lock_purchase_rest<'a>(&'a self) -> PortFuture<'a, ()> {
        self.mark("purchase_rest");
        ok(())
    }
    fn read_source<'a>(
        &'a self,
        _actor: &'a ActorRef,
        _link_id: &'a str,
    ) -> PortFuture<'a, Option<Source>> {
        self.mark("read_source");
        ok(self.sources.lock().unwrap().pop_front().unwrap_or(None))
    }
    fn read_image<'a>(
        &'a self,
        _actor: &'a ActorRef,
        _target: TalentTarget,
        _target_id: &'a str,
    ) -> PortFuture<'a, Option<Image>> {
        self.mark("read_image");
        ok(self.images.lock().unwrap().pop_front().unwrap_or(None))
    }
    fn actor_scope_exists<'a>(&'a self, _actor: &'a ActorRef) -> PortFuture<'a, bool> {
        self.mark("scope");
        ok(self.scope)
    }
    fn denial_authority_witness<'a>(
        &'a self,
        _actor: &'a ActorRef,
    ) -> PortFuture<'a, Option<String>> {
        self.mark("witness");
        ok(self.witnesses.lock().unwrap().pop_front().unwrap_or(None))
    }
    fn denied_audits<'a>(
        &'a self,
        _actor: &'a ActorRef,
        _link_id: &'a str,
    ) -> PortFuture<'a, Vec<DeniedAudit>> {
        self.mark("audits");
        ok(self.audits.lock().unwrap().pop_front().unwrap_or_default())
    }
    fn flush_effects<'a>(&'a self) -> PortFuture<'a, ()> {
        self.mark("flush");
        ok(())
    }
    fn require_reader_current<'a>(&'a self, _actor: &'a ActorRef) -> PortFuture<'a, ()> {
        self.mark("reader_current");
        match &self.reader_err {
            Some(e) => Box::pin(async move { Err(e.clone()) }),
            None => ok(()),
        }
    }
    fn authorize_source<'a>(&'a self, _source: &'a Source) -> PortFuture<'a, ()> {
        self.mark("authorize");
        match &self.authorize_err {
            Some(e) => Box::pin(async move { Err(e.clone()) }),
            None => ok(()),
        }
    }
    fn actor_identity_now<'a>(&'a self) -> PortFuture<'a, ActorIdentity> {
        self.mark("identity");
        ok(self
            .identities
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(identity))
    }
    fn read_bytes<'a>(
        &'a self,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, ReadFault>> + Send + 'a>> {
        self.mark("read_bytes");
        match &self.read {
            Ok(bytes) => {
                let bytes = bytes.clone();
                Box::pin(async move { Ok(bytes) })
            }
            Err(fault) => {
                let fault = fault.clone();
                Box::pin(async move { Err(fault) })
            }
        }
    }
}

async fn run(fake: &Fake) -> Result<LeaseOutcome, LeaseError> {
    run_attachment_lease(fake, &actor(), &identity(), "link-1", &route()).await
}

fn denial_fake(code: &str, status: u16) -> Fake {
    let old = audit("a0", "OTHER", "w0");
    let fresh = audit("a1", code, "wa1");
    let mut fake = Fake::base();
    fake.scope = false;
    fake.witnesses = Mutex::new(VecDeque::from([Some("dw-1".into()), Some("dw-1".into())]));
    fake.audits = Mutex::new(VecDeque::from([
        vec![old.clone()],
        vec![old.clone(), fresh.clone()],
        vec![old, fresh],
    ]));
    fake.read = Err(ReadFault::Denial(denial(status, code)));
    fake
}

#[test]
fn target_mapping_and_image_kinds() {
    assert_eq!(
        TalentTarget::from_type("talent_candidate"),
        Some(TalentTarget::Candidate)
    );
    assert_eq!(
        TalentTarget::from_type("talent_offer"),
        Some(TalentTarget::Offer)
    );
    assert_eq!(TalentTarget::from_type("product"), None);
    assert!(is_talent_target("talent_offer"));
    assert!(!is_talent_target("talent_candidates"));
    assert_eq!(
        TalentTarget::Candidate.image_kind(),
        "talent_rd_attachment_read_candidate"
    );
    assert_eq!(
        TalentTarget::Offer.image_kind(),
        "talent_rd_attachment_read_offer"
    );
    assert_eq!(TalentTarget::Offer.type_str(), "talent_offer");
}

#[test]
fn denial_qualifies_matrix() {
    assert!(denial(403, "ANY").qualifies());
    assert!(denial(404, "ATTACHMENT_TARGET_NOT_FOUND").qualifies());
    assert!(denial(423, "ATTACHMENT_NOT_AVAILABLE").qualifies());
    assert!(!denial(423, "OTHER").qualifies());
    assert!(denial(503, "FILE_UNAVAILABLE").qualifies());
    assert!(!denial(503, "OTHER").qualifies());
    assert!(!denial(409, "TALENT_FILE_READ_CHANGED").qualifies());
    assert!(!denial(500, "OTHER").qualifies());
}

#[test]
fn constructors_fail_closed_on_missing_data() {
    assert_eq!(Image::new("".into()), Err(LeaseError::Changed));
    assert_eq!(ActorIdentity::new("".into()), Err(LeaseError::Changed));
    assert_eq!(
        ActorRef::new("".into(), "user-1".into()),
        Err(LeaseError::Changed)
    );
    assert_eq!(Source::new(route(), "".into()), Err(LeaseError::Changed));
    assert_eq!(
        DeniedAudit::new("".into(), "R".into(), "w".into()),
        Err(LeaseError::Changed)
    );
    assert_eq!(
        Route::new(
            "".into(),
            TalentTarget::Offer,
            "offer-1".into(),
            "offer_document".into(),
            "document".into(),
            None,
        ),
        Err(LeaseError::Changed)
    );
    let with_ref = Route::new(
        "set-1".into(),
        TalentTarget::Candidate,
        "cand-1".into(),
        "cv".into(),
        "document".into(),
        Some("".into()),
    );
    assert_eq!(with_ref, Err(LeaseError::Changed));
}

#[test]
fn route_requires_all_six_fields_equal() {
    assert_eq!(assert_route(&route(), Some(&route())), Ok(()));
    assert_eq!(assert_route(&route(), None), Err(LeaseError::Changed));
    let mut changed = route();
    changed.component_ref = Some("ref-1".into());
    assert_eq!(
        assert_route(&route(), Some(&changed)),
        Err(LeaseError::Changed)
    );
    let mut changed = route();
    changed.purpose_key = "portfolio".into();
    assert_eq!(
        assert_route(&route(), Some(&changed)),
        Err(LeaseError::Changed)
    );
    let mut changed = route();
    changed.target = TalentTarget::Offer;
    assert_eq!(
        assert_route(&route(), Some(&changed)),
        Err(LeaseError::Changed)
    );
}

#[test]
fn single_new_denial_requires_exactly_one_matching_reason() {
    let checkpoint: HashSet<String> = ["a0".into()].into_iter().collect();
    let old = audit("a0", "OTHER", "w0");
    let fresh = audit("a1", "ATTACHMENT_TARGET_NOT_FOUND", "w1");
    let d = denial(404, "ATTACHMENT_TARGET_NOT_FOUND");
    assert_eq!(
        single_new_denial(&checkpoint, &[old.clone(), fresh.clone()], &d),
        Some(fresh.clone())
    );
    assert_eq!(single_new_denial(&checkpoint, &[old.clone()], &d), None);
    let second = audit("a2", "ATTACHMENT_TARGET_NOT_FOUND", "w2");
    assert_eq!(
        single_new_denial(&checkpoint, &[old.clone(), fresh, second], &d),
        None
    );
    let wrong_reason = audit("a1", "FORBIDDEN", "w1");
    assert_eq!(
        single_new_denial(&checkpoint, &[old, wrong_reason], &d),
        None
    );
    assert!(!denial_authority_matches(None, None));
    assert!(!denial_authority_matches(Some("w"), None));
    assert!(denial_authority_matches(Some("w"), Some("w")));
    assert!(!denial_authority_matches(Some("w1"), Some("w2")));
}

#[tokio::test]
async fn success_releases_bytes_after_revalidation_in_lease_order() {
    let fake = Fake::base();
    assert_eq!(
        run(&fake).await,
        Ok(LeaseOutcome::Released(b"bytes".to_vec()))
    );
    assert_eq!(
        fake.events(),
        [
            "purchase_first",
            "settlement",
            "sources_batch",
            "queued",
            "scheduled",
            "purchase_rest",
            "read_source",
            "read_image",
            "scope",
            "audits",
            "read_bytes",
            "flush",
            "identity",
            "reader_current",
            "authorize",
            "read_source",
            "read_image",
        ]
    );
}

#[tokio::test]
async fn non_transactional_fails_before_any_lock() {
    let mut fake = Fake::base();
    fake.transactional = false;
    assert_eq!(run(&fake).await, Err(LeaseError::TransactionRequired));
    assert!(fake.events().is_empty());
    assert_eq!(
        LeaseError::TransactionRequired.business().unwrap().code,
        "TALENT_FILE_READ_TRANSACTION_REQUIRED"
    );
}

#[tokio::test]
async fn missing_source_and_route_mismatch_read_no_bytes() {
    let mut fake = Fake::base();
    fake.sources = Mutex::new(VecDeque::from([None]));
    assert_eq!(run(&fake).await, Err(LeaseError::Changed));
    assert!(!fake.events().contains(&"read_bytes"));

    let mut fake = Fake::base();
    let mut drifted = route();
    drifted.set_id = "set-2".into();
    fake.sources = Mutex::new(VecDeque::from([Some(
        Source::new(drifted, "witness-1".into()).unwrap(),
    )]));
    assert_eq!(run(&fake).await, Err(LeaseError::Changed));
    assert!(!fake.events().contains(&"read_bytes"));
    assert_eq!(
        LeaseError::Changed.business().unwrap().code,
        "TALENT_FILE_READ_CHANGED"
    );
}

#[tokio::test]
async fn missing_or_drifted_image_releases_no_bytes() {
    let mut fake = Fake::base();
    fake.images = Mutex::new(VecDeque::from([None, None]));
    assert_eq!(run(&fake).await, Err(LeaseError::Changed));

    let mut fake = Fake::base();
    fake.images = Mutex::new(VecDeque::from([
        Some(Image("image-1".into())),
        Some(Image("image-2".into())),
    ]));
    assert_eq!(run(&fake).await, Err(LeaseError::Changed));
}

#[tokio::test]
async fn witness_drift_and_identity_mutation_are_changed() {
    let mut fake = Fake::base();
    fake.sources = Mutex::new(VecDeque::from([
        Some(source()),
        Some(Source::new(route(), "witness-2".into()).unwrap()),
    ]));
    assert_eq!(run(&fake).await, Err(LeaseError::Changed));

    let mut fake = Fake::base();
    fake.identities = Mutex::new(VecDeque::from([
        ActorIdentity::new("actor-json-2".into()).unwrap()
    ]));
    assert_eq!(run(&fake).await, Err(LeaseError::Changed));
    assert!(!fake.events().contains(&"authorize"));
}

#[tokio::test]
async fn authorize_failure_propagates_without_release() {
    let mut fake = Fake::base();
    let err = BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        "missing",
    );
    fake.authorize_err = Some(err.clone());
    assert_eq!(run(&fake).await, Err(LeaseError::Failure(err)));
}

#[tokio::test]
async fn reader_current_remaps_attachment_changed_only() {
    let mut fake = Fake::base();
    fake.reader_err = Some(BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_FILE_READ_CHANGED",
        "changed",
    ));
    assert_eq!(run(&fake).await, Err(LeaseError::Changed));

    let mut fake = Fake::base();
    let other = BusinessError::new(FailureKind::Unavailable, "GUARD_DOWN", "down");
    fake.reader_err = Some(other.clone());
    assert_eq!(run(&fake).await, Err(LeaseError::Failure(other)));
}

#[tokio::test]
async fn denial_with_single_witness_commits_without_bytes() {
    let fake = denial_fake("ATTACHMENT_TARGET_NOT_FOUND", 404);
    assert_eq!(
        run(&fake).await,
        Ok(LeaseOutcome::Denied(denial(
            404,
            "ATTACHMENT_TARGET_NOT_FOUND"
        )))
    );
    let events = fake.events();
    assert!(events.contains(&"flush"));
    assert!(!events.contains(&"authorize"));
    assert!(!events.contains(&"reader_current"));
    assert_eq!(events.iter().filter(|e| **e == "witness").count(), 2);
}

#[tokio::test]
async fn denial_with_current_scope_uses_reader_current() {
    let mut fake = denial_fake("FORBIDDEN", 403);
    fake.scope = true;
    fake.witnesses = Mutex::new(VecDeque::new());
    assert_eq!(
        run(&fake).await,
        Ok(LeaseOutcome::Denied(denial(403, "FORBIDDEN")))
    );
    let events = fake.events();
    assert!(events.contains(&"reader_current"));
    assert!(!events.contains(&"witness"));
}

#[tokio::test]
async fn denial_non_qualifying_rethrows_without_flush() {
    let fake = denial_fake("OTHER", 423);
    assert_eq!(
        run(&fake).await,
        Err(LeaseError::Rethrow(denial(423, "OTHER")))
    );
    assert!(!fake.events().contains(&"flush"));
}

#[tokio::test]
async fn denial_requires_exactly_one_new_matching_audit() {
    let mut fake = denial_fake("ATTACHMENT_TARGET_NOT_FOUND", 404);
    fake.audits = Mutex::new(VecDeque::from([
        vec![audit("a0", "OTHER", "w0")],
        vec![audit("a0", "OTHER", "w0")],
    ]));
    assert_eq!(
        run(&fake).await,
        Err(LeaseError::Rethrow(denial(
            404,
            "ATTACHMENT_TARGET_NOT_FOUND"
        )))
    );
    assert!(!fake.events().contains(&"flush"));

    let mut fake = denial_fake("ATTACHMENT_TARGET_NOT_FOUND", 404);
    fake.audits = Mutex::new(VecDeque::from([
        vec![audit("a0", "OTHER", "w0")],
        vec![
            audit("a0", "OTHER", "w0"),
            audit("a1", "ATTACHMENT_TARGET_NOT_FOUND", "w1"),
            audit("a2", "ATTACHMENT_TARGET_NOT_FOUND", "w2"),
        ],
    ]));
    assert_eq!(
        run(&fake).await,
        Err(LeaseError::Rethrow(denial(
            404,
            "ATTACHMENT_TARGET_NOT_FOUND"
        )))
    );

    let mut fake = denial_fake("ATTACHMENT_TARGET_NOT_FOUND", 404);
    fake.audits = Mutex::new(VecDeque::from([
        vec![audit("a0", "OTHER", "w0")],
        vec![
            audit("a0", "OTHER", "w0"),
            audit("a1", "SOME_OTHER_REASON", "w1"),
        ],
    ]));
    assert_eq!(
        run(&fake).await,
        Err(LeaseError::Rethrow(denial(
            404,
            "ATTACHMENT_TARGET_NOT_FOUND"
        )))
    );
}

#[tokio::test]
async fn denial_witness_drift_or_missing_is_changed() {
    let mut fake = denial_fake("ATTACHMENT_TARGET_NOT_FOUND", 404);
    fake.witnesses = Mutex::new(VecDeque::from([Some("dw-1".into()), Some("dw-2".into())]));
    assert_eq!(run(&fake).await, Err(LeaseError::Changed));

    let mut fake = denial_fake("ATTACHMENT_TARGET_NOT_FOUND", 404);
    fake.witnesses = Mutex::new(VecDeque::from([None, None]));
    assert_eq!(run(&fake).await, Err(LeaseError::Changed));
}

#[tokio::test]
async fn denial_audit_witness_drift_after_check_is_changed() {
    let mut fake = denial_fake("ATTACHMENT_TARGET_NOT_FOUND", 404);
    fake.audits = Mutex::new(VecDeque::from([
        vec![audit("a0", "OTHER", "w0")],
        vec![
            audit("a0", "OTHER", "w0"),
            audit("a1", "ATTACHMENT_TARGET_NOT_FOUND", "w1"),
        ],
        vec![
            audit("a0", "OTHER", "w0"),
            audit("a1", "ATTACHMENT_TARGET_NOT_FOUND", "w9"),
        ],
    ]));
    assert_eq!(run(&fake).await, Err(LeaseError::Changed));
}

#[tokio::test]
async fn non_denial_read_failure_propagates() {
    let mut fake = Fake::base();
    let err = BusinessError::new(FailureKind::Unavailable, "STORE_DOWN", "down");
    fake.read = Err(ReadFault::Failure(err.clone()));
    assert_eq!(run(&fake).await, Err(LeaseError::Failure(err)));
    assert!(!fake.events().contains(&"flush"));
}
