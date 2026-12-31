//! Native Workflow projection outbox handler and worker entrypoint.
//!
//! The native supervisor owns the projection families that are ported
//! (task/routine, leave, overtime, payroll, the reviewed PMS social labels,
//! customer-notification queue/retry/reconcile and `request.ai.prepare`).
//! Every other event family stays with the retained TS supervisor through the
//! static `owned` predicate.
//!
//! The outbox lease and owner sources use the Holding write database; Work
//! projection receipts, work items and checkpoints use the separate Holding
//! read database. PMS social effects remain write-database business rows.
use erpx_operations_server::public::workflow_projection_source::task_projection_source;
use erpx_people_payroll_server::public::workflow_projection_source::{
    PeopleProjectionKind, people_projection_source,
};
use erpx_platform_runtime_server::public::postgres::{
    CUSTOMER_NOTIFICATION_QUEUE, CUSTOMER_NOTIFICATION_RECONCILE, CUSTOMER_NOTIFICATION_RETRY,
    DatabasePool, OutboxAttestation, OutboxHandlerRegistry, OutboxHolding, OutboxJob,
    OutboxJobHandler, OutboxSupervisor, OutboxSupervisorPolicy, PersistenceError,
    PgTransactionError, REQUEST_AI_PREPARE, WorkerFuture, WorkerOutcome, worker_failure,
};
#[cfg(feature = "private-field-api")]
use erpx_platform_runtime_server::public::postgres::{
    MigrationFile, MigrationTrack, attest_outbox_holding, record_outbox_attestation,
    run_outbox_supervisor,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind};
use erpx_workflow_server::public::job_projector::{
    EventMessage, EventPayload, PMS_SOCIAL_EVENTS, PmsSocialFuture, PmsSocialNotice,
    PmsSocialOriginal, PmsSocialPorts, PmsSocialPost, PmsSocialSource, ProjectionOwnerSources,
    ProjectionSideEffects, ProjectionResult, ProjectionSource, ProjectionSourceFuture,
    SideEffectFuture, project_message, project_pms_social, run_side_effects,
};
use erpx_catalog::{Manifest, TrustPort};
use erpx_workflow_server::public::default_workflow::{
    Catalogue, PgDefaultWorkflowSelectionStore, WorkflowDefault, require_active_selection,
};
use sqlx::{Connection, PgConnection, PgPool};
use std::collections::BTreeMap;
use std::sync::Arc;

pub(crate) fn projection_family_predicate() -> String {
    let pms_social = PMS_SOCIAL_EVENTS
        .iter()
        .map(|(event_type, _)| *event_type)
        .collect::<Vec<_>>();
    erpx_platform_runtime_server::public::postgres::projection_owned_predicate(&pms_social)
        .expect("reviewed PMS social labels are valid static SQL literals")
}

pub(crate) fn owned_predicate() -> String {
    let families = projection_family_predicate();
    let quarantine = format!(
        "({}) OR ({}) OR ({}) OR ({}) OR ({}) OR ({})",
        erpx_field_service_server::public::field_outbox::QUARANTINE,
        erpx_operations_server::public::field_outbox::QUARANTINE,
        erpx_collaboration_server::public::field_outbox::QUARANTINE,
        erpx_files_server::public::field_outbox::QUARANTINE,
        erpx_finance_server::public::field_outbox::QUARANTINE,
        erpx_inventory_server::public::service_count_outbox::SERVICE_COUNT_OUTBOX_QUARANTINE,
    );
    format!("(({families}) AND NOT (({quarantine})))")
}

struct OwnerSources<'a> {
    write: &'a mut PgConnection,
    company: Arc<std::sync::Mutex<Option<String>>>,
}

fn record_company(seen: &Arc<std::sync::Mutex<Option<String>>>, company: &str) {
    *seen.lock().unwrap_or_else(|error| error.into_inner()) = Some(company.to_owned());
}

fn people_fact(
    fact: erpx_people_payroll_server::public::workflow_projection_source::PeopleProjectionSource,
) -> ProjectionSource {
    ProjectionSource::new(
        fact.state,
        fact.version,
        fact.company_id,
        fact.branch_id,
        fact.department_id,
    )
}

impl ProjectionOwnerSources for OwnerSources<'_> {
    fn task<'a>(&'a mut self, id: &'a str) -> ProjectionSourceFuture<'a> {
        let connection = &mut *self.write;
        let seen = self.company.clone();
        Box::pin(async move {
            let fact = task_projection_source(connection, id).await?;
            if let Some(fact) = &fact {
                record_company(&seen, &fact.company_id);
            }
            Ok(fact.map(|fact| {
                ProjectionSource::new(
                    fact.state,
                    fact.version,
                    fact.company_id,
                    fact.branch_id,
                    fact.department_id,
                )
            }))
        })
    }

    fn leave<'a>(&'a mut self, id: &'a str) -> ProjectionSourceFuture<'a> {
        let connection = &mut *self.write;
        let seen = self.company.clone();
        Box::pin(async move {
            let fact =
                people_projection_source(connection, PeopleProjectionKind::Leave, id).await?;
            if let Some(fact) = &fact {
                record_company(&seen, &fact.company_id);
            }
            Ok(fact.map(people_fact))
        })
    }

    fn overtime<'a>(&'a mut self, id: &'a str) -> ProjectionSourceFuture<'a> {
        let connection = &mut *self.write;
        let seen = self.company.clone();
        Box::pin(async move {
            let fact =
                people_projection_source(connection, PeopleProjectionKind::Overtime, id).await?;
            if let Some(fact) = &fact {
                record_company(&seen, &fact.company_id);
            }
            Ok(fact.map(people_fact))
        })
    }

    fn payroll<'a>(&'a mut self, id: &'a str) -> ProjectionSourceFuture<'a> {
        let connection = &mut *self.write;
        let seen = self.company.clone();
        Box::pin(async move {
            let fact =
                people_projection_source(connection, PeopleProjectionKind::Payroll, id).await?;
            if let Some(fact) = &fact {
                record_company(&seen, &fact.company_id);
            }
            Ok(fact.map(people_fact))
        })
    }
}

/// Composition mount of the Workflow owner side-effect drains. Only the
/// customer-notification queue/retry and request-ai families are claimed by
/// the native predicate; the remaining arms fail closed (never a silent
/// `Ok`) until their native owner drains exist and the predicate widens.
struct CompositionEffects {
    write: DatabasePool,
    holding_slug: String,
    company: Option<String>,
    now: i64,
}

fn job_subject_valid(holding_id: &str, event_id: &str, aggregate_id: &str) -> bool {
    !holding_id.is_empty() && !event_id.is_empty() && !aggregate_id.is_empty()
}

fn known_holding(registered: &[String], holding_id: &str) -> bool {
    !holding_id.trim().is_empty() && registered.iter().any(|id| id == holding_id)
}

fn company_scope_allows(payload_company: Option<&str>, owner_company: &str) -> bool {
    match payload_company {
        None => true,
        Some(company) => company == owner_company,
    }
}

fn known_target(payload_company: Option<&str>, owner_company: Option<&str>) -> bool {
    matches!(owner_company, Some(owner) if company_scope_allows(payload_company, owner))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RetryNotice {
    Deliver,
    Noop,
    Mismatch,
}

fn retry_notice(payload_company: Option<&str>, owner_company: Option<&str>) -> RetryNotice {
    match owner_company {
        None => RetryNotice::Noop,
        Some(owner) if company_scope_allows(payload_company, owner) => RetryNotice::Deliver,
        Some(_) => RetryNotice::Mismatch,
    }
}

fn effect_error(code: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        code,
        "The Workflow projection owner drain failed.",
    )
}

impl ProjectionSideEffects for CompositionEffects {
    fn customer_notification_queue<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> SideEffectFuture<'a> {
        Box::pin(async move {
            // Retained `workflowCustomerNotificationId` statement: the queue
            // event carries the fulfillment, not the notice.
            let row: Option<(String, String)> = sqlx::query_as(
                "SELECT id,company_id FROM commerce_customer_notifications WHERE fulfillment_id=$1",
            )
            .bind(fulfillment_id)
            .fetch_optional(self.write.raw())
            .await
            .map_err(|_| effect_error("SALES_NOTIFICATION_SOURCE_UNAVAILABLE"))?;
            match row {
                Some((_, owner_company))
                    if !company_scope_allows(self.company.as_deref(), &owner_company) =>
                {
                    Err(effect_error("PROJECTION_COMPANY_MISMATCH"))
                }
                Some((notification_id, _)) => {
                    crate::sales_notification_worker::deliver_notification_now(
                        self.write.clone(),
                        &notification_id,
                        self.now,
                    )
                    .await
                    .map_err(effect_error)?;
                    Ok(())
                }
                None => Ok(()),
            }
        })
    }

    fn customer_notification_retry<'a>(
        &'a mut self,
        notification_id: &'a str,
    ) -> SideEffectFuture<'a> {
        Box::pin(async move {
            let owner_company: Option<String> = sqlx::query_scalar(
                "SELECT company_id FROM commerce_customer_notifications WHERE id=$1",
            )
            .bind(notification_id)
            .fetch_optional(self.write.raw())
            .await
            .map_err(|_| effect_error("SALES_NOTIFICATION_SOURCE_UNAVAILABLE"))?;
            match retry_notice(self.company.as_deref(), owner_company.as_deref()) {
                RetryNotice::Noop => return Ok(()),
                RetryNotice::Mismatch => {
                    return Err(effect_error("PROJECTION_COMPANY_MISMATCH"));
                }
                RetryNotice::Deliver => {}
            }
            crate::sales_notification_worker::deliver_notification_now(
                self.write.clone(),
                notification_id,
                self.now,
            )
            .await
            .map_err(effect_error)?;
            Ok(())
        })
    }

    fn legal_ai<'a>(&'a mut self) -> SideEffectFuture<'a> {
        Box::pin(async move { Err(effect_error("LEGAL_AI_DRAIN_UNAVAILABLE")) })
    }

    fn executive_generation<'a>(&'a mut self) -> SideEffectFuture<'a> {
        Box::pin(async move { Err(effect_error("EXECUTIVE_GENERATION_DRAIN_UNAVAILABLE")) })
    }

    fn social_agent<'a>(&'a mut self, _post_id: &'a str) -> SideEffectFuture<'a> {
        Box::pin(async move { Err(effect_error("SOCIAL_AGENT_DRAIN_UNAVAILABLE")) })
    }

    fn expense_ai<'a>(&'a mut self, _claim_id: &'a str) -> SideEffectFuture<'a> {
        Box::pin(async move { Err(effect_error("EXPENSE_AI_DRAIN_UNAVAILABLE")) })
    }

    fn finance_ai<'a>(&'a mut self) -> SideEffectFuture<'a> {
        Box::pin(async move { Err(effect_error("FINANCE_AI_DRAIN_UNAVAILABLE")) })
    }

    fn request_ai<'a>(&'a mut self, request_id: &'a str) -> SideEffectFuture<'a> {
        Box::pin(async move {
            let owner_company: Option<String> = sqlx::query_scalar(
                "SELECT company_id FROM employee_requests WHERE id=$1",
            )
            .bind(request_id)
            .fetch_optional(self.write.raw())
            .await
            .map_err(|_| effect_error("REQUEST_AI_SOURCE_UNAVAILABLE"))?;
            if !known_target(self.company.as_deref(), owner_company.as_deref()) {
                return Err(effect_error(match owner_company {
                    Some(_) => "PROJECTION_COMPANY_MISMATCH",
                    None => "REQUEST_AI_SOURCE_UNAVAILABLE",
                }));
            }
            crate::records_request_ai::drain_request_ai_for_event(
                &self.write,
                &self.holding_slug,
                request_id,
                self.now,
            )
            .await
            .map_err(effect_error)?;
            Ok(())
        })
    }
}

struct CompositionPmsSocialPorts;

impl PmsSocialPorts for CompositionPmsSocialPorts {
    fn original<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        event_id: &'a str,
        event_type: &'a str,
    ) -> PmsSocialFuture<'a, Option<PmsSocialOriginal>> {
        Box::pin(async move {
            erpx_workflow_server::public::job_projector::pms_social_original(
                connection, event_id, event_type,
            )
            .await
        })
    }

    fn payout_source<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        id: &'a str,
        property_id: &'a str,
    ) -> PmsSocialFuture<'a, Option<String>> {
        Box::pin(async move {
            erpx_pms_server::public::pms_social_event::pms_social_payout_source(
                connection,
                id,
                property_id,
            )
            .await
        })
    }

    fn source<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        id: Option<&'a str>,
        company_id: &'a str,
        property_id: &'a str,
    ) -> PmsSocialFuture<'a, Option<PmsSocialSource>> {
        Box::pin(async move {
            Ok(
                erpx_pms_server::public::pms_social_event::pms_social_source(
                    connection,
                    id,
                    company_id,
                    property_id,
                )
                .await?
                .map(|source| PmsSocialSource {
                    id: source.id,
                    kind: source.kind,
                    company_id: source.company_id,
                    branch_id: source.branch_id,
                    property_name: source.property_name,
                    business_date: source.business_date,
                    data_json: source.data_json,
                    version: source.version,
                }),
            )
        })
    }

    fn lock<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        post_id: &'a str,
    ) -> PmsSocialFuture<'a, ()> {
        Box::pin(async move {
            erpx_collaboration_server::public::pms_social_event::pms_social_lock(
                connection, post_id,
            )
            .await
        })
    }

    fn received<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        event_id: &'a str,
    ) -> PmsSocialFuture<'a, bool> {
        Box::pin(async move {
            erpx_collaboration_server::public::pms_social_event::pms_social_received(
                connection, event_id,
            )
            .await
        })
    }

    fn publish<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        post: PmsSocialPost,
        source_id: &'a str,
        event_id: &'a str,
        received_at: i64,
    ) -> PmsSocialFuture<'a, ()> {
        Box::pin(async move {
            erpx_collaboration_server::public::pms_social_event::pms_social_publish(
                connection,
                erpx_collaboration_server::public::pms_social_event::PmsSocialPost {
                    post_id: post.post_id,
                    company_id: post.company_id,
                    branch_id: post.branch_id,
                    actor_id: post.actor_id,
                    body: post.body,
                    command_id: post.command_id,
                    at: post.at,
                },
                source_id,
                event_id,
                received_at,
            )
            .await
        })
    }

    fn recipients<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        id: &'a str,
        company_id: &'a str,
        actor_id: &'a str,
        review: Option<&'a str>,
        recipient: Option<&'a str>,
    ) -> PmsSocialFuture<'a, Vec<String>> {
        Box::pin(async move {
            erpx_identity_access_server::public::pms_social_event_recipients::pms_social_recipients(
                connection, id, company_id, actor_id, review, recipient,
            )
            .await
        })
    }

    fn version<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        post_id: &'a str,
    ) -> PmsSocialFuture<'a, Option<i64>> {
        Box::pin(async move {
            erpx_collaboration_server::public::pms_social_event::pms_social_version(
                connection, post_id,
            )
            .await
        })
    }

    fn notify<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        notice: PmsSocialNotice,
    ) -> PmsSocialFuture<'a, ()> {
        Box::pin(async move {
            erpx_collaboration_server::public::pms_social_event::pms_social_notify(
                connection,
                erpx_collaboration_server::public::pms_social_event::PmsSocialNotice {
                    id: notice.id,
                    company_id: notice.company_id,
                    user_id: notice.user_id,
                    post_id: notice.post_id,
                    version: notice.version,
                    body: notice.body,
                    at: notice.at,
                },
            )
            .await
        })
    }
}

#[derive(Clone)]
pub struct ProjectionHolding {
    pub holding_id: String,
    pub holding_slug: String,
    pub write: DatabasePool,
    pub read: DatabasePool,
    pub attestation: OutboxAttestation,
    pub admission: Option<Arc<ProjectionAdmission>>,
}

#[derive(Clone)]
pub struct ProjectionAdmission {
    pub catalogue: Catalogue,
    pub products: BTreeMap<String, String>,
}

impl ProjectionAdmission {
    pub fn product_for(&self, event_type: &str) -> Option<&str> {
        self.products.get(event_type).map(String::as_str)
    }
}

pub(crate) const PROJECTION_MANIFEST_ENV: &str = "ERPX_WORKFLOW_MANIFEST";
pub(crate) const PROJECTION_PRODUCTS_ENV: &str = "ERPX_PROJECTION_PRODUCTS";

pub(crate) fn projection_admission_from_env(
) -> Result<Option<Arc<ProjectionAdmission>>, &'static str> {
    let manifests = std::env::var(PROJECTION_MANIFEST_ENV).unwrap_or_default();
    let products = std::env::var(PROJECTION_PRODUCTS_ENV).unwrap_or_default();
    let manifests = manifests.trim();
    let products = products.trim();
    if manifests.is_empty() && products.is_empty() {
        return Ok(None);
    }
    if manifests.is_empty() || products.is_empty() {
        return Err("PROJECTION_ADMISSION_CONFIGURATION_INVALID");
    }
    let trust_path = std::env::var(crate::catalog_verify::TRUST_ENV)
        .map_err(|_| "PROJECTION_ADMISSION_TRUST_REQUIRED")?;
    if trust_path.is_empty() {
        return Err("PROJECTION_ADMISSION_TRUST_REQUIRED");
    }
    let trust = crate::workflow_install::load_trust(std::path::Path::new(&trust_path))
        .map_err(|_| "PROJECTION_ADMISSION_TRUST_INVALID")?;
    let mut defaults = Vec::new();
    for raw_path in manifests.split(',') {
        let manifest_path = std::path::Path::new(raw_path.trim());
        if !manifest_path.is_absolute() {
            return Err("PROJECTION_ADMISSION_MANIFEST_INVALID");
        }
        let raw = std::fs::read_to_string(manifest_path)
            .map_err(|_| "PROJECTION_ADMISSION_MANIFEST_INVALID")?;
        let manifest =
            Manifest::from_json(&raw).map_err(|_| "PROJECTION_ADMISSION_MANIFEST_INVALID")?;
        manifest
            .validate()
            .map_err(|_| "PROJECTION_ADMISSION_MANIFEST_INVALID")?;
        if manifest.signature.as_deref().is_none_or(str::is_empty) {
            return Err("PROJECTION_ADMISSION_MANIFEST_INVALID");
        }
        trust.verify(&manifest)
            .map_err(|_| "PROJECTION_ADMISSION_MANIFEST_INVALID")?;
        let workflow = manifest
            .default_workflow
            .as_ref()
            .ok_or("PROJECTION_ADMISSION_MANIFEST_INVALID")?;
        defaults.push(
            WorkflowDefault::new(
                manifest.product_id.as_str(),
                workflow.id.clone(),
                workflow.version,
            )
            .map_err(|_| "PROJECTION_ADMISSION_CATALOGUE_INVALID")?,
        );
    }
    let catalogue =
        Catalogue::new(defaults).map_err(|_| "PROJECTION_ADMISSION_CATALOGUE_INVALID")?;
    let mut map = BTreeMap::new();
    for entry in products.split(';') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let Some((event_type, product)) = entry.split_once('=') else {
            return Err("PROJECTION_ADMISSION_CONFIGURATION_INVALID");
        };
        let event_type = event_type.trim();
        let product = product.trim();
        if event_type.is_empty() || product.is_empty() {
            return Err("PROJECTION_ADMISSION_CONFIGURATION_INVALID");
        }
        if map
            .insert(event_type.to_owned(), product.to_owned())
            .is_some()
        {
            return Err("PROJECTION_ADMISSION_CONFIGURATION_INVALID");
        }
    }
    if map.is_empty() {
        return Err("PROJECTION_ADMISSION_CONFIGURATION_INVALID");
    }
    for product in map.values() {
        catalogue
            .default_for(product)
            .map_err(|_| "PROJECTION_ADMISSION_CATALOGUE_INVALID")?;
    }
    Ok(Some(Arc::new(ProjectionAdmission {
        catalogue,
        products: map,
    })))
}

struct WorkflowProjectionHandler {
    holding_id: String,
    holding_slug: String,
    registered: Arc<[String]>,
    write: DatabasePool,
    read: DatabasePool,
    admission: Option<Arc<ProjectionAdmission>>,
}

fn generic_projection_event(event_type: &str) -> bool {
    matches!(
        event_type,
        CUSTOMER_NOTIFICATION_QUEUE
            | CUSTOMER_NOTIFICATION_RETRY
            | CUSTOMER_NOTIFICATION_RECONCILE
            | REQUEST_AI_PREPARE
    )
}

fn projection_failure(error: sqlx::Error) -> &'static str {
    if PersistenceError::from(error).retryable() {
        "PROJECTION_RETRY_REQUIRED"
    } else {
        "PROJECTION_WRITE_FAILED"
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Receipt {
    Missing,
    Matching,
    Mismatched,
}

async fn receipt(
    connection: &mut PgConnection,
    job: &OutboxJob,
) -> Result<Receipt, &'static str> {
    let row: Option<(String, i64)> = sqlx::query_as(
        "SELECT aggregate_id,aggregate_version FROM projection_receipts WHERE event_id=$1",
    )
    .bind(&job.id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(projection_failure)?;
    Ok(match row {
        None => Receipt::Missing,
        Some((aggregate_id, version))
            if aggregate_id == job.aggregate_id && version == job.aggregate_version =>
        {
            Receipt::Matching
        }
        Some(_) => Receipt::Mismatched,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Guard {
    Run,
    Done,
    Fail,
}

fn replay_guard(inserted: bool, found: Receipt) -> Guard {
    if inserted {
        Guard::Run
    } else if found == Receipt::Matching {
        Guard::Done
    } else {
        Guard::Fail
    }
}

fn precheck_guard(found: Receipt) -> Guard {
    match found {
        Receipt::Matching => Guard::Done,
        Receipt::Mismatched => Guard::Fail,
        Receipt::Missing => Guard::Run,
    }
}

fn should_run_effects(guard: Guard) -> bool {
    guard == Guard::Run
}

async fn claim_receipt(
    connection: &mut PgConnection,
    job: &OutboxJob,
    now: i64,
) -> Result<Guard, &'static str> {
    let inserted = sqlx::query(
        "INSERT INTO projection_receipts(event_id,aggregate_id,aggregate_version,applied_at) \
         VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
    )
    .bind(&job.id)
    .bind(&job.aggregate_id)
    .bind(job.aggregate_version)
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(projection_failure)?
    .rows_affected()
        == 1;
    if inserted {
        return Ok(Guard::Run);
    }
    Ok(replay_guard(false, receipt(connection, job).await?))
}

fn effective_company(refreshed: Option<&str>, payload: &str) -> Option<String> {
    let company = refreshed.unwrap_or(payload);
    (!company.is_empty()).then(|| company.to_owned())
}

fn receipt_verified(found: Receipt) -> bool {
    found == Receipt::Matching
}

fn payload_company(payload_json: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(payload_json)
        .ok()?
        .get("companyId")?
        .as_str()
        .filter(|company| !company.is_empty())
        .map(str::to_owned)
}

fn is_pms_social_event(event_type: &str) -> bool {
    PMS_SOCIAL_EVENTS.iter().any(|(label, _)| *label == event_type)
}

fn pms_social_payload(
    payload_json: &str,
    aggregate_id: &str,
    aggregate_version: i64,
) -> Option<EventPayload> {
    let value: serde_json::Value = serde_json::from_str(payload_json).ok()?;
    let authority = value.get("authority");
    let company_id = authority
        .and_then(|authority| authority.get("companyId"))
        .or_else(|| value.get("companyId"))
        .and_then(serde_json::Value::as_str)
        .filter(|company| !company.is_empty())?
        .to_owned();
    let branch_id = authority
        .and_then(|authority| authority.get("branchId"))
        .or_else(|| value.get("branchId"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let department_id = authority
        .and_then(|authority| authority.get("departmentId"))
        .or_else(|| value.get("departmentId"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    Some(EventPayload {
        id: value
            .get("id")
            .and_then(serde_json::Value::as_str)
            .filter(|id| !id.is_empty())
            .map_or_else(|| aggregate_id.to_owned(), str::to_owned),
        state: value
            .get("state")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        version: value
            .get("version")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(aggregate_version),
        company_id,
        branch_id,
        department_id,
    })
}

/// The retained TypeScript `commitWorkflowProjection` receipt/checkpoint
/// statements for a family with no work item. Delivery/AI side effects run
/// before this unit so a failed effect never acknowledges the event.
async fn project_generic(
    connection: &mut PgConnection,
    job: &OutboxJob,
    company: Option<&str>,
    now: i64,
) -> Result<(), &'static str> {
    sqlx::query(
        "INSERT INTO projection_receipts(event_id,aggregate_id,aggregate_version,applied_at) \
         VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
    )
    .bind(&job.id)
    .bind(&job.aggregate_id)
    .bind(job.aggregate_version)
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(projection_failure)?;
    if receipt(&mut *connection, job).await? != Receipt::Matching {
        return Err("PROJECTION_WRITE_FAILED");
    }
    let mut keys = vec![String::from("work-items")];
    if let Some(company) = company {
        keys.push(format!("work-items:{company}"));
    }
    for key in keys {
        checkpoint(&mut *connection, &key, &job.id, now).await?;
    }
    Ok(())
}

async fn checkpoint(
    connection: &mut PgConnection,
    key: &str,
    event_id: &str,
    now: i64,
) -> Result<(), &'static str> {
    sqlx::query(
        "INSERT INTO projection_checkpoints(projector,last_event_id,last_event_at,updated_at) \
         VALUES($1,$2,$3,$4) ON CONFLICT(projector) DO UPDATE SET \
         last_event_id=excluded.last_event_id,last_event_at=excluded.last_event_at,\
         updated_at=excluded.updated_at WHERE projection_checkpoints.last_event_at IS NULL \
         OR projection_checkpoints.last_event_at<=excluded.last_event_at",
    )
    .bind(key)
    .bind(event_id)
    .bind(now)
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(projection_failure)
    .map(|_| ())
}

async fn admit_projection(
    write: &DatabasePool,
    admission: &ProjectionAdmission,
    event_type: &str,
    tenant: Option<&str>,
) -> Result<(), &'static str> {
    let product = admission
        .product_for(event_type)
        .ok_or("DEFAULT_WORKFLOW_SELECTION_MISSING")?;
    let tenant = tenant
        .filter(|tenant| !tenant.is_empty())
        .ok_or("DEFAULT_WORKFLOW_SELECTION_MISSING")?;
    let company = CompanyId::new(tenant).map_err(|_| "DEFAULT_WORKFLOW_SELECTION_MISSING")?;
    let mut connection = write
        .raw()
        .acquire()
        .await
        .map_err(|_| "PROJECTION_DB_UNAVAILABLE")?;
    let mut transaction = connection
        .begin()
        .await
        .map_err(|_| "PROJECTION_DB_UNAVAILABLE")?;
    let mut store = PgDefaultWorkflowSelectionStore::new();
    let admitted = require_active_selection(
        &mut *transaction,
        &mut store,
        &company,
        product,
        &admission.catalogue,
    )
    .await;
    match admitted {
        Ok(_) => transaction
            .commit()
            .await
            .map_err(|_| "PROJECTION_DB_UNAVAILABLE"),
        Err(error) => {
            let _ = transaction.rollback().await;
            Err(match error {
                PgTransactionError::Business(error) => error.code,
                PgTransactionError::Persistence(_) => "PROJECTION_DB_UNAVAILABLE",
            })
        }
    }
}

impl OutboxJobHandler for WorkflowProjectionHandler {
    fn handle<'a>(&'a self, _write: &'a PgPool, job: &'a OutboxJob, now: i64) -> WorkerFuture<'a> {
        Box::pin(async move {
            if !job_subject_valid(&self.holding_id, &job.id, &job.aggregate_id) {
                return Ok(WorkerOutcome::Fail("PROJECTION_EVENT_INVALID"));
            }
            if !known_holding(&self.registered, &self.holding_id) {
                return Ok(WorkerOutcome::Fail("INVALID_HOLDING"));
            }
            if generic_projection_event(&job.event_type) {
                let company = payload_company(&job.payload_json);
                {
                    let mut seen = self
                        .read
                        .raw()
                        .acquire()
                        .await
                        .map_err(|_| worker_failure("PROJECTION_DB_UNAVAILABLE"))?;
                    match receipt(&mut seen, job).await {
                        Ok(found) => match precheck_guard(found) {
                            Guard::Done => return Ok(WorkerOutcome::Complete),
                            Guard::Fail => {
                                return Ok(WorkerOutcome::Fail("PROJECTION_WRITE_FAILED"));
                            }
                            Guard::Run => {}
                        },
                        Err(code) => return Ok(WorkerOutcome::Fail(code)),
                    }
                }
                if let Some(admission) = &self.admission {
                    if let Err(code) = admit_projection(
                        &self.write,
                        admission,
                        &job.event_type,
                        company.as_deref(),
                    )
                    .await
                    {
                        return Ok(WorkerOutcome::Fail(code));
                    }
                }
                let mut connection = self
                    .read
                    .raw()
                    .acquire()
                    .await
                    .map_err(|_| worker_failure("PROJECTION_DB_UNAVAILABLE"))?;
                let mut unit = connection
                    .begin()
                    .await
                    .map_err(|_| worker_failure("PROJECTION_DB_UNAVAILABLE"))?;
                match claim_receipt(&mut unit, job, now).await {
                    Ok(guard) if should_run_effects(guard) => {}
                    Ok(Guard::Done) => {
                        let _ = unit.rollback().await;
                        return Ok(WorkerOutcome::Complete);
                    }
                    Ok(Guard::Fail) => {
                        let _ = unit.rollback().await;
                        return Ok(WorkerOutcome::Fail("PROJECTION_WRITE_FAILED"));
                    }
                    Ok(_) => {}
                    Err(code) => {
                        let _ = unit.rollback().await;
                        return Ok(WorkerOutcome::Fail(code));
                    }
                }
                // Effects read only event_type/aggregate_id; the strict payload
                // parse stays on the work-projection branch below so the
                // legacy reconcile seed (`payload_json='{}'`) still receipts.
                let message = EventMessage {
                    holding_id: self.holding_id.clone(),
                    id: job.id.clone(),
                    event_type: job.event_type.clone(),
                    aggregate_id: job.aggregate_id.clone(),
                    aggregate_version: job.aggregate_version,
                    payload: EventPayload {
                        id: job.aggregate_id.clone(),
                        state: None,
                        version: job.aggregate_version,
                        company_id: company.clone().unwrap_or_default(),
                        branch_id: None,
                        department_id: None,
                    },
                };
                let mut effects = CompositionEffects {
                    write: self.write.clone(),
                    holding_slug: self.holding_slug.clone(),
                    company: company.clone(),
                    now,
                };
                if let Err(error) = run_side_effects(
                    &mut effects,
                    &message,
                    crate::sales_notification_worker::production(),
                )
                .await
                {
                    let _ = unit.rollback().await;
                    return Ok(WorkerOutcome::Fail(error.code));
                }
                match project_generic(&mut unit, job, company.as_deref(), now).await {
                    Ok(()) => match unit.commit().await {
                        Ok(()) => Ok(WorkerOutcome::Complete),
                        Err(_) => Ok(WorkerOutcome::Fail("PROJECTION_COMMIT_FAILED")),
                    },
                    Err(code) => {
                        let _ = unit.rollback().await;
                        Ok(WorkerOutcome::Fail(code))
                    }
                }
            } else if is_pms_social_event(&job.event_type) {
                let payload = pms_social_payload(
                    &job.payload_json,
                    &job.aggregate_id,
                    job.aggregate_version,
                )
                .ok_or_else(|| worker_failure("PROJECTION_PAYLOAD_INVALID"))?;
                let message = EventMessage {
                    holding_id: self.holding_id.clone(),
                    id: job.id.clone(),
                    event_type: job.event_type.clone(),
                    aggregate_id: job.aggregate_id.clone(),
                    aggregate_version: job.aggregate_version,
                    payload,
                };
                if let Some(admission) = &self.admission {
                    if let Err(code) = admit_projection(
                        &self.write,
                        admission,
                        &job.event_type,
                        Some(message.payload.company_id.as_str()),
                    )
                    .await
                    {
                        return Ok(WorkerOutcome::Fail(code));
                    }
                }
                let mut pms_connection = self
                    .write
                    .raw()
                    .acquire()
                    .await
                    .map_err(|_| worker_failure("PROJECTION_DB_UNAVAILABLE"))?;
                let mut pms_unit = pms_connection
                    .begin()
                    .await
                    .map_err(|_| worker_failure("PROJECTION_DB_UNAVAILABLE"))?;
                let mut pms_ports = CompositionPmsSocialPorts;
                match project_pms_social(&mut pms_unit, &mut pms_ports, &message, now).await {
                    Ok(Some(())) => {
                        pms_unit
                            .commit()
                            .await
                            .map_err(|_| worker_failure("PROJECTION_COMMIT_FAILED"))?;
                        return Ok(WorkerOutcome::Complete);
                    }
                    Ok(None) => {
                        pms_unit
                            .rollback()
                            .await
                            .map_err(|_| worker_failure("PROJECTION_ROLLBACK_FAILED"))?;
                        return Ok(WorkerOutcome::Fail("PROJECTION_UNHANDLED"));
                    }
                    Err(error) => {
                        pms_unit
                            .rollback()
                            .await
                            .map_err(|_| worker_failure("PROJECTION_ROLLBACK_FAILED"))?;
                        return Ok(WorkerOutcome::Fail(error.code));
                    }
                }
            } else {
                let payload: EventPayload = serde_json::from_str(&job.payload_json)
                    .map_err(|_| worker_failure("PROJECTION_PAYLOAD_INVALID"))?;
                let message = EventMessage {
                    holding_id: self.holding_id.clone(),
                    id: job.id.clone(),
                    event_type: job.event_type.clone(),
                    aggregate_id: job.aggregate_id.clone(),
                    aggregate_version: job.aggregate_version,
                    payload,
                };
                if let Some(admission) = &self.admission {
                    if let Err(code) = admit_projection(
                        &self.write,
                        admission,
                        &job.event_type,
                        Some(message.payload.company_id.as_str()),
                    )
                    .await
                    {
                        return Ok(WorkerOutcome::Fail(code));
                    }
                }
                let mut sources_connection = self
                    .write
                    .raw()
                    .acquire()
                    .await
                    .map_err(|_| worker_failure("PROJECTION_DB_UNAVAILABLE"))?;
                let mut projection_connection = self
                    .read
                    .raw()
                    .acquire()
                    .await
                    .map_err(|_| worker_failure("PROJECTION_DB_UNAVAILABLE"))?;
                let mut unit = projection_connection
                    .begin()
                    .await
                    .map_err(|_| worker_failure("PROJECTION_DB_UNAVAILABLE"))?;
                match claim_receipt(&mut unit, job, now).await {
                    Ok(Guard::Done) => {
                        let _ = unit.rollback().await;
                        return Ok(WorkerOutcome::Complete);
                    }
                    Ok(Guard::Fail) => {
                        let _ = unit.rollback().await;
                        return Ok(WorkerOutcome::Fail("PROJECTION_WRITE_FAILED"));
                    }
                    Ok(Guard::Run) => {}
                    Err(code) => {
                        let _ = unit.rollback().await;
                        return Ok(WorkerOutcome::Fail(code));
                    }
                }
                let seen_company = Arc::new(std::sync::Mutex::new(None));
                let mut sources = OwnerSources {
                    write: &mut sources_connection,
                    company: seen_company.clone(),
                };
                let mut effects = CompositionEffects {
                    write: self.write.clone(),
                    holding_slug: self.holding_slug.clone(),
                    company: (!message.payload.company_id.is_empty())
                        .then(|| message.payload.company_id.clone()),
                    now,
                };
                match project_message(
                    &mut unit,
                    &mut sources,
                    &mut effects,
                    &message,
                    known_holding(&self.registered, &self.holding_id),
                    crate::sales_notification_worker::production(),
                    now,
                )
                .await
                {
                    Ok(ProjectionResult::Projected) => {
                        match receipt(&mut unit, job).await {
                            Ok(found) if receipt_verified(found) => {}
                            Ok(_) => {
                                unit.rollback()
                                    .await
                                    .map_err(|_| worker_failure("PROJECTION_ROLLBACK_FAILED"))?;
                                return Ok(WorkerOutcome::Fail("PROJECTION_WRITE_FAILED"));
                            }
                            Err(code) => {
                                unit.rollback()
                                    .await
                                    .map_err(|_| worker_failure("PROJECTION_ROLLBACK_FAILED"))?;
                                return Ok(WorkerOutcome::Fail(code));
                            }
                        }
                        let refreshed = seen_company
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .clone();
                        if let Some(company) =
                            effective_company(refreshed.as_deref(), &message.payload.company_id)
                        {
                            let key = format!("work-items:{company}");
                            if let Err(code) =
                                checkpoint(&mut unit, &key, &job.id, now).await
                            {
                                unit.rollback()
                                    .await
                                    .map_err(|_| worker_failure("PROJECTION_ROLLBACK_FAILED"))?;
                                return Ok(WorkerOutcome::Fail(code));
                            }
                        }
                        unit.commit()
                            .await
                            .map_err(|_| worker_failure("PROJECTION_COMMIT_FAILED"))?;
                        Ok(WorkerOutcome::Complete)
                    }
                    Ok(ProjectionResult::Unhandled) => {
                        unit.rollback()
                            .await
                            .map_err(|_| worker_failure("PROJECTION_ROLLBACK_FAILED"))?;
                        Ok(WorkerOutcome::Fail("PROJECTION_UNHANDLED"))
                    }
                    Err(error) => {
                        unit.rollback()
                            .await
                            .map_err(|_| worker_failure("PROJECTION_ROLLBACK_FAILED"))?;
                        Ok(WorkerOutcome::Fail(error.code))
                    }
                }
            }
        })
    }
}

pub(crate) fn build_workflow_projection_supervisor(
    holdings: Vec<ProjectionHolding>,
) -> Result<OutboxSupervisor, &'static str> {
    let owned = owned_predicate();
    let guard = projection_family_predicate();
    let registered: Arc<[String]> = holdings
        .iter()
        .map(|holding| holding.holding_id.clone())
        .collect();
    let mut registry = OutboxHandlerRegistry::new();
    let mut targets = Vec::new();
    for holding in holdings {
        registry
            .register(
                &holding.holding_id,
                Arc::new(WorkflowProjectionHandler {
                    holding_id: holding.holding_id.clone(),
                    holding_slug: holding.holding_slug,
                    registered: registered.clone(),
                    write: holding.write.clone(),
                    read: holding.read.clone(),
                    admission: holding.admission.clone(),
                }),
            )
            .map_err(|_| "WORKFLOW_PROJECTION_HANDLER_INVALID")?;
        targets.push(
            OutboxHolding::new(
                &holding.holding_id,
                holding.write.raw().clone(),
                &owned,
                holding.attestation,
            )
            .map_err(|_| "WORKFLOW_PROJECTION_ATTESTATION_INVALID")?
            .with_guard(&guard)
            .map_err(|_| "WORKFLOW_PROJECTION_SUPERVISOR_INVALID")?,
        );
    }
    OutboxSupervisor::new(targets, &registry, OutboxSupervisorPolicy::default())
        .map_err(|_| "WORKFLOW_PROJECTION_SUPERVISOR_INVALID")
}

/// One bounded projection pass for the native jobs `--once` entrypoint and
/// PostgreSQL projection tests.
pub async fn run_workflow_projection_once(
    holdings: Vec<ProjectionHolding>,
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<erpx_platform_runtime_server::public::postgres::OutboxPassReport, &'static str> {
    Ok(build_workflow_projection_supervisor(holdings)?
        .run_once(clock.now().get())
        .await)
}

/// Build and run the native projection supervisor for every registered
/// Holding. The caller owns process supervision and restart policy.
#[cfg(feature = "private-field-api")]
pub(crate) async fn run_workflow_projection_supervisor(
    holdings: Vec<ProjectionHolding>,
    clock: Arc<dyn Clock + Send + Sync>,
    shutdown: impl std::future::Future<Output = ()> + Send,
) -> Result<(), &'static str> {
    let supervisor = build_workflow_projection_supervisor(holdings)?;
    run_outbox_supervisor(supervisor, clock, shutdown)
        .await
        .map_err(|_| "WORKFLOW_PROJECTION_WORKER_FAILED")?;
    Ok(())
}

/// Attest one Holding writer before it can project.
#[cfg(feature = "private-field-api")]
pub(crate) async fn attest_projection_holding(
    pool: &DatabasePool,
    holding_id: &str,
    expected_database: Option<&str>,
    files: &[MigrationFile],
) -> Result<OutboxAttestation, &'static str> {
    attest_outbox_holding(
        pool,
        holding_id,
        expected_database,
        MigrationTrack::HoldingWrite,
        files,
    )
    .await
    .map_err(|_| "WORKFLOW_PROJECTION_SCHEMA_MISMATCH")
}

/// Persist the supervisor attestation row in Control. Kept here so the worker
/// entrypoint and production supervisor share one implementation.
#[cfg(feature = "private-field-api")]
pub(crate) async fn record_projection_attestation(
    control: &DatabasePool,
    holdings: Vec<ProjectionHolding>,
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<(), &'static str> {
    let supervisor = build_workflow_projection_supervisor(holdings)?;
    record_outbox_attestation(
        control.raw(),
        "workflow-projection",
        &supervisor,
        clock.now().get(),
    )
    .await
    .map_err(|_| "WORKFLOW_PROJECTION_ATTESTATION_FAILED")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refreshed_company_overrides_stale_payload_company() {
        let company = effective_company(Some("payroll-company"), "stale-company");
        assert_eq!(company.as_deref(), Some("payroll-company"));
        assert_eq!(
            format!("work-items:{}", company.unwrap()),
            "work-items:payroll-company"
        );
    }

    #[test]
    fn payload_company_used_without_refresh_and_empty_skips() {
        assert_eq!(effective_company(None, "acme").as_deref(), Some("acme"));
        assert_eq!(effective_company(None, ""), None);
        assert_eq!(effective_company(Some(""), "acme"), None);
    }

    #[test]
    fn only_matching_receipt_verifies() {
        assert!(receipt_verified(Receipt::Matching));
        assert!(!receipt_verified(Receipt::Mismatched));
        assert!(!receipt_verified(Receipt::Missing));
    }

    #[test]
    fn claimed_receipt_runs_projection_once() {
        assert_eq!(replay_guard(true, Receipt::Missing), Guard::Run);
        assert_eq!(replay_guard(true, Receipt::Matching), Guard::Run);
        assert_eq!(replay_guard(true, Receipt::Mismatched), Guard::Run);
    }

    #[test]
    fn matching_replay_completes_without_rerun() {
        assert_eq!(replay_guard(false, Receipt::Matching), Guard::Done);
    }

    #[test]
    fn mismatched_replay_fails_closed_without_rerun() {
        assert_eq!(replay_guard(false, Receipt::Mismatched), Guard::Fail);
        assert_eq!(replay_guard(false, Receipt::Missing), Guard::Fail);
    }

    #[test]
    fn missing_receipt_precheck_runs_effects_once() {
        assert_eq!(precheck_guard(Receipt::Missing), Guard::Run);
        assert_eq!(precheck_guard(Receipt::Matching), Guard::Done);
        assert_eq!(precheck_guard(Receipt::Mismatched), Guard::Fail);
    }

    #[test]
    fn job_without_subject_or_holding_is_not_executed() {
        assert!(job_subject_valid("holding", "event", "aggregate"));
        assert!(!job_subject_valid("", "event", "aggregate"));
        assert!(!job_subject_valid("holding", "", "aggregate"));
        assert!(!job_subject_valid("holding", "event", ""));
    }

    #[test]
    fn payload_company_must_match_owner_company_when_present() {
        assert!(company_scope_allows(None, "owner-company"));
        assert!(company_scope_allows(Some("owner-company"), "owner-company"));
        assert!(!company_scope_allows(Some("other-company"), "owner-company"));
        assert!(!company_scope_allows(Some("owner-company"), ""));
    }

    #[test]
    fn effects_run_only_after_winning_receipt_claim() {
        assert!(should_run_effects(Guard::Run));
        assert!(!should_run_effects(Guard::Done));
        assert!(!should_run_effects(Guard::Fail));
    }

    #[test]
    fn duplicate_committed_version_skips_effects_and_cursor() {
        assert_eq!(precheck_guard(Receipt::Matching), Guard::Done);
        assert_eq!(replay_guard(false, Receipt::Matching), Guard::Done);
        assert!(!should_run_effects(precheck_guard(Receipt::Matching)));
        assert!(!should_run_effects(replay_guard(false, Receipt::Matching)));
        assert_eq!(precheck_guard(Receipt::Mismatched), Guard::Fail);
        assert_eq!(replay_guard(false, Receipt::Mismatched), Guard::Fail);
        assert!(!should_run_effects(precheck_guard(Receipt::Mismatched)));
        assert!(!receipt_verified(Receipt::Mismatched));
        assert!(!receipt_verified(Receipt::Missing));
    }

    #[test]
    fn unknown_owner_target_never_allows_effect() {
        assert!(known_target(Some("owner-company"), Some("owner-company")));
        assert!(known_target(None, Some("owner-company")));
        assert!(!known_target(Some("other-company"), Some("owner-company")));
        assert!(!known_target(Some("owner-company"), None));
        assert!(!known_target(None, None));
    }

    #[test]
    fn missing_notification_retry_is_owner_noop_not_failure() {
        assert_eq!(retry_notice(None, None), RetryNotice::Noop);
        assert_eq!(
            retry_notice(Some("owner-company"), None),
            RetryNotice::Noop
        );
        assert_eq!(
            retry_notice(Some("owner-company"), Some("owner-company")),
            RetryNotice::Deliver
        );
        assert_eq!(retry_notice(None, Some("owner-company")), RetryNotice::Deliver);
        assert_eq!(
            retry_notice(Some("other-company"), Some("owner-company")),
            RetryNotice::Mismatch
        );
    }

    #[test]
    fn only_registered_holding_is_known() {
        let registered = vec!["acme".to_owned(), "northstar".to_owned()];
        assert!(known_holding(&registered, "acme"));
        assert!(known_holding(&registered, "northstar"));
        assert!(!known_holding(&registered, "unknown-holding"));
        assert!(!known_holding(&registered, ""));
        assert!(!known_holding(&registered, " "));
        assert!(!known_holding(&[], "acme"));
    }

    #[test]
    fn stub_drain_families_stay_on_retained_supervisor() {
        use erpx_platform_runtime_server::public::postgres::{FamilyClass, classify};
        let pms_social = PMS_SOCIAL_EVENTS
            .iter()
            .map(|(event_type, _)| *event_type)
            .collect::<Vec<_>>();
        for label in [
            "legal.ai.queue",
            "executive.generation.queue",
            "social.post.publish",
            "social.post.comment",
            "social.agent.retry",
            "expense.ai.prepare",
            "finance.ai.prepare",
        ] {
            assert_eq!(classify(label, &pms_social), FamilyClass::RetainedTs, "{label}");
            assert!(!projection_family_predicate().contains(label), "{label}");
        }
        assert!(classify(REQUEST_AI_PREPARE, &pms_social).is_native());
        assert!(projection_family_predicate().contains(REQUEST_AI_PREPARE));
        assert!(projection_family_predicate().contains(CUSTOMER_NOTIFICATION_QUEUE));
    }

    #[test]
    fn guard_is_the_projection_family_superset_inside_owned() {
        let guard = projection_family_predicate();
        let owned = owned_predicate();
        assert!(owned.contains(&format!("({guard}) AND NOT")));
        assert!(guard.len() < owned.len());
        assert!(!guard.contains("attachment_sets"));
    }

    #[test]
    fn pms_social_dispatch_uses_the_event_table_not_the_prefix() {
        assert!(is_pms_social_event("pms.reservation.create"));
        assert!(is_pms_social_event("pms.refund.pay"));
        assert!(is_pms_social_event("pms.night.step"));
        assert!(!is_pms_social_event("pms.reservation"));
        assert!(!is_pms_social_event("pms.unknown.event"));
        assert!(!is_pms_social_event("task.start"));
    }

    #[test]
    fn pms_social_payload_reads_company_from_authority_without_top_level_company() {
        let payload = pms_social_payload(
            r#"{"authority":{"companyId":"company-1","branchId":"branch-1","departmentId":"dept-1"},"id":"reservation-1","state":"confirmed","version":7}"#,
            "aggregate-1",
            3,
        )
        .expect("authority company builds the PMS payload");
        assert_eq!(payload.company_id, "company-1");
        assert_eq!(payload.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(payload.department_id.as_deref(), Some("dept-1"));
        assert_eq!(payload.id, "reservation-1");
        assert_eq!(payload.version, 7);
        assert_eq!(payload.state.as_deref(), Some("confirmed"));
    }

    #[test]
    fn pms_social_payload_fails_closed_without_a_company() {
        assert!(pms_social_payload(r#"{"id":"x","version":1}"#, "a", 1).is_none());
        assert!(pms_social_payload(r#"{"authority":{"companyId":""}}"#, "a", 1).is_none());
        assert!(
            pms_social_payload(r#"{"authority":{"companyId":""},"companyId":"top"}"#, "a", 1)
                .is_none()
        );
        assert!(pms_social_payload(r#"{"companyId":7}"#, "a", 1).is_none());
        assert!(pms_social_payload("not-json", "a", 1).is_none());
    }

    #[test]
    fn pms_social_payload_prefers_authority_and_falls_back_to_aggregate() {
        let payload = pms_social_payload(
            r#"{"companyId":"top-level","authority":{"companyId":"authority-company"}}"#,
            "aggregate-9",
            5,
        )
        .expect("authority company wins over the top-level company");
        assert_eq!(payload.company_id, "authority-company");
        assert_eq!(payload.id, "aggregate-9");
        assert_eq!(payload.version, 5);
        let top_level = pms_social_payload(r#"{"companyId":"top-level"}"#, "aggregate-9", 5)
            .expect("top-level company is the fallback");
        assert_eq!(top_level.company_id, "top-level");
    }

    #[test]
    fn projection_admission_maps_event_to_product() {
        let admission = ProjectionAdmission {
            catalogue: Catalogue::new([WorkflowDefault::new("finance", "approve", 3).unwrap()])
                .unwrap(),
            products: BTreeMap::from([("finance.journal.posted".to_owned(), "finance".to_owned())]),
        };
        assert_eq!(admission.product_for("finance.journal.posted"), Some("finance"));
        assert_eq!(admission.product_for("unknown.event"), None);
    }
}
