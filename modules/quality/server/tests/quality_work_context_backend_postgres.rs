#[path = "../../../../tests/support/quality/quality-facts.rs"]
mod facts;
#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, RecordId, UserId};
use erpx_quality_server::public::quality_work_context_http::{
    PgQualityWorkContextBackend, QualityHistoryWitness, QualityWorkContextBackend,
    QualityWorkContextFuture, QualityWorkContextPurchaseFuture, QualityWorkContextPurchasePort,
    QualityWorkContextRequest, QualityWorkContextSession, QualityWorkContextSessionPort,
};
use erpx_quality_server::public::quality_read::QualityActor;
use erpx_quality_server::public::quality_work::QualitySourceAccess;
use serde_json::json;
use sqlx::PgConnection;
use std::sync::{Arc, Mutex};

fn actor(company: &str, branch: Option<&str>, permissions: &[&str]) -> QualityActor {
    QualityActor {
        user_id: UserId::new("inspector").unwrap(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: None,
        permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
    }
}

struct Session {
    actor: QualityActor,
}

impl QualityWorkContextSessionPort for Session {
    fn session<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> QualityWorkContextFuture<'a, QualityWorkContextSession> {
        let actor = self.actor.clone();
        Box::pin(async move {
            Ok(QualityWorkContextSession {
                actor,
                snapshot: json!({"companyId": "company", "branchId": "branch"}),
                same_person: Arc::new(|user| user == "maker"),
            })
        })
    }
}

#[derive(Clone)]
struct Purchase {
    work_access: Option<QualitySourceAccess>,
    history_denied: bool,
    calls: Arc<Mutex<Vec<&'static str>>>,
}

impl Purchase {
    fn open() -> Self {
        Self {
            work_access: None,
            history_denied: false,
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn accessed(history: bool) -> Self {
        Self {
            work_access: Some(QualitySourceAccess {
                new_work: true,
                settle_existing: true,
                history,
                revision: "rev-1".to_owned(),
            }),
            history_denied: false,
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn denied() -> Self {
        Self {
            work_access: None,
            history_denied: true,
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl QualityWorkContextPurchasePort for Purchase {
    fn access<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a QualityActor,
    ) -> QualityWorkContextPurchaseFuture<'a, Option<QualitySourceAccess>> {
        self.calls.lock().expect("calls").push("access");
        let access = self.work_access.clone();
        Box::pin(async move { Ok(access) })
    }

    fn begin_history<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a QualityActor,
    ) -> QualityWorkContextPurchaseFuture<'a, QualityHistoryWitness> {
        self.calls.lock().expect("calls").push("begin_history");
        let denied = self.history_denied;
        Box::pin(async move {
            if denied {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "QUALITY_HISTORY_DENIED",
                    "History requires the purchased Quality capability.",
                )
                .into());
            }
            Ok(QualityHistoryWitness::new(QualitySourceAccess {
                new_work: true,
                settle_existing: true,
                history: true,
                revision: "rev-1".to_owned(),
            }))
        })
    }

    fn finish_history<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _witness: &'a QualityHistoryWitness,
        _actor: &'a QualityActor,
    ) -> QualityWorkContextPurchaseFuture<'a, ()> {
        self.calls.lock().expect("calls").push("finish_history");
        Box::pin(async { Ok(()) })
    }
}

fn make_backend(pool: &DatabasePool, actor: QualityActor, purchase: Purchase) -> PgQualityWorkContextBackend {
    PgQualityWorkContextBackend::new(
        pool.clone(),
        Arc::new(Session { actor }),
        Arc::new(purchase),
    )
}

fn request<'a>(headers: &'a HeaderMap, id: Option<&'a str>) -> QualityWorkContextRequest<'a> {
    QualityWorkContextRequest {
        host: "acme.jesadakorn.com",
        holding_slug: "acme",
        headers,
        id,
    }
}

#[tokio::test]
async fn work_context_backend_reads_tenant_rows_and_enforces_scope() {
    fixture::with_database(2, |pool| async move {
        facts::setup(&pool).await;
        facts::hold(&pool, "hold-1").await;
        facts::hold_in_branch(&pool, "hold-2", "branch-other").await;
        let headers = HeaderMap::new();
        let reader = actor("company", Some("branch"), &["quality.read"]);

        let purchase = Purchase::open();
        let backend = make_backend(&pool, reader.clone(), purchase.clone());
        let (work, snapshot) = backend.work(request(&headers, None)).await.unwrap();
        assert_eq!(work.items.len(), 1);
        assert_eq!(work.items[0].id, "hold-1");
        assert_eq!(snapshot["companyId"], "company");
        assert_eq!(purchase.calls.lock().expect("calls").as_slice(), ["access"]);

        let backend = make_backend(&pool, reader.clone(), Purchase::accessed(false));
        let (work, _) = backend.work(request(&headers, None)).await.unwrap();
        assert!(work.items.is_empty());

        let backend = make_backend(
            &pool,
            actor("company-other", Some("branch"), &["quality.read"]),
            Purchase::open(),
        );
        let (work, _) = backend.work(request(&headers, None)).await.unwrap();
        assert!(work.items.is_empty());

        let purchase = Purchase::open();
        let backend = make_backend(&pool, actor("company", Some("branch"), &[]), purchase.clone());
        let error = backend.work(request(&headers, None)).await.unwrap_err();
        assert_eq!(error.code, "QUALITY_SCOPE_REQUIRED");
        assert!(purchase.calls.lock().expect("calls").is_empty());

        let purchase = Purchase::open();
        let backend = make_backend(&pool, reader.clone(), purchase.clone());
        let (core, snapshot) = backend
            .detail_core(request(&headers, Some("hold-1")))
            .await
            .unwrap();
        assert_eq!(core.hold.hold.id, "hold-1");
        assert_eq!(snapshot["branchId"], "branch");
        assert_eq!(
            purchase.calls.lock().expect("calls").as_slice(),
            ["begin_history", "finish_history"]
        );

        let backend = make_backend(&pool, reader.clone(), Purchase::open());
        let error = backend
            .detail_core(request(&headers, Some("hold-2")))
            .await
            .unwrap_err();
        assert_eq!(error.code, "QUALITY_HOLD_NOT_FOUND");

        let backend = make_backend(&pool, reader, Purchase::open());
        let error = backend
            .detail_core(request(&headers, Some("hold-missing")))
            .await
            .unwrap_err();
        assert_eq!(error.code, "QUALITY_HOLD_NOT_FOUND");

        let purchase = Purchase::denied();
        let backend = make_backend(
            &pool,
            actor("company", Some("branch"), &["quality.read"]),
            purchase.clone(),
        );
        let error = backend
            .detail_core(request(&headers, Some("hold-1")))
            .await
            .unwrap_err();
        assert_eq!(error.code, "QUALITY_HISTORY_DENIED");
        assert_eq!(
            purchase.calls.lock().expect("calls").as_slice(),
            ["begin_history"]
        );
    })
    .await;
}
