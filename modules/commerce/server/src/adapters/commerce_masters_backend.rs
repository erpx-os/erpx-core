use crate::adapters::commerce_masters::{
    MasterProbe, SavePartyMaster, WarehouseMasterProbe, party_master_probe, product_master_probe,
    save_party_master, save_product_master, save_warehouse_master, warehouse_master_probe,
};
use crate::adapters::commerce_masters_http::{
    CommerceMastersHttpBackend, CommerceMastersHttpFuture, CommerceMastersHttpRequest,
};
use crate::domain::commerce_masters::{parse_party, parse_warehouse};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub type CommerceMastersBackendFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "COMMERCE_MASTER_SESSION_REQUIRED",
        "Use a current Commerce work session.",
    )
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_MASTER_UNAVAILABLE",
        "The Commerce master catalogue is unavailable.",
    )
}
fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}
fn scope_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "SCOPE_FORBIDDEN",
        "Choose your assigned branch.",
    )
}
fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceMastersActor {
    pub company_id: String,
    pub user_id: String,
    pub branch_id: Option<String>,
    pub currency: String,
    pub stock: bool,
    pub sales: bool,
    pub purchase: bool,
}

fn field_ok(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

fn valid_actor(actor: &CommerceMastersActor) -> bool {
    field_ok(&actor.company_id)
        && field_ok(&actor.user_id)
        && actor.branch_id.as_deref().is_none_or(field_ok)
        && !actor.currency.is_empty()
        && actor.currency.chars().count() <= 16
        && !actor.currency.chars().any(char::is_control)
}

pub trait CommerceMastersSessionPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        _request: CommerceMastersHttpRequest<'a>,
    ) -> CommerceMastersBackendFuture<'a, CommerceMastersActor> {
        Box::pin(async { Err(session_required()) })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceMastersSession;

impl CommerceMastersSessionPort for DenyCommerceMastersSession {}

pub trait CommerceMastersSnapshotPort: Send + Sync {
    fn snapshot<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a CommerceMastersActor,
        _source_type: &'a str,
        _source_id: &'a str,
        _amount_kind: &'a str,
        _amount_minor: i64,
        _currency: &'a str,
        _now: i64,
    ) -> CommerceMastersBackendFuture<'a, ()> {
        Box::pin(async { Err(unavailable()) })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceMastersSnapshot;

impl CommerceMastersSnapshotPort for DenyCommerceMastersSnapshot {}

pub trait CommerceMastersTx: Send + Sync {
    fn save_product<'a>(
        &'a self,
        actor: &'a CommerceMastersActor,
        id: Option<&'a str>,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceMastersBackendFuture<'a, Value>;
    fn save_party<'a>(
        &'a self,
        actor: &'a CommerceMastersActor,
        id: Option<&'a str>,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceMastersBackendFuture<'a, Value>;
    fn save_warehouse<'a>(
        &'a self,
        actor: &'a CommerceMastersActor,
        id: Option<&'a str>,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceMastersBackendFuture<'a, Value>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceMastersTx;

impl CommerceMastersTx for DenyCommerceMastersTx {
    fn save_product<'a>(
        &'a self,
        _actor: &'a CommerceMastersActor,
        _id: Option<&'a str>,
        _body: &'a Value,
        _key: &'a str,
        _now: i64,
    ) -> CommerceMastersBackendFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
    fn save_party<'a>(
        &'a self,
        _actor: &'a CommerceMastersActor,
        _id: Option<&'a str>,
        _body: &'a Value,
        _key: &'a str,
        _now: i64,
    ) -> CommerceMastersBackendFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
    fn save_warehouse<'a>(
        &'a self,
        _actor: &'a CommerceMastersActor,
        _id: Option<&'a str>,
        _body: &'a Value,
        _key: &'a str,
        _now: i64,
    ) -> CommerceMastersBackendFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn replayed(probe_record: &str, probe_version: i64) -> Value {
    json!({"id": probe_record, "version": probe_version})
}

async fn snapshot_product(
    snapshot: &Arc<dyn CommerceMastersSnapshotPort>,
    connection: &mut PgConnection,
    actor: &CommerceMastersActor,
    probe: &MasterProbe,
    now: i64,
) -> Result<(), PgTransactionError<BusinessError>> {
    let source_id = format!("{}:{}", probe.record, probe.version);
    snapshot
        .snapshot(
            connection,
            actor,
            "commerce_product_revision",
            &source_id,
            "unit_price",
            probe.amount_minor,
            &actor.currency,
            now,
        )
        .await
        .map_err(PgTransactionError::Business)
}

async fn snapshot_party(
    snapshot: &Arc<dyn CommerceMastersSnapshotPort>,
    connection: &mut PgConnection,
    actor: &CommerceMastersActor,
    probe: &MasterProbe,
    now: i64,
) -> Result<(), PgTransactionError<BusinessError>> {
    let source_id = format!("{}:{}", probe.record, probe.version);
    snapshot
        .snapshot(
            connection,
            actor,
            "commerce_party_revision",
            &source_id,
            "credit_limit",
            probe.amount_minor,
            &actor.currency,
            now,
        )
        .await
        .map_err(PgTransactionError::Business)
}

pub struct PgCommerceMastersTx {
    pool: DatabasePool,
    snapshot: Arc<dyn CommerceMastersSnapshotPort>,
}

impl PgCommerceMastersTx {
    pub fn new(pool: DatabasePool, snapshot: Arc<dyn CommerceMastersSnapshotPort>) -> Self {
        Self { pool, snapshot }
    }
}

impl CommerceMastersTx for PgCommerceMastersTx {
    fn save_product<'a>(
        &'a self,
        actor: &'a CommerceMastersActor,
        id: Option<&'a str>,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceMastersBackendFuture<'a, Value> {
        let actor = actor.clone();
        let id = id.map(str::to_owned);
        let body = body.clone();
        let key = key.to_owned();
        let snapshot = self.snapshot.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let id = id.clone();
                let body = body.clone();
                let key = key.clone();
                let snapshot = snapshot.clone();
                Box::pin(async move {
                    let probe = product_master_probe(
                        &mut *connection,
                        &actor.company_id,
                        &actor.user_id,
                        id.as_deref(),
                        &body,
                        &key,
                    )
                    .await?;
                    if probe.replay.is_some() {
                        return Ok(replayed(&probe.record, probe.version));
                    }
                    if !actor.stock {
                        return Err(permission_required().into());
                    }
                    let result = save_product_master(
                        &mut *connection,
                        &actor.company_id,
                        &actor.user_id,
                        id.as_deref(),
                        &body,
                        &key,
                        now,
                    )
                    .await?;
                    snapshot_product(&snapshot, &mut *connection, &actor, &probe, now).await?;
                    Ok(result)
                })
            })
            .await
            .map_err(business)
        })
    }

    fn save_party<'a>(
        &'a self,
        actor: &'a CommerceMastersActor,
        id: Option<&'a str>,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceMastersBackendFuture<'a, Value> {
        let actor = actor.clone();
        let id = id.map(str::to_owned);
        let body = body.clone();
        let key = key.to_owned();
        let snapshot = self.snapshot.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let id = id.clone();
                let body = body.clone();
                let key = key.clone();
                let snapshot = snapshot.clone();
                Box::pin(async move {
                    let probe = party_master_probe(
                        &mut *connection,
                        &actor.company_id,
                        &actor.user_id,
                        id.as_deref(),
                        &body,
                        &key,
                    )
                    .await?;
                    if probe.replay.is_some() {
                        return Ok(replayed(&probe.record, probe.version));
                    }
                    let input = parse_party(&body).map_err(PgTransactionError::Business)?;
                    let allowed = if input.kind == "supplier" {
                        actor.purchase
                    } else {
                        actor.sales
                    };
                    if !allowed {
                        return Err(permission_required().into());
                    }
                    let result = save_party_master(
                        &mut *connection,
                        SavePartyMaster {
                            company_id: &actor.company_id,
                            actor_id: &actor.user_id,
                            currency: &actor.currency,
                            id: id.as_deref(),
                            raw: &body,
                            key: &key,
                            now,
                        },
                    )
                    .await?;
                    snapshot_party(&snapshot, &mut *connection, &actor, &probe, now).await?;
                    Ok(result)
                })
            })
            .await
            .map_err(business)
        })
    }

    fn save_warehouse<'a>(
        &'a self,
        actor: &'a CommerceMastersActor,
        id: Option<&'a str>,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceMastersBackendFuture<'a, Value> {
        let actor = actor.clone();
        let id = id.map(str::to_owned);
        let body = body.clone();
        let key = key.to_owned();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let id = id.clone();
                let body = body.clone();
                let key = key.clone();
                Box::pin(async move {
                    let probe: WarehouseMasterProbe = warehouse_master_probe(
                        &mut *connection,
                        &actor.company_id,
                        &actor.user_id,
                        id.as_deref(),
                        &body,
                        &key,
                    )
                    .await?;
                    if probe.replay.is_some() {
                        return Ok(replayed(&probe.record, probe.version));
                    }
                    if !actor.stock {
                        return Err(permission_required().into());
                    }
                    let input = parse_warehouse(&body).map_err(PgTransactionError::Business)?;
                    if actor.branch_id.as_deref().is_some_and(|assigned| assigned != input.branch_id)
                    {
                        return Err(scope_forbidden().into());
                    }
                    save_warehouse_master(
                        &mut *connection,
                        &actor.company_id,
                        &actor.user_id,
                        id.as_deref(),
                        &body,
                        &key,
                        now,
                    )
                    .await
                })
            })
            .await
            .map_err(business)
        })
    }
}

pub struct CommerceMastersBackend {
    tx: Arc<dyn CommerceMastersTx>,
    session: Arc<dyn CommerceMastersSessionPort>,
}

impl CommerceMastersBackend {
    pub fn new(
        pool: DatabasePool,
        session: Arc<dyn CommerceMastersSessionPort>,
        snapshot: Arc<dyn CommerceMastersSnapshotPort>,
    ) -> Self {
        Self::with_tx(Arc::new(PgCommerceMastersTx::new(pool, snapshot)), session)
    }

    pub fn with_tx(
        tx: Arc<dyn CommerceMastersTx>,
        session: Arc<dyn CommerceMastersSessionPort>,
    ) -> Self {
        Self { tx, session }
    }

    pub fn fail_closed() -> Self {
        Self::with_tx(
            Arc::new(DenyCommerceMastersTx),
            Arc::new(DenyCommerceMastersSession),
        )
    }

    async fn resolve_actor(
        &self,
        request: CommerceMastersHttpRequest<'_>,
    ) -> Result<CommerceMastersActor, BusinessError> {
        let actor = self.session.resolve(request).await?;
        if !valid_actor(&actor) {
            return Err(session_required());
        }
        Ok(actor)
    }
}

fn request_key(request: &CommerceMastersHttpRequest<'_>) -> Result<String, BusinessError> {
    request.key.map(|k| k.as_str().to_owned()).ok_or_else(|| {
        BusinessError::invalid(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        )
    })
}

fn request_body(request: &CommerceMastersHttpRequest<'_>) -> Result<Value, BusinessError> {
    request.body.cloned().ok_or_else(|| {
        BusinessError::invalid(
            "COMMERCE_MASTER_REQUEST_INVALID",
            "Use one bounded master request.",
        )
    })
}

impl CommerceMastersHttpBackend for CommerceMastersBackend {
    fn save_product<'a>(
        &'a self,
        request: CommerceMastersHttpRequest<'a>,
    ) -> CommerceMastersHttpFuture<'a, Value> {
        Box::pin(async move {
            let key = request_key(&request)?;
            let body = request_body(&request)?;
            let id = request.id;
            let actor = self.resolve_actor(request).await?;
            self.tx
                .save_product(&actor, id, &body, &key, now_millis())
                .await
        })
    }

    fn save_party<'a>(
        &'a self,
        request: CommerceMastersHttpRequest<'a>,
    ) -> CommerceMastersHttpFuture<'a, Value> {
        Box::pin(async move {
            let key = request_key(&request)?;
            let body = request_body(&request)?;
            let id = request.id;
            let actor = self.resolve_actor(request).await?;
            self.tx
                .save_party(&actor, id, &body, &key, now_millis())
                .await
        })
    }

    fn save_warehouse<'a>(
        &'a self,
        request: CommerceMastersHttpRequest<'a>,
    ) -> CommerceMastersHttpFuture<'a, Value> {
        Box::pin(async move {
            let key = request_key(&request)?;
            let body = request_body(&request)?;
            let id = request.id;
            let actor = self.resolve_actor(request).await?;
            self.tx
                .save_warehouse(&actor, id, &body, &key, now_millis())
                .await
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use erpx_platform_shared_server::public::CommandKey;
    use std::sync::Mutex;

    fn actor() -> CommerceMastersActor {
        CommerceMastersActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
            branch_id: Some("branch-1".into()),
            currency: "THB".into(),
            stock: true,
            sales: true,
            purchase: true,
        }
    }

    struct FakeSession {
        actor: Result<CommerceMastersActor, BusinessError>,
    }

    impl CommerceMastersSessionPort for FakeSession {
        fn resolve<'a>(
            &'a self,
            _request: CommerceMastersHttpRequest<'a>,
        ) -> CommerceMastersBackendFuture<'a, CommerceMastersActor> {
            let actor = self.actor.clone();
            Box::pin(async move { actor })
        }
    }

    #[derive(Debug, Eq, PartialEq)]
    struct Seen {
        op: &'static str,
        company_id: String,
        user_id: String,
        id: Option<String>,
        key: String,
    }

    struct FakeTx {
        seen: Arc<Mutex<Vec<Seen>>>,
    }

    impl FakeTx {
        fn record(&self, op: &'static str, actor: &CommerceMastersActor, id: Option<&str>, key: &str) {
            self.seen.lock().unwrap().push(Seen {
                op,
                company_id: actor.company_id.clone(),
                user_id: actor.user_id.clone(),
                id: id.map(str::to_owned),
                key: key.to_owned(),
            });
        }
    }

    impl CommerceMastersTx for FakeTx {
        fn save_product<'a>(
            &'a self,
            actor: &'a CommerceMastersActor,
            id: Option<&'a str>,
            _body: &'a Value,
            key: &'a str,
            _now: i64,
        ) -> CommerceMastersBackendFuture<'a, Value> {
            self.record("product", actor, id, key);
            Box::pin(async move { Ok(json!({"id": "products-k1", "version": 1})) })
        }
        fn save_party<'a>(
            &'a self,
            actor: &'a CommerceMastersActor,
            id: Option<&'a str>,
            _body: &'a Value,
            key: &'a str,
            _now: i64,
        ) -> CommerceMastersBackendFuture<'a, Value> {
            self.record("party", actor, id, key);
            Box::pin(async move { Ok(json!({"id": "parties-k2", "version": 1})) })
        }
        fn save_warehouse<'a>(
            &'a self,
            actor: &'a CommerceMastersActor,
            id: Option<&'a str>,
            _body: &'a Value,
            key: &'a str,
            _now: i64,
        ) -> CommerceMastersBackendFuture<'a, Value> {
            self.record("warehouse", actor, id, key);
            Box::pin(async move { Ok(json!({"id": "warehouses-k3", "version": 1})) })
        }
    }

    fn request(body: Option<&'static Value>, key: Option<&'static str>, id: Option<&'static str>) -> CommerceMastersHttpRequest<'static> {
        CommerceMastersHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: Box::leak(Box::new(HeaderMap::new())),
            body,
            key: key.map(|k| &*Box::leak(Box::new(CommandKey::new(k.to_owned()).unwrap()))),
            id,
        }
    }

    fn backend() -> (CommerceMastersBackend, Arc<Mutex<Vec<Seen>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        (
            CommerceMastersBackend::with_tx(
                Arc::new(FakeTx { seen: seen.clone() }),
                Arc::new(FakeSession { actor: Ok(actor()) }),
            ),
            seen,
        )
    }

    #[tokio::test]
    async fn masters_backend_forwards_all_ops_with_actor_scope() {
        let (backend, seen) = backend();
        let product_body: &'static Value = Box::leak(Box::new(json!({"sku": "AB-1"})));
        let party_body: &'static Value = Box::leak(Box::new(json!({"kind": "customer"})));
        let warehouse_body: &'static Value = Box::leak(Box::new(json!({"code": "W1"})));
        assert_eq!(
            backend.save_product(request(Some(product_body), Some("product-key-1"), None)).await.unwrap(),
            json!({"id": "products-k1", "version": 1})
        );
        assert_eq!(
            backend.save_party(request(Some(party_body), Some("party-key-2"), Some("party-9"))).await.unwrap(),
            json!({"id": "parties-k2", "version": 1})
        );
        assert_eq!(
            backend.save_warehouse(request(Some(warehouse_body), Some("warehouse-key-3"), None)).await.unwrap(),
            json!({"id": "warehouses-k3", "version": 1})
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                Seen { op: "product", company_id: "company-1".into(), user_id: "user-1".into(), id: None, key: "product-key-1".into() },
                Seen { op: "party", company_id: "company-1".into(), user_id: "user-1".into(), id: Some("party-9".into()), key: "party-key-2".into() },
                Seen { op: "warehouse", company_id: "company-1".into(), user_id: "user-1".into(), id: None, key: "warehouse-key-3".into() },
            ]
        );
    }

    #[tokio::test]
    async fn masters_backend_requires_key_and_body_before_tx() {
        let (backend, seen) = backend();
        let body: &'static Value = Box::leak(Box::new(json!({"sku": "AB-1"})));
        let missing_key = backend.save_product(request(Some(body), None, None)).await.unwrap_err();
        assert_eq!(missing_key.code, "COMMAND_KEY_REQUIRED");
        assert_eq!(missing_key.kind, FailureKind::InvalidInput);
        let missing_body = backend.save_party(request(None, Some("party-key-9"), None)).await.unwrap_err();
        assert_eq!(missing_body.code, "COMMERCE_MASTER_REQUEST_INVALID");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn masters_backend_fail_closed_and_invalid_actor() {
        let body: &'static Value = Box::leak(Box::new(json!({"sku": "AB-1"})));
        let denied = CommerceMastersBackend::fail_closed();
        let error = denied.save_product(request(Some(body), Some("product-key-1"), None)).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "COMMERCE_MASTER_SESSION_REQUIRED");
        let mut bad = actor();
        bad.currency = String::new();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend = CommerceMastersBackend::with_tx(
            Arc::new(FakeTx { seen: seen.clone() }),
            Arc::new(FakeSession { actor: Ok(bad) }),
        );
        let error = backend.save_warehouse(request(Some(body), Some("warehouse-key-1"), None)).await.unwrap_err();
        assert_eq!(error.code, "COMMERCE_MASTER_SESSION_REQUIRED");
        assert!(seen.lock().unwrap().is_empty());
    }

    struct RecordingSnapshot {
        calls: Arc<Mutex<Vec<(String, String, String, i64, String)>>>,
    }

    impl CommerceMastersSnapshotPort for RecordingSnapshot {
        fn snapshot<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a CommerceMastersActor,
            source_type: &'a str,
            source_id: &'a str,
            amount_kind: &'a str,
            amount_minor: i64,
            currency: &'a str,
            _now: i64,
        ) -> CommerceMastersBackendFuture<'a, ()> {
            self.calls.lock().unwrap().push((
                source_type.to_owned(),
                source_id.to_owned(),
                amount_kind.to_owned(),
                amount_minor,
                currency.to_owned(),
            ));
            Box::pin(async move { Ok(()) })
        }
    }

    async fn setup_masters(pool: &DatabasePool) {
        use erpx_platform_runtime_server::public::postgres::{
            MigrationTrack, load_migrations, migrate_database,
        };
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES\
             ('company','company','company','Company',NULL,'company',NULL,'active',1),\
             ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1),\
             ('company-2','company','company-2','Company Two',NULL,'company-2',NULL,'active',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn pg_actor() -> CommerceMastersActor {
        CommerceMastersActor {
            company_id: "company".into(),
            user_id: "user-1".into(),
            branch_id: Some("branch".into()),
            currency: "THB".into(),
            stock: true,
            sales: true,
            purchase: true,
        }
    }

    #[tokio::test]
    async fn masters_persist_replay_permission_tenant_and_scope_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        super::fixture::with_database(2, |pool| async move {
            setup_masters(&pool).await;
            let calls = Arc::new(Mutex::new(Vec::new()));
            let tx = PgCommerceMastersTx::new(
                pool.clone(),
                Arc::new(RecordingSnapshot { calls: calls.clone() }),
            );
            let now = 1_700_000_000_000_i64;
            let product_body = json!({"sku": "AB-1", "name": "Widget", "price": "9.90"});
            let created = tx
                .save_product(&pg_actor(), None, &product_body, "product-key-1", now)
                .await
                .unwrap();
            assert_eq!(created, json!({"id": "products-product-key-1", "version": 1}));
            assert_eq!(
                calls.lock().unwrap().as_slice(),
                [(
                    "commerce_product_revision".to_owned(),
                    "products-product-key-1:1".to_owned(),
                    "unit_price".to_owned(),
                    990,
                    "THB".to_owned(),
                )]
            );
            let mut lost_stock = pg_actor();
            lost_stock.stock = false;
            let replayed = tx
                .save_product(&lost_stock, None, &product_body, "product-key-1", now)
                .await
                .unwrap();
            assert_eq!(replayed, created);
            assert_eq!(calls.lock().unwrap().len(), 1);
            let denied = tx
                .save_product(&lost_stock, None, &product_body, "product-key-2", now)
                .await
                .unwrap_err();
            assert_eq!(denied.code, "PERMISSION_REQUIRED");
            assert_eq!(denied.kind, FailureKind::Forbidden);
            let mut other_company = pg_actor();
            other_company.company_id = "company-2".into();
            let update_body = json!({"sku": "AB-1", "name": "Widget", "price": "9.90", "expectedVersion": 1});
            let foreign = tx
                .save_product(&other_company, Some("products-product-key-1"), &update_body, "product-key-3", now)
                .await
                .unwrap_err();
            assert_eq!(foreign.code, "VERSION_CONFLICT");
            let party_body = json!({"kind": "customer", "code": "C1", "name": "Customer", "creditLimit": "100.00"});
            let mut no_sales = pg_actor();
            no_sales.sales = false;
            let party_denied = tx
                .save_party(&no_sales, None, &party_body, "party-key-1", now)
                .await
                .unwrap_err();
            assert_eq!(party_denied.code, "PERMISSION_REQUIRED");
            let party = tx
                .save_party(&pg_actor(), None, &party_body, "party-key-2", now)
                .await
                .unwrap();
            assert_eq!(party["id"], "parties-party-key-2");
            assert_eq!(calls.lock().unwrap().len(), 2);
            assert_eq!(calls.lock().unwrap()[1].2, "credit_limit");
            assert_eq!(calls.lock().unwrap()[1].3, 10000);
            let warehouse_body = json!({"code": "W1", "name": "Main", "branchId": "branch"});
            let mut other_branch = pg_actor();
            other_branch.branch_id = Some("other-branch".into());
            let scoped = tx
                .save_warehouse(&other_branch, None, &warehouse_body, "warehouse-key-1", now)
                .await
                .unwrap_err();
            assert_eq!(scoped.code, "SCOPE_FORBIDDEN");
            let warehouse = tx
                .save_warehouse(&pg_actor(), None, &warehouse_body, "warehouse-key-2", now)
                .await
                .unwrap();
            assert_eq!(warehouse, json!({"id": "warehouses-warehouse-key-2", "version": 1}));
        })
        .await;
    }
}
