//! Application use case for the native anonymous public-form submission.
//!
//! Pure orchestration over a caller-owned unit (the composition owns the
//! serializable Holding transaction and the same-unit purchase witness).
//! The step order and error codes mirror the retired TypeScript pair
//! (`application/public-submission.ts` inside `withMarketingPublicSubmission`),
//! with the route-level form load folded in front so a retired or
//! presentation-withdrawn form answers 404 even for a receipt replay.
//! Every write happens only after all checks pass; any error rolls the
//! caller's transaction back, including the rate-limit charge.
use super::domain::{Body, Form, Refs};
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin};

pub type UnitFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredReceipt {
    pub request_hash: String,
    pub candidate_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Receipt {
    pub id: String,
    pub status: &'static str,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub form_id: String,
    pub versioned: bool,
    pub key: String,
    pub ip: String,
    pub body: Body,
}

/// One anonymous-submission unit of work on the caller's connection.
/// Implementations execute the registered owner statements only.
pub trait Unit: Send {
    fn form<'a>(&'a mut self, form_id: &'a str) -> UnitFuture<'a, Option<Form>>;
    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
        company_id: &'a str,
    ) -> UnitFuture<'a, Option<StoredReceipt>>;
    fn presentation_ready<'a>(
        &'a mut self,
        company_id: &'a str,
        refs: &'a Refs,
    ) -> UnitFuture<'a, bool>;
    fn rate_count<'a>(&'a mut self, rate_key: &'a str, bucket: i64) -> UnitFuture<'a, i64>;
    fn branch<'a>(&'a mut self, company_id: &'a str) -> UnitFuture<'a, Option<String>>;
    fn campaign_exists<'a>(
        &'a mut self,
        campaign_id: &'a str,
        company_id: &'a str,
    ) -> UnitFuture<'a, bool>;
    fn candidate_id<'a>(&'a mut self) -> UnitFuture<'a, String>;
    fn insert_candidate<'a>(
        &'a mut self,
        id: &'a str,
        form: &'a Form,
        body: &'a Body,
        branch_id: &'a str,
        attribution: &'a str,
        now_ms: i64,
    ) -> UnitFuture<'a, ()>;
    fn insert_engagement<'a>(
        &'a mut self,
        id: &'a str,
        form: &'a Form,
        now_ms: i64,
    ) -> UnitFuture<'a, ()>;
    fn retain_receipt<'a>(
        &'a mut self,
        key: &'a str,
        request_hash: &'a str,
        candidate_id: &'a str,
        now_ms: i64,
    ) -> UnitFuture<'a, ()>;
    fn clear_assertions<'a>(&'a mut self, key: &'a str) -> UnitFuture<'a, ()>;
    fn digest<'a>(&'a mut self, value: &'a str) -> UnitFuture<'a, String>;
}

/// Submit one consented anonymous form. `now_ms` is the caller's clock
/// reading so the whole unit shares one timestamp, as in the TS writer.
pub async fn submit<U: Unit + ?Sized>(
    unit: &mut U,
    request: &Request,
    now_ms: i64,
) -> Result<Receipt, BusinessError> {
    use super::domain;
    let form = unit
        .form(&request.form_id)
        .await?
        .ok_or_else(domain::missing)?;
    if form.status != "active" {
        return Err(domain::missing());
    }
    let refs = domain::refs(&form.configuration_json)?;
    if !refs.consent_required {
        return Err(domain::missing());
    }
    if !unit.presentation_ready(&form.company_id, &refs).await? {
        return Err(domain::not_ready());
    }
    let request_hash = unit
        .digest(&domain::hash_preimage(&form, &request.body))
        .await?;
    let rate_key = unit.digest(&format!("{}:{}", form.id, request.ip)).await?;
    if let Some(prior) = unit.receipt(&request.key, &form.company_id).await? {
        if prior.request_hash != request_hash {
            let replay = match request.body.form_version.filter(|version| *version >= 1) {
                Some(version) if version != form.version => {
                    let original = Form {
                        version,
                        ..form.clone()
                    };
                    unit.digest(&domain::hash_preimage(&original, &request.body))
                        .await?
                        == prior.request_hash
                }
                _ => false,
            };
            if !replay {
                return Err(domain::conflict());
            }
        }
        return Ok(Receipt {
            id: prior.candidate_id,
            status: "pending",
        });
    }
    if request.versioned && request.body.form_version.is_none() {
        return Err(domain::version_required());
    }
    if request
        .body
        .form_version
        .is_some_and(|version| version != form.version)
    {
        return Err(domain::changed());
    }
    let current = unit.form(&request.form_id).await?;
    if !current.as_ref().is_some_and(|row| {
        row.status == "active"
            && row.version == form.version
            && row.configuration_json == form.configuration_json
            && row.company_id == form.company_id
    }) {
        return Err(domain::changed());
    }
    if !unit.presentation_ready(&form.company_id, &refs).await? {
        return Err(domain::not_ready());
    }
    let bucket = now_ms.div_euclid(60_000);
    if unit.rate_count(&rate_key, bucket).await? > 5 {
        return Err(domain::rate_limited());
    }
    let branch_id = unit
        .branch(&form.company_id)
        .await?
        .ok_or_else(domain::branch_required)?;
    if let Some(campaign_id) = &request.body.campaign_id
        && !unit.campaign_exists(campaign_id, &form.company_id).await?
    {
        return Err(domain::campaign_unknown());
    }
    let id = unit.candidate_id().await?;
    let attribution = domain::attribution(&request.body, &form);
    unit.insert_candidate(&id, &form, &request.body, &branch_id, &attribution, now_ms)
        .await?;
    unit.insert_engagement(&id, &form, now_ms).await?;
    unit.retain_receipt(&request.key, &request_hash, &id, now_ms)
        .await?;
    unit.clear_assertions(&request.key).await?;
    Ok(Receipt {
        id,
        status: "pending",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public_forms::adapters::native_public_submission::domain::{self, Body, Form};
    use std::collections::HashMap;

    struct Fake {
        form: Option<Form>,
        ready: bool,
        receipt: Option<StoredReceipt>,
        count: i64,
        branch: Option<String>,
        campaign: bool,
        writes: Vec<&'static str>,
        hashes: HashMap<String, String>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                form: Some(Form {
                    id: "form-1".into(),
                    company_id: "co-1".into(),
                    version: 2,
                    status: "active".into(),
                    configuration_json: "{\"consentRequired\":true}".into(),
                }),
                ready: true,
                receipt: None,
                count: 1,
                branch: Some("branch-1".into()),
                campaign: true,
                writes: Vec::new(),
                hashes: HashMap::new(),
            }
        }
    }

    impl Unit for Fake {
        fn form<'a>(&'a mut self, _: &'a str) -> UnitFuture<'a, Option<Form>> {
            let form = self.form.clone();
            Box::pin(async move { Ok(form) })
        }
        fn receipt<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
        ) -> UnitFuture<'a, Option<StoredReceipt>> {
            let receipt = self.receipt.clone();
            Box::pin(async move { Ok(receipt) })
        }
        fn presentation_ready<'a>(&'a mut self, _: &'a str, _: &'a Refs) -> UnitFuture<'a, bool> {
            let ready = self.ready;
            Box::pin(async move { Ok(ready) })
        }
        fn rate_count<'a>(&'a mut self, _: &'a str, _: i64) -> UnitFuture<'a, i64> {
            let count = self.count;
            Box::pin(async move { Ok(count) })
        }
        fn branch<'a>(&'a mut self, _: &'a str) -> UnitFuture<'a, Option<String>> {
            let branch = self.branch.clone();
            Box::pin(async move { Ok(branch) })
        }
        fn campaign_exists<'a>(&'a mut self, _: &'a str, _: &'a str) -> UnitFuture<'a, bool> {
            let ok = self.campaign;
            Box::pin(async move { Ok(ok) })
        }
        fn candidate_id<'a>(&'a mut self) -> UnitFuture<'a, String> {
            Box::pin(async move { Ok("marketing-candidate-fixed".into()) })
        }
        fn insert_candidate<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a Form,
            _: &'a Body,
            _: &'a str,
            _: &'a str,
            _: i64,
        ) -> UnitFuture<'a, ()> {
            self.writes.push("candidate");
            Box::pin(async move { Ok(()) })
        }
        fn insert_engagement<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a Form,
            _: i64,
        ) -> UnitFuture<'a, ()> {
            self.writes.push("engagement");
            Box::pin(async move { Ok(()) })
        }
        fn retain_receipt<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: i64,
        ) -> UnitFuture<'a, ()> {
            self.writes.push("receipt");
            Box::pin(async move { Ok(()) })
        }
        fn clear_assertions<'a>(&'a mut self, _: &'a str) -> UnitFuture<'a, ()> {
            self.writes.push("clear");
            Box::pin(async move { Ok(()) })
        }
        fn digest<'a>(&'a mut self, value: &'a str) -> UnitFuture<'a, String> {
            let digest = self
                .hashes
                .entry(value.to_owned())
                .or_insert_with(|| format!("h{value:?}"))
                .clone();
            Box::pin(async move { Ok(digest) })
        }
    }

    fn request() -> Request {
        Request {
            form_id: "form-1".into(),
            versioned: true,
            key: "public-key-123456".into(),
            ip: "local".into(),
            body: Body {
                contact_name: "Test guest".into(),
                contact_detail: "guest@example.invalid".into(),
                brief: "Room inquiry".into(),
                consent_accepted: true,
                source: "hotel site".into(),
                campaign_id: None,
                form_version: Some(2),
            },
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        use std::task::{Context, Poll, Waker};
        let mut future = Box::pin(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn happy_path_writes_candidate_engagement_receipt_in_order() {
        let mut fake = Fake::new();
        let receipt = block_on(submit(&mut fake, &request(), 60_000)).unwrap();
        assert_eq!(receipt.id, "marketing-candidate-fixed");
        assert_eq!(receipt.status, "pending");
        assert_eq!(fake.writes, ["candidate", "engagement", "receipt", "clear"]);
    }

    #[test]
    fn replay_returns_prior_and_conflict_on_changed_body() {
        let mut fake = Fake::new();
        let form = fake.form.clone().unwrap();
        let hash = format!("h{:?}", domain::hash_preimage(&form, &request().body));
        fake.receipt = Some(StoredReceipt {
            request_hash: hash.clone(),
            candidate_id: "marketing-candidate-old".into(),
        });
        let receipt = block_on(submit(&mut fake, &request(), 60_000)).unwrap();
        assert_eq!(receipt.id, "marketing-candidate-old");
        assert!(fake.writes.is_empty());
        let mut changed_req = request();
        changed_req.body.brief = "Changed brief".into();
        assert_eq!(
            block_on(submit(&mut fake, &changed_req, 60_000))
                .unwrap_err()
                .code,
            "IDEMPOTENCY_CONFLICT"
        );
    }

    #[test]
    fn replay_after_form_version_drift_returns_prior_without_writes() {
        let mut fake = Fake::new();
        let original = fake.form.clone().unwrap();
        let hash = format!("h{:?}", domain::hash_preimage(&original, &request().body));
        fake.receipt = Some(StoredReceipt {
            request_hash: hash,
            candidate_id: "marketing-candidate-old".into(),
        });
        fake.form.as_mut().unwrap().version = 3;
        let receipt = block_on(submit(&mut fake, &request(), 60_000)).unwrap();
        assert_eq!(receipt.id, "marketing-candidate-old");
        assert_eq!(receipt.status, "pending");
        assert!(fake.writes.is_empty());
    }

    #[test]
    fn changed_body_after_form_version_drift_still_conflicts() {
        let mut fake = Fake::new();
        let original = fake.form.clone().unwrap();
        let hash = format!("h{:?}", domain::hash_preimage(&original, &request().body));
        fake.receipt = Some(StoredReceipt {
            request_hash: hash,
            candidate_id: "marketing-candidate-old".into(),
        });
        fake.form.as_mut().unwrap().version = 3;
        let mut changed_req = request();
        changed_req.body.brief = "Changed brief".into();
        assert_eq!(
            block_on(submit(&mut fake, &changed_req, 60_000))
                .unwrap_err()
                .code,
            "IDEMPOTENCY_CONFLICT"
        );
        assert!(fake.writes.is_empty());
    }

    #[test]
    fn drift_replay_without_client_version_still_conflicts() {
        let mut fake = Fake::new();
        let form = fake.form.clone().unwrap();
        let mut original_req = request();
        original_req.body.form_version = None;
        let hash = format!(
            "h{:?}",
            domain::hash_preimage(&form, &original_req.body)
        );
        fake.receipt = Some(StoredReceipt {
            request_hash: hash,
            candidate_id: "marketing-candidate-old".into(),
        });
        fake.form.as_mut().unwrap().version = 3;
        let mut retry_req = request();
        retry_req.body.form_version = None;
        assert_eq!(
            block_on(submit(&mut fake, &retry_req, 60_000))
                .unwrap_err()
                .code,
            "IDEMPOTENCY_CONFLICT"
        );
        assert!(fake.writes.is_empty());
    }

    #[test]
    fn guards_keep_exact_codes() {
        let mut fake = Fake::new();
        fake.form = None;
        assert_eq!(
            block_on(submit(&mut fake, &request(), 0)).unwrap_err().code,
            "FORM_NOT_FOUND"
        );

        let mut fake = Fake::new();
        fake.ready = false;
        assert_eq!(
            block_on(submit(&mut fake, &request(), 0)).unwrap_err().code,
            "FORM_NOT_READY"
        );

        let mut fake = Fake::new();
        let mut req = request();
        req.body.form_version = None;
        assert_eq!(
            block_on(submit(&mut fake, &req, 0)).unwrap_err().code,
            "FORM_VERSION_REQUIRED"
        );

        let mut fake = Fake::new();
        let mut req = request();
        req.body.form_version = Some(1);
        assert_eq!(
            block_on(submit(&mut fake, &req, 0)).unwrap_err().code,
            "FORM_CHANGED"
        );

        let mut fake = Fake::new();
        fake.count = 6;
        assert_eq!(
            block_on(submit(&mut fake, &request(), 0)).unwrap_err().code,
            "FORM_RATE_LIMIT"
        );
        assert!(fake.writes.is_empty());

        let mut fake = Fake::new();
        fake.branch = None;
        assert_eq!(
            block_on(submit(&mut fake, &request(), 0)).unwrap_err().code,
            "FORM_BRANCH_REQUIRED"
        );

        let mut fake = Fake::new();
        fake.campaign = false;
        let mut req = request();
        req.body.campaign_id = Some("campaign-x".into());
        assert_eq!(
            block_on(submit(&mut fake, &req, 0)).unwrap_err().code,
            "CAMPAIGN_UNKNOWN"
        );
    }

    #[test]
    fn retired_form_answers_not_found_even_for_a_receipt_replay() {
        let mut fake = Fake::new();
        let form = fake.form.clone().unwrap();
        let hash = format!("h{:?}", domain::hash_preimage(&form, &request().body));
        fake.receipt = Some(StoredReceipt {
            request_hash: hash,
            candidate_id: "marketing-candidate-old".into(),
        });
        fake.form.as_mut().unwrap().status = "retired".into();
        assert_eq!(
            block_on(submit(&mut fake, &request(), 0)).unwrap_err().code,
            "FORM_NOT_FOUND"
        );
        assert!(fake.writes.is_empty());
    }

    #[test]
    fn malformed_presentation_references_keep_presentation_invalid() {
        let mut fake = Fake::new();
        fake.form.as_mut().unwrap().configuration_json =
            "{\"consentRequired\":true,\"contentAssetId\":\"c1\"}".into();
        assert_eq!(
            block_on(submit(&mut fake, &request(), 0)).unwrap_err().code,
            "MARKETING_PRESENTATION_INVALID"
        );
        assert!(fake.writes.is_empty());
    }
}
