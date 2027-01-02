use crate::evidence::evidence_http::{
    EvidenceHttpBackend, EvidenceHttpFuture, EvidenceHttpRequest, EvidenceHttpResponse,
};
use crate::evidence::evidence_postgres::PgEvidenceRead;
use crate::evidence::application_evidence::search_evidence;
use crate::evidence::domain_evidence::{EvidenceActor, EvidenceEligibility, EvidenceQuery, EvidenceRow};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::json;
use std::sync::Arc;

pub const SESSION_CODE: &str = "PLANNING_EVIDENCE_SESSION_REQUIRED";

pub fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        SESSION_CODE,
        "Use a current Planning account session.",
    )
}

fn company_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PLANNING_EVIDENCE_COMPANY_INVALID",
        "Use the registered Holding Company.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLANNING_EVIDENCE_UNAVAILABLE",
        "The native Planning evidence service is unavailable.",
    )
}

pub trait EvidenceSession: Send + Sync {
    fn resolve<'a>(
        &'a self,
        request: EvidenceHttpRequest<'a>,
    ) -> EvidenceHttpFuture<'a, (EvidenceActor, EvidenceEligibility)>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyEvidenceSession;

impl EvidenceSession for DenyEvidenceSession {
    fn resolve<'a>(
        &'a self,
        _request: EvidenceHttpRequest<'a>,
    ) -> EvidenceHttpFuture<'a, (EvidenceActor, EvidenceEligibility)> {
        Box::pin(async move { Err(session_required()) })
    }
}

pub trait EvidenceTx: Send + Sync {
    fn search<'a>(
        &'a self,
        actor: &'a EvidenceActor,
        eligibility: &'a EvidenceEligibility,
        query: &'a EvidenceQuery,
    ) -> EvidenceHttpFuture<'a, Vec<EvidenceRow>>;
}

pub struct PgEvidenceTx {
    pool: DatabasePool,
}

impl PgEvidenceTx {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl EvidenceTx for PgEvidenceTx {
    fn search<'a>(
        &'a self,
        actor: &'a EvidenceActor,
        eligibility: &'a EvidenceEligibility,
        query: &'a EvidenceQuery,
    ) -> EvidenceHttpFuture<'a, Vec<EvidenceRow>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let actor = actor.clone();
        let eligibility = eligibility.clone();
        let query = query.clone();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let eligibility = eligibility.clone();
                let query = query.clone();
                Box::pin(async move {
                    let result = search_evidence(
                        &actor,
                        &eligibility,
                        &query,
                        &mut PgEvidenceRead::new(&mut *connection),
                    )
                    .await;
                    result.map_err(PgTransactionError::from)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

pub struct PgEvidenceHttpBackend {
    tx: Arc<dyn EvidenceTx>,
    session: Arc<dyn EvidenceSession>,
    company: CompanyId,
}

impl PgEvidenceHttpBackend {
    pub fn new(pool: DatabasePool, company: CompanyId, session: Arc<dyn EvidenceSession>) -> Self {
        Self::with_tx(Arc::new(PgEvidenceTx::new(pool)), session, company)
    }

    pub fn new_fail_closed(pool: DatabasePool, company: CompanyId) -> Self {
        Self::new(pool, company, Arc::new(DenyEvidenceSession))
    }

    pub fn with_tx(tx: Arc<dyn EvidenceTx>, session: Arc<dyn EvidenceSession>, company: CompanyId) -> Self {
        Self { tx, session, company }
    }
}

fn validate_actor(actor: &EvidenceActor, company: &CompanyId) -> Result<(), BusinessError> {
    if actor.user_id.is_empty()
        || actor.user_id.chars().count() > 200
        || actor.assignment_id.is_empty()
        || actor.role.is_empty()
    {
        return Err(session_required());
    }
    if actor.company_id != company.as_str() {
        return Err(company_invalid());
    }
    Ok(())
}

impl EvidenceHttpBackend for PgEvidenceHttpBackend {
    fn search<'a>(
        &'a self,
        request: EvidenceHttpRequest<'a>,
    ) -> EvidenceHttpFuture<'a, EvidenceHttpResponse> {
        Box::pin(async move {
            let query = request.query.clone();
            let (actor, eligibility) = self.session.resolve(request).await?;
            validate_actor(&actor, &self.company)?;
            let rows = self.tx.search(&actor, &eligibility, &query).await?;
            Ok(EvidenceHttpResponse {
                data: json!({"rows": rows}),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evidence::domain_evidence::SHORTAGE_SCENARIOS;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use std::sync::Mutex;

    struct StubSession {
        actor: EvidenceActor,
        eligibility: EvidenceEligibility,
    }

    impl EvidenceSession for StubSession {
        fn resolve<'a>(
            &'a self,
            _request: EvidenceHttpRequest<'a>,
        ) -> EvidenceHttpFuture<'a, (EvidenceActor, EvidenceEligibility)> {
            let actor = self.actor.clone();
            let eligibility = self.eligibility.clone();
            Box::pin(async move { Ok((actor, eligibility)) })
        }
    }

    struct FakeTx {
        calls: Arc<Mutex<Vec<(String, EvidenceEligibility, String)>>>,
        rows: Vec<EvidenceRow>,
    }

    impl EvidenceTx for FakeTx {
        fn search<'a>(
            &'a self,
            actor: &'a EvidenceActor,
            eligibility: &'a EvidenceEligibility,
            query: &'a EvidenceQuery,
        ) -> EvidenceHttpFuture<'a, Vec<EvidenceRow>> {
            self.calls
                .lock()
                .unwrap()
                .push((actor.company_id.clone(), eligibility.clone(), query.metric.clone()));
            let rows = self.rows.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    fn actor(company: &str) -> EvidenceActor {
        EvidenceActor {
            user_id: "planner".into(),
            company_id: company.into(),
            branch_id: None,
            department_id: None,
            assignment_id: "assignment-1".into(),
            role: "planner".into(),
            modules: vec!["planning".into()],
            permissions: vec!["records.read".into()],
        }
    }

    fn query() -> EvidenceQuery {
        EvidenceQuery {
            metric: SHORTAGE_SCENARIOS.into(),
            from: "2026-10-01".into(),
            to: "2026-10-31".into(),
            query: String::new(),
            cursor_id: None,
            limit: 50,
        }
    }

    fn backend(session: Arc<dyn EvidenceSession>, tx: Arc<FakeTx>) -> PgEvidenceHttpBackend {
        PgEvidenceHttpBackend::with_tx(tx, session, CompanyId::new("company-1").unwrap())
    }

    async fn call(backend: &PgEvidenceHttpBackend) -> Result<EvidenceHttpResponse, BusinessError> {
        backend
            .search(EvidenceHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &HeaderMap::new(),
                query: &query(),
            })
            .await
    }

    #[tokio::test]
    async fn deny_session_fails_closed_before_any_transaction() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let tx = Arc::new(FakeTx { calls: calls.clone(), rows: Vec::new() });
        let backend = backend(Arc::new(DenyEvidenceSession), tx);
        let error = call(&backend).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, SESSION_CODE);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn foreign_company_never_reaches_the_transaction() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let tx = Arc::new(FakeTx { calls: calls.clone(), rows: Vec::new() });
        let backend = backend(
            Arc::new(StubSession { actor: actor("company-2"), eligibility: EvidenceEligibility::All }),
            tx,
        );
        let error = call(&backend).await.unwrap_err();
        assert_eq!(error.code, "PLANNING_EVIDENCE_COMPANY_INVALID");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn happy_path_passes_eligibility_and_returns_rows() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let tx = Arc::new(FakeTx { calls: calls.clone(), rows: Vec::new() });
        let backend = backend(
            Arc::new(StubSession {
                actor: actor("company-1"),
                eligibility: EvidenceEligibility::Scenarios(vec!["s1".into()]),
            }),
            tx,
        );
        let response = call(&backend).await.unwrap();
        assert_eq!(response.data, json!({"rows": []}));
        let seen = calls.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, "company-1");
        assert!(matches!(
            &seen[0].1,
            EvidenceEligibility::Scenarios(ids) if ids.as_slice() == ["s1"]
        ));
        assert_eq!(seen[0].2, SHORTAGE_SCENARIOS);
    }
}
