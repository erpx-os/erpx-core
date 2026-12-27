//! Concrete in-crate HTTP backend for the document-page derivative command.
//!
//! Mirrors the retained TypeScript composition: the bridge
//! (`native-document-derivative.ts`) carries the raw JPEG body plus typed
//! context headers (`x-erpx-context-company/user/assignment`,
//! `x-erpx-workspace-branch/department`, cookie) and this backend opens two
//! serializable units around one byte-store write between them (an external
//! effect running outside any transaction, never replayed), resolves the current
//! actor through the composition resolver port, and runs the application
//! against the Postgres ports with the in-crate expense authority. The
//! resolver stays a composition seam (session resolution is not Files-owned);
//! its default fails loud so an unbound backend can never mint an actor.
use crate::adapters::document_derivative_authority::PgExpenseDerivativeAuthority;
use crate::adapters::document_derivative_byte_store::UnavailableDocumentDerivativeByteStore;
use crate::adapters::document_derivative_http::{
    DerivativeHttpFuture, DocumentDerivativeBackend, DocumentDerivativeReply,
    DocumentDerivativeSaveRequest, unique_header,
};
use crate::adapters::document_derivative_postgres::{
    ExpenseDerivativeAuthority, PgDocumentDerivativePorts,
};
use crate::application::document_derivative::{
    DocumentDerivativeByteStore, DocumentDerivativePorts, DocumentPageCommitOutcome,
    PreparedDocumentPageOutcome, SaveDocumentPage, commit_document_page, prepare_document_page,
    stage_document_page,
};
use crate::domain::document_derivative::DerivativeAuthority;
use erpx_platform_runtime_server::public::http_support::{HeaderName, header};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection, Postgres, Transaction};
use erpx_workflow_server::public::commands::CommandActor;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Typed bridge facts handed to the composition actor resolver. Values are
/// the exact `x-erpx-context-*` / `x-erpx-workspace-*` header facts the
/// retained bridge sent; the resolver must bind the returned actor to them.
pub struct DocumentDerivativeActorContext<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub company_id: Option<&'a str>,
    pub user_id: Option<&'a str>,
    pub assignment_id: Option<&'a str>,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub cookie: Option<&'a str>,
}

/// Composition-owned current-actor resolution (session → `CommandActor`).
/// The default fails loud: an unbound resolver never fabricates an actor.
pub trait DocumentDerivativeActorResolver: Send + Sync {
    fn resolve<'a>(
        &'a self,
        _context: DocumentDerivativeActorContext<'a>,
    ) -> DerivativeHttpFuture<'a, CommandActor> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "DOCUMENT_ACTOR_UNAVAILABLE",
                "The native document writer is unavailable.",
            ))
        })
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DOCUMENT_DERIVATIVE_UNAVAILABLE",
        "The native document writer is unavailable.",
    )
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub struct PooledExpenseDerivativeAuthority {
    inner: PgExpenseDerivativeAuthority,
    finance_pool: Option<DatabasePool>,
}

impl PooledExpenseDerivativeAuthority {
    pub fn shared() -> Self {
        Self {
            inner: PgExpenseDerivativeAuthority,
            finance_pool: None,
        }
    }

    pub fn independent(finance_pool: DatabasePool) -> Self {
        Self {
            inner: PgExpenseDerivativeAuthority,
            finance_pool: Some(finance_pool),
        }
    }

    fn select(pool: &DatabasePool, finance_pool: DatabasePool) -> Self {
        let holding = pool.raw().connect_options();
        let finance = finance_pool.raw().connect_options();
        if Arc::ptr_eq(&holding, &finance) {
            Self::shared()
        } else {
            Self::independent(finance_pool)
        }
    }

    async fn pooled_transaction<'c>(
        connection: &'c mut sqlx::pool::PoolConnection<Postgres>,
    ) -> Result<Transaction<'c, Postgres>, PgTransactionError<BusinessError>> {
        (**connection)
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .map_err(|_| PgTransactionError::Business(unavailable()))
    }

    async fn pooled_connection(
        &self,
    ) -> Result<Option<sqlx::pool::PoolConnection<Postgres>>, PgTransactionError<BusinessError>>
    {
        match &self.finance_pool {
            Some(pool) => pool
                .raw()
                .acquire()
                .await
                .map(Some)
                .map_err(|_| PgTransactionError::Business(unavailable())),
            None => Ok(None),
        }
    }
}

impl ExpenseDerivativeAuthority for PooledExpenseDerivativeAuthority {
    fn payment_expense<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        payment_id: &'a str,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move {
            match self.pooled_connection().await? {
                Some(mut pooled) => {
                    let mut tx = Self::pooled_transaction(&mut pooled).await?;
                    let result = self
                        .inner
                        .payment_expense(&mut tx, company_id, payment_id)
                        .await;
                    match result {
                        Ok(value) => {
                            tx.commit()
                                .await
                                .map_err(|_| PgTransactionError::Business(unavailable()))?;
                            Ok(value)
                        }
                        Err(error) => {
                            let _ = tx.rollback().await;
                            Err(error)
                        }
                    }
                }
                None => self.inner.payment_expense(c, company_id, payment_id).await,
            }
        })
    }

    fn prepare<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a CommandActor,
        expense_id: &'a str,
        payment_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, DerivativeAuthority, BusinessError> {
        Box::pin(async move {
            match self.pooled_connection().await? {
                Some(mut pooled) => {
                    let mut tx = Self::pooled_transaction(&mut pooled).await?;
                    let result = self
                        .inner
                        .prepare(&mut tx, actor, expense_id, payment_id)
                        .await;
                    match result {
                        Ok(value) => {
                            tx.commit()
                                .await
                                .map_err(|_| PgTransactionError::Business(unavailable()))?;
                            Ok(value)
                        }
                        Err(error) => {
                            let _ = tx.rollback().await;
                            Err(error)
                        }
                    }
                }
                None => self.inner.prepare(c, actor, expense_id, payment_id).await,
            }
        })
    }
}

/// Postgres-backed derivative backend: two serializable units per save, the
/// in-crate expense authority, and the composition byte store. `holding_id`
/// is the registered Holding identity used in the derivative object key
/// (`{holdingId}/document-pages/{id}`), exactly as the retained route built
/// it from the actor's Holding.
pub struct PgDocumentDerivativeBackend {
    pool: DatabasePool,
    ports: Arc<PgDocumentDerivativePorts<PooledExpenseDerivativeAuthority>>,
    store: Arc<dyn DocumentDerivativeByteStore>,
    resolver: Arc<dyn DocumentDerivativeActorResolver>,
    holding_id: String,
}

impl PgDocumentDerivativeBackend {
    pub fn new(
        pool: DatabasePool,
        ports: PgDocumentDerivativePorts<PgExpenseDerivativeAuthority>,
        store: Arc<dyn DocumentDerivativeByteStore>,
        resolver: Arc<dyn DocumentDerivativeActorResolver>,
        holding_id: impl Into<String>,
    ) -> Self {
        let read_only = ports.read_only();
        let uploads_frozen = ports.uploads_frozen();
        Self::new_pooled(
            pool,
            PgDocumentDerivativePorts::new(
                PooledExpenseDerivativeAuthority::shared(),
                read_only,
                uploads_frozen,
            ),
            store,
            resolver,
            holding_id,
        )
    }

    pub fn new_with_finance_pool(
        pool: DatabasePool,
        finance_pool: DatabasePool,
        read_only: bool,
        uploads_frozen: bool,
        store: Arc<dyn DocumentDerivativeByteStore>,
        resolver: Arc<dyn DocumentDerivativeActorResolver>,
        holding_id: impl Into<String>,
    ) -> Self {
        let authority = PooledExpenseDerivativeAuthority::select(&pool, finance_pool);
        Self::new_pooled(
            pool,
            PgDocumentDerivativePorts::new(authority, read_only, uploads_frozen),
            store,
            resolver,
            holding_id,
        )
    }

    fn new_pooled(
        pool: DatabasePool,
        ports: PgDocumentDerivativePorts<PooledExpenseDerivativeAuthority>,
        store: Arc<dyn DocumentDerivativeByteStore>,
        resolver: Arc<dyn DocumentDerivativeActorResolver>,
        holding_id: impl Into<String>,
    ) -> Self {
        Self {
            pool,
            ports: Arc::new(ports),
            store,
            resolver,
            holding_id: holding_id.into(),
        }
    }

    /// Fail-closed construction until composition binds the durable
    /// Postgres/MinIO byte store: every save fails unavailable at the
    /// store instead of discarding or pretending to persist page bytes.
    pub fn new_fail_closed(
        pool: DatabasePool,
        ports: PgDocumentDerivativePorts<PgExpenseDerivativeAuthority>,
        resolver: Arc<dyn DocumentDerivativeActorResolver>,
        holding_id: impl Into<String>,
    ) -> Self {
        Self::new(
            pool,
            ports,
            Arc::new(UnavailableDocumentDerivativeByteStore),
            resolver,
            holding_id,
        )
    }

    pub fn new_fail_closed_with_finance_pool(
        pool: DatabasePool,
        finance_pool: DatabasePool,
        read_only: bool,
        uploads_frozen: bool,
        resolver: Arc<dyn DocumentDerivativeActorResolver>,
        holding_id: impl Into<String>,
    ) -> Self {
        Self::new_with_finance_pool(
            pool,
            finance_pool,
            read_only,
            uploads_frozen,
            Arc::new(UnavailableDocumentDerivativeByteStore),
            resolver,
            holding_id,
        )
    }
}

const CONTEXT_COMPANY: &str = "x-erpx-context-company";
const CONTEXT_USER: &str = "x-erpx-context-user";
const CONTEXT_ASSIGNMENT: &str = "x-erpx-context-assignment";
const WORKSPACE_BRANCH: &str = "x-erpx-workspace-branch";
const WORKSPACE_DEPARTMENT: &str = "x-erpx-workspace-department";

impl DocumentDerivativeBackend for PgDocumentDerivativeBackend {
    fn save<'a>(
        &'a self,
        request: DocumentDerivativeSaveRequest<'a>,
    ) -> DerivativeHttpFuture<'a, DocumentDerivativeReply> {
        Box::pin(async move {
            let headers = request.headers;
            let context = DocumentDerivativeActorContext {
                host: request.host,
                holding_slug: request.holding_slug,
                company_id: unique_header(headers, HeaderName::from_static(CONTEXT_COMPANY))?,
                user_id: unique_header(headers, HeaderName::from_static(CONTEXT_USER))?,
                assignment_id: unique_header(headers, HeaderName::from_static(CONTEXT_ASSIGNMENT))?,
                branch_id: unique_header(headers, HeaderName::from_static(WORKSPACE_BRANCH))?,
                department_id: unique_header(
                    headers,
                    HeaderName::from_static(WORKSPACE_DEPARTMENT),
                )?,
                cookie: unique_header(headers, header::COOKIE)?,
            };
            let expected_company = context.company_id.map(str::to_owned);
            let expected_user = context.user_id.map(str::to_owned);
            let expected_assignment = context.assignment_id.map(str::to_owned);
            let actor = self.resolver.resolve(context).await?;
            // Fail closed when the bridge context facts contradict the
            // resolved actor; the retained bridge selected the target by
            // the same company identity.
            let mismatch = |expected: &Option<String>, actual: &str| {
                expected.as_deref().is_some_and(|value| value != actual)
            };
            if mismatch(&expected_company, actor.company_id.as_str())
                || mismatch(&expected_user, actor.user_id.as_str())
                || mismatch(&expected_assignment, actor.assignment_id.as_str())
            {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "DOCUMENT_ACTOR_CONTEXT_MISMATCH",
                    "The document actor does not match the request context.",
                ));
            }
            let unit = PgUnitOfWork::new(self.pool.clone());
            let attachment_id = request.attachment_id.to_owned();
            let original_checksum = request.original_checksum.to_owned();
            let key = request.key.to_owned();
            let bytes = request.bytes.to_vec();
            let page = request.page;
            let page_count = request.page_count;
            let derivative_id = uuid::Uuid::new_v4().to_string();
            let holding_id = self.holding_id.clone();
            let outcome = {
                let attachment_id = attachment_id.clone();
                let original_checksum = original_checksum.clone();
                let key = key.clone();
                let bytes = bytes.clone();
                let derivative_id = derivative_id.clone();
                let holding_id = holding_id.clone();
                let actor = actor.clone();
                let ports = Arc::clone(&self.ports);
                unit.run_once::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
                    Box::pin(async move {
                        let command = SaveDocumentPage {
                            actor: &actor,
                            holding_id: &holding_id,
                            attachment_id: &attachment_id,
                            page,
                            page_count,
                            original_checksum: &original_checksum,
                            bytes: &bytes,
                            key: &key,
                            derivative_id: &derivative_id,
                            now: now_millis(),
                        };
                        prepare_document_page(c, ports.as_ref(), &command).await
                    })
                })
                .await
            };
            let outcome = outcome.map_err(|error| match error {
                PgTransactionError::Business(e) => e,
                PgTransactionError::Persistence(_) => unavailable(),
            })?;
            match outcome {
                PreparedDocumentPageOutcome::Completed(prior) => Ok(DocumentDerivativeReply {
                    id: prior.id,
                    page: prior.page,
                }),
                PreparedDocumentPageOutcome::Ready(prepared) => {
                    stage_document_page(self.store.as_ref(), &prepared, &bytes).await?;
                    let committed = {
                        let attachment_id = attachment_id.clone();
                        let original_checksum = original_checksum.clone();
                        let key = key.clone();
                        let bytes = bytes.clone();
                        let derivative_id = derivative_id.clone();
                        let holding_id = holding_id.clone();
                        let actor = actor.clone();
                        let ports = Arc::clone(&self.ports);
                        let prepared = prepared.clone();
                        unit.run_once::<_, BusinessError, _>(
                            TransactionOptions::default(),
                            move |c| {
                                Box::pin(async move {
                                    let command = SaveDocumentPage {
                                        actor: &actor,
                                        holding_id: &holding_id,
                                        attachment_id: &attachment_id,
                                        page,
                                        page_count,
                                        original_checksum: &original_checksum,
                                        bytes: &bytes,
                                        key: &key,
                                        derivative_id: &derivative_id,
                                        now: now_millis(),
                                    };
                                    commit_document_page(c, ports.as_ref(), &prepared, &command)
                                        .await
                                })
                            },
                        )
                        .await
                    };
                    match committed {
                        Ok(DocumentPageCommitOutcome::Committed(result)) => {
                            Ok(DocumentDerivativeReply {
                                id: result.id,
                                page: result.page,
                            })
                        }
                        Ok(DocumentPageCommitOutcome::AlreadyCompleted(prior)) => {
                            let _ = self.store.delete(&prepared.object_key).await;
                            Ok(DocumentDerivativeReply {
                                id: prior.id,
                                page: prior.page,
                            })
                        }
                        Err(error) => {
                            let ambiguous = matches!(
                                &error,
                                PgTransactionError::Persistence(e)
                                    if e.code == "TRANSACTION_COMMIT_AMBIGUOUS"
                            );
                            if !ambiguous {
                                let _ = self.store.delete(&prepared.object_key).await;
                            }
                            Err(match error {
                                PgTransactionError::Business(e) => e,
                                PgTransactionError::Persistence(_) => unavailable(),
                            })
                        }
                    }
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;

    struct DefaultResolver;
    impl DocumentDerivativeActorResolver for DefaultResolver {}

    #[tokio::test]
    async fn default_resolver_fails_closed_without_minting_an_actor() {
        let resolver = DefaultResolver;
        let headers = HeaderMap::new();
        let context = DocumentDerivativeActorContext {
            host: "acme.example.test",
            holding_slug: "acme",
            company_id: Some("co-1"),
            user_id: Some("user-1"),
            assignment_id: Some("assignment-1"),
            branch_id: None,
            department_id: None,
            cookie: None,
        };
        let _ = &headers;
        let error = resolver.resolve(context).await.unwrap_err();
        assert_eq!(error.code, "DOCUMENT_ACTOR_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn backend_new_wiring_compiles_with_real_resolver_and_store_types() {
        use crate::adapters::document_derivative_byte_store::InMemoryDocumentDerivativeByteStore;
        use crate::adapters::document_derivative_http::{
            DocumentDerivativeTarget, document_derivative_router,
        };
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool,
        };
        use std::time::Duration;

        // Signature pin: `new`/`new_fail_closed` accept the exact swap
        // types composition binds (real ports, byte store, resolver).
        let _pin: fn(
            DatabasePool,
            PgDocumentDerivativePorts<PgExpenseDerivativeAuthority>,
            Arc<dyn DocumentDerivativeByteStore>,
            Arc<dyn DocumentDerivativeActorResolver>,
            String,
        ) -> PgDocumentDerivativeBackend = PgDocumentDerivativeBackend::new;
        let _pin_finance: fn(
            DatabasePool,
            DatabasePool,
            bool,
            bool,
            Arc<dyn DocumentDerivativeByteStore>,
            Arc<dyn DocumentDerivativeActorResolver>,
            String,
        ) -> PgDocumentDerivativeBackend = PgDocumentDerivativeBackend::new_with_finance_pool;
        let _pin_finance_fail_closed: fn(
            DatabasePool,
            DatabasePool,
            bool,
            bool,
            Arc<dyn DocumentDerivativeActorResolver>,
            String,
        ) -> PgDocumentDerivativeBackend =
            PgDocumentDerivativeBackend::new_fail_closed_with_finance_pool;

        let config =
            DatabaseConfig::from_url("postgres://postgres:postgres@127.0.0.1:1/erpx").unwrap();
        let limits = PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_millis(50),
        };
        // Pool creation is lazy (no connection is opened); if a future
        // sqlx change makes it eager, the signature pin above still
        // verifies the wiring compiles.
        if let Ok(pool) = connect_pool(&config, limits).await {
            let backend = PgDocumentDerivativeBackend::new(
                pool.clone(),
                PgDocumentDerivativePorts::new(PgExpenseDerivativeAuthority, false, false),
                Arc::new(InMemoryDocumentDerivativeByteStore::new()),
                Arc::new(DefaultResolver),
                "holding-1",
            );
            let _fail_closed = PgDocumentDerivativeBackend::new_fail_closed(
                pool,
                PgDocumentDerivativePorts::new(PgExpenseDerivativeAuthority, false, false),
                Arc::new(DefaultResolver),
                "holding-1",
            );
            let router = document_derivative_router(vec![DocumentDerivativeTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(backend),
            }])
            .unwrap();
            let _ = router;
        }
    }

    #[tokio::test]
    async fn same_underlying_pool_selects_shared_authority() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        use std::time::Duration;

        let config =
            DatabaseConfig::from_url("postgres://postgres:postgres@127.0.0.1:1/erpx").unwrap();
        let limits = PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_millis(50),
        };
        let holding = connect_pool_lazy(&config, limits).unwrap();
        assert!(
            PooledExpenseDerivativeAuthority::select(&holding, holding.clone())
                .finance_pool
                .is_none()
        );
        let other = connect_pool_lazy(&config, limits).unwrap();
        assert!(
            PooledExpenseDerivativeAuthority::select(&holding, other)
                .finance_pool
                .is_some()
        );
    }

    #[tokio::test]
    async fn shared_authority_selects_transaction_local_reads() {
        let authority = PooledExpenseDerivativeAuthority::shared();
        assert!(authority.pooled_connection().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn independent_authority_fails_closed_without_transaction_fallback() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        use std::time::Duration;

        let config =
            DatabaseConfig::from_url("postgres://postgres:postgres@127.0.0.1:1/erpx").unwrap();
        let limits = PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_millis(50),
        };
        let pool = connect_pool_lazy(&config, limits).unwrap();
        let authority = PooledExpenseDerivativeAuthority::independent(pool);
        let error = authority.pooled_connection().await.unwrap_err();
        match error {
            PgTransactionError::Business(business) => {
                assert_eq!(business.code, "DOCUMENT_DERIVATIVE_UNAVAILABLE");
                assert_eq!(business.kind, FailureKind::Unavailable);
            }
            other => panic!("expected business unavailable, got {other:?}"),
        }
    }
}
