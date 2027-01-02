//! Composition for the native engineering verification enrollment command.
//!
//! Standalone module: the lead mounts [`engineering_enrollment_router`] into
//! the private gateway and injects the backend built by
//! [`EngineeringEnrollmentBackend::new`]. It opens one Control transaction per
//! command and injects the owner `PgEngineeringEnrollment` adapter. No SQL and
//! no attestation/authority logic live here: the retained application has
//! already validated the attestation, database identity, Company existence and
//! run build before the native command is dispatched.
use erpx_platform_administration_server::public::owner_write::{PgOwnerWrite, execute_owner_write};
use erpx_platform_administration_server::public::owner_write_http::{
    OwnerWriteFuture, OwnerWriteHttpBackend, OwnerWriteHttpRequest, OwnerWriteHttpTarget,
    owner_write_router,
};
use erpx_platform_administration_server::public::engineering_enrollment::{
    PgEngineeringEnrollment, enroll_engineering_verification,
};
use erpx_platform_administration_server::public::native_engineering_verification_read::{
    ActiveVerificationQuery, PgEngineeringVerificationRead, read_active, read_prior,
    read_reply_rollout_guard,
};
use erpx_platform_administration_server::public::native_engineering_verification_read_http::{
    EngineeringVerificationReadHttpBackend, EngineeringVerificationReadHttpFuture,
    EngineeringVerificationActiveHttpRequest, EngineeringVerificationReadHttpRequest,
    EngineeringVerificationReadHttpResponse, EngineeringVerificationReadHttpTarget,
    EngineeringVerificationReplyGuardHttpRequest, engineering_verification_read_http_router,
};
use erpx_platform_administration_server::public::engineering_enrollment_http::{
    EngineeringEnrollmentHttpBackend, EngineeringEnrollmentHttpFuture,
    EngineeringEnrollmentHttpKind, EngineeringEnrollmentHttpRequest,
    EngineeringEnrollmentHttpResponse, EngineeringEnrollmentHttpTarget,
    engineering_enrollment_http_router,
};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_PLATFORM_UNAVAILABLE",
        "The native Platform service is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub struct EngineeringEnrollmentBackend<C> {
    pools: Vec<DatabasePool>,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> EngineeringEnrollmentBackend<C> {
    pub fn new(pools: Vec<DatabasePool>, clock: Arc<C>) -> Self {
        Self { pools, clock }
    }
}

impl<C: Clock + Send + Sync + 'static> EngineeringEnrollmentHttpBackend
    for EngineeringEnrollmentBackend<C>
{
    fn command<'a>(
        &'a self,
        request: EngineeringEnrollmentHttpRequest<'a>,
    ) -> EngineeringEnrollmentHttpFuture<'a, EngineeringEnrollmentHttpResponse> {
        Box::pin(async move {
            let EngineeringEnrollmentHttpKind::Enroll(input) = request.kind;
            let now = self.clock.now().get();
            let mut data = None;
            let mut failure = None;
            for pool in &self.pools {
                let input = input.clone();
                match PgUnitOfWork::new(pool.clone())
                    .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                        let input = input.clone();
                        Box::pin(async move {
                            let mut repository = PgEngineeringEnrollment::new(&mut *connection);
                            enroll_engineering_verification(&mut repository, &input, now).await
                        })
                    })
                    .await
                {
                    Ok(value) => {
                        if data.is_none() {
                            data = Some(value);
                        }
                    }
                    Err(error) => {
                        failure = Some(business(error));
                    }
                }
            }
            if let Some(error) = failure {
                return Err(error);
            }
            let data = match data {
                Some(value) => value,
                None => return Err(unavailable()),
            };
            Ok(EngineeringEnrollmentHttpResponse {
                data: erpx_platform_runtime_server::public::http_support::serde_json::json!({"data": data}),
            })
        })
    }
}

/// Build the owner router bound to a backend. Lead mounts the returned Router.
pub fn engineering_enrollment_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    backend: Arc<dyn EngineeringEnrollmentHttpBackend>,
) -> Result<Router, BusinessError> {
    engineering_enrollment_http_router(vec![EngineeringEnrollmentHttpTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend,
    }])
}

/// Executor for the owner-wide Manage ERPX command router. It selects the
/// exact registered Holding pool or the Control pool from the route target,
/// opens one transaction and injects `PgOwnerWrite`. No SQL lives here.
pub struct PlatformAdministrationOwnerWriteBackend {
    holdings: std::collections::BTreeMap<String, DatabasePool>,
    control: DatabasePool,
}

impl PlatformAdministrationOwnerWriteBackend {
    pub fn new(
        holdings: impl IntoIterator<Item = (String, DatabasePool)>,
        control: DatabasePool,
    ) -> Self {
        Self {
            holdings: holdings.into_iter().collect(),
            control,
        }
    }
}

impl OwnerWriteHttpBackend for PlatformAdministrationOwnerWriteBackend {
    fn execute<'a>(&'a self, request: OwnerWriteHttpRequest<'a>) -> OwnerWriteFuture<'a> {
        Box::pin(async move {
            let pool = if request.control {
                self.control.clone()
            } else {
                self.holdings
                    .get(request.holding_slug)
                    .ok_or_else(unavailable)?
                    .clone()
            };
            let kind = request.command.kind.clone();
            let values = request.command.values.clone();
            let company = request.command.company_id.clone();
            let now = request.command.now;
            let key = request.key.to_owned();
            let actor = request
                .headers
                .get(CONTEXT_USER)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("owner-write")
                .to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let kind = kind.clone();
                    let values = values.clone();
                    let company = company.clone();
                    let actor = actor.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        let mut repository = PgOwnerWrite::new(&mut *connection);
                        let command = erpx_platform_administration_server::public::owner_write::OwnerWriteCommand {
                            kind: &kind,
                            values: &values,
                            company_id: &company,
                            actor_id: &actor,
                            now,
                        };
                        execute_owner_write(&mut repository, &command, &key).await
                    })
                })
                .await
                .map_err(business)
        })
    }
}

const CONTEXT_USER: erpx_platform_runtime_server::public::http_support::HeaderName =
    erpx_platform_runtime_server::public::http_support::HeaderName::from_static("x-erpx-context-user");

/// Build the owner-wide router from a configured backend and exact targets.
pub fn platform_administration_owner_write_router(
    backend: Arc<dyn OwnerWriteHttpBackend>,
    targets: Vec<(String, String, String, bool)>,
) -> Result<Router, BusinessError> {
    owner_write_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin, control)| OwnerWriteHttpTarget {
                host,
                holding_slug,
                origin,
                control,
                backend: backend.clone(),
            })
            .collect(),
    )
}

/// Execute the native engineering verification `prior` read on one Control
/// transaction per request. No SQL or authority decision lives here.
pub struct EngineeringVerificationReadBackend {
    pools: Vec<DatabasePool>,
}

impl EngineeringVerificationReadBackend {
    pub fn new(pools: Vec<DatabasePool>) -> Self {
        Self { pools }
    }
}

impl EngineeringVerificationReadHttpBackend for EngineeringVerificationReadBackend {
    fn prior<'a>(
        &'a self,
        request: EngineeringVerificationReadHttpRequest<'a>,
    ) -> EngineeringVerificationReadHttpFuture<'a, EngineeringVerificationReadHttpResponse> {
        Box::pin(async move {
            let company_id = request.prior.company_id.clone();
            let run = request.prior.run.clone();
            let mut found = None;
            let mut failure = None;
            let mut answered = false;
            for pool in &self.pools {
                let company_id = company_id.clone();
                let run = run.clone();
                match PgUnitOfWork::new(pool.clone())
                    .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                        let company_id = company_id.clone();
                        let run = run.clone();
                        Box::pin(async move {
                            let mut repository = PgEngineeringVerificationRead::new(&mut *connection);
                            Ok(read_prior(&mut repository, &company_id, &run).await.map_err(business)?)
                        })
                    })
                    .await
                {
                    Ok(Some(prior)) => {
                        found = Some(prior);
                        break;
                    }
                    Ok(None) => {
                        answered = true;
                    }
                    Err(error) => {
                        failure = Some(business(error));
                    }
                }
            }
            if found.is_none() && !answered {
                if let Some(error) = failure {
                    return Err(error);
                }
            }
            let data = match found {
                Some(prior) => erpx_platform_runtime_server::public::http_support::serde_json::json!({"data": {
                    "source_fingerprint": prior.source_fingerprint,
                    "software_version": prior.software_version,
                    "release_manifest_sha256": prior.release_manifest_sha256,
                }}),
                None => erpx_platform_runtime_server::public::http_support::serde_json::json!({"data": erpx_platform_runtime_server::public::http_support::serde_json::Value::Null}),
            };
            Ok(EngineeringVerificationReadHttpResponse { data })
        })
    }

    fn active<'a>(
        &'a self,
        request: EngineeringVerificationActiveHttpRequest<'a>,
    ) -> EngineeringVerificationReadHttpFuture<'a, EngineeringVerificationReadHttpResponse> {
        Box::pin(async move {
            let company_id = request.active.company_id.clone();
            let run = request.active.run.clone();
            let source_fingerprint = request.active.source_fingerprint.clone();
            let software_version = request.active.software_version.clone();
            let file_manifest_sha256 = request.active.file_manifest_sha256.clone();
            let mut active = false;
            let mut failure = None;
            let mut answered = false;
            for pool in &self.pools {
                let company_id = company_id.clone();
                let run = run.clone();
                let source_fingerprint = source_fingerprint.clone();
                let software_version = software_version.clone();
                let file_manifest_sha256 = file_manifest_sha256.clone();
                match PgUnitOfWork::new(pool.clone())
                    .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                        let company_id = company_id.clone();
                        let run = run.clone();
                        let source_fingerprint = source_fingerprint.clone();
                        let software_version = software_version.clone();
                        let file_manifest_sha256 = file_manifest_sha256.clone();
                        Box::pin(async move {
                            let mut repository = PgEngineeringVerificationRead::new(&mut *connection);
                            let query = ActiveVerificationQuery {
                                company_id: &company_id,
                                run: &run,
                                source_fingerprint: &source_fingerprint,
                                software_version: &software_version,
                                file_manifest_sha256: &file_manifest_sha256,
                            };
                            Ok(read_active(&mut repository, &query).await.map_err(business)?)
                        })
                    })
                    .await
                {
                    Ok(true) => {
                        active = true;
                        break;
                    }
                    Ok(false) => {
                        answered = true;
                    }
                    Err(error) => {
                        failure = Some(business(error));
                    }
                }
            }
            if !active && !answered {
                if let Some(error) = failure {
                    return Err(error);
                }
            }
            Ok(EngineeringVerificationReadHttpResponse {
                data: erpx_platform_runtime_server::public::http_support::serde_json::json!({"data": active}),
            })
        })
    }

    fn reply_rollout_guard<'a>(
        &'a self,
        request: EngineeringVerificationReplyGuardHttpRequest<'a>,
    ) -> EngineeringVerificationReadHttpFuture<'a, EngineeringVerificationReadHttpResponse> {
        Box::pin(async move {
            let company_id = request.reply_guard.company_id.clone();
            let mut rows: Vec<String> = Vec::new();
            let mut failure = None;
            let mut answered = false;
            for pool in &self.pools {
                let company_id = company_id.clone();
                match PgUnitOfWork::new(pool.clone())
                    .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                        let company_id = company_id.clone();
                        Box::pin(async move {
                            let mut repository = PgEngineeringVerificationRead::new(&mut *connection);
                            Ok(read_reply_rollout_guard(&mut repository, &company_id).await.map_err(business)?)
                        })
                    })
                    .await
                {
                    Ok(found) => {
                        answered = true;
                        if !found.is_empty() {
                            rows = found;
                            break;
                        }
                    }
                    Err(error) => {
                        failure = Some(business(error));
                    }
                }
            }
            if rows.is_empty() && !answered {
                if let Some(error) = failure {
                    return Err(error);
                }
            }
            Ok(EngineeringVerificationReadHttpResponse {
                data: erpx_platform_runtime_server::public::http_support::serde_json::json!(rows),
            })
        })
    }
}

pub fn engineering_verification_read_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    pools: Vec<DatabasePool>,
) -> Result<Router, BusinessError> {
    engineering_verification_read_http_router(vec![EngineeringVerificationReadHttpTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend: Arc::new(EngineeringVerificationReadBackend::new(pools)),
    }])
}
