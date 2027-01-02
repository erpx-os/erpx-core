//! Shared production `createWorkerStartup` engine
//! (`worker-startup.ts:23-109`) over the `WsBackend` unit primitives:
//! workspace view assembly over the state reads
//! (`project-worker-startup-state.ts:14-38`), accounts options,
//! prepare via the directory owned writer, preview/submit/cancel via
//! the lifecycle owned writers, envelope-bound replay, the starter /
//! placement proof inserts on the owner store port, and the
//! capture-guard source re-checks. One implementation serves both
//! consumers: `learn` here, `projects` through the project twin's
//! delegating engine (`native_r3_project_worker_startup::engine`).
//!
//! Deferred to the lead's composition wiring: the Pg `WsBackend`
//! (authority/purchase/schema unit, state/organization/subject reads,
//! receipt/replay/witness reads, directory/lifecycle writers) bound
//! on one caller transaction like the leave `*_on` ports — until then
//! the proof inserts run on the store port's own unit, so a failed
//! insert cannot roll the writer back. The bounded header actor
//! carries no beta/scope/branch/department, role or IAM fields, so
//! the Company-HR scope gate and the retained context hash inputs
//! (holding, role, authority, IAM) bind through the backend/sealed
//! actor expansion; within this engine the context key is the
//! SHA-256 of the normalized snapshot below, and a key minted by the
//! retained TypeScript runtime will not verify (cross-era mismatch
//! answers `CONTEXT_CHANGED`, never a silent pass).

use super::application::{
    LearningWorkerStartupEnginePort, LearningWorkerStartupFuture, LearningWorkerStartupStorePort,
    WsBackend, WsConsumer, WsDirectoryRequest, WsEngagement, WsPerson, WsPurpose, WsState,
    ws_policy,
};
use super::domain::{
    LearningWorkerStartupActor, LearningWorkerStartupSelection, invalid, valid_prepare,
};
use super::postgres::{SQL_WORKER_PLACEMENT_INSERT, SQL_WORKER_STARTER_INSERT};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub const OP_DIRECTORY_CREATE: &str = "people.directory.create";
pub const OP_DIRECTORY_UPDATE: &str = "people.directory.update";
pub const OP_LIFECYCLE_SUBMIT: &str = "people.lifecycle.submit";
pub const OP_LIFECYCLE_CANCEL: &str = "people.lifecycle.cancel";

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or_default()
}

fn coded(
    consumer: WsConsumer,
    kind: FailureKind,
    learn: &'static str,
    projects: &'static str,
    message: &'static str,
) -> BusinessError {
    BusinessError::new(
        kind,
        match consumer {
            WsConsumer::Learn => learn,
            WsConsumer::Projects => projects,
        },
        message,
    )
}

fn source_changed(consumer: WsConsumer) -> BusinessError {
    coded(
        consumer,
        FailureKind::Conflict,
        "LEARNING_WORKER_SOURCE_CHANGED",
        "PROJECT_WORKER_SOURCE_CHANGED",
        "The selected Company account, worker or reviewed placement changed. Reload this worker preparation.",
    )
}

fn context_changed(consumer: WsConsumer) -> BusinessError {
    coded(
        consumer,
        FailureKind::Conflict,
        "LEARNING_WORKER_CONTEXT_CHANGED",
        "PROJECT_WORKER_CONTEXT_CHANGED",
        "The selected Company account or worker preparation changed. Keep the draft and review it again.",
    )
}

fn schema_required(consumer: WsConsumer) -> BusinessError {
    coded(
        consumer,
        FailureKind::Unavailable,
        "LEARNING_WORKER_SCHEMA_REQUIRED",
        "PROJECT_WORKER_SCHEMA_REQUIRED",
        "Apply the reviewed worker preparation schema before making changes.",
    )
}

fn source_required(consumer: WsConsumer) -> BusinessError {
    coded(
        consumer,
        FailureKind::Conflict,
        "LEARNING_WORKER_SOURCE_REQUIRED",
        "PROJECT_WORKER_SOURCE_REQUIRED",
        "Use this account’s explicitly prepared or linked worker source.",
    )
}

fn is_purchase_code(code: &str) -> bool {
    matches!(
        code,
        "PACKAGE_REQUIRED" | "PACKAGE_CAPABILITY_REQUIRED" | "FEATURE_COMING_SOON"
    )
}

/// Retained `empty(...)` view (`worker-startup.ts:28`).
fn empty_view(company_id: &str, readiness: &str) -> Value {
    json!({
        "companyId": company_id, "available": false, "schemaAvailable": false,
        "contextKey": Value::Null, "account": Value::Null, "person": Value::Null,
        "engagement": Value::Null, "placement": Value::Null, "readiness": readiness,
        "canPrepare": false, "canLink": false, "canPreviewPlacement": false,
        "canSubmitPlacement": false, "canCancelPlacement": false,
        "branches": [], "departments": [], "levels": [], "positions": [], "managers": []
    })
}

fn has(actor: &LearningWorkerStartupActor, permission: &str) -> bool {
    actor.permissions.iter().any(|held| held == permission)
}

/// Retained `accountMatches` (`worker-startup.ts:29`).
fn account_matches(state: &WsState) -> bool {
    let Some(account) = &state.account else {
        return false;
    };
    let user = state
        .person
        .as_ref()
        .and_then(|person| person.user_id.as_deref());
    if user.is_some_and(|user| user != account.id) {
        return false;
    }
    !state.people.iter().any(|row| {
        Some(row.id.as_str()) != state.person.as_ref().map(|person| person.id.as_str())
            && row.user_id.as_deref() == Some(account.id.as_str())
    })
}

fn pending(state: &WsState) -> Vec<&super::application::WsPlacement> {
    state
        .placements
        .iter()
        .filter(|row| !matches!(row.status.as_str(), "completed" | "cancelled"))
        .collect()
}

/// Retained `validateStarter` (`worker-startup.ts:68`).
fn validate_starter(consumer: WsConsumer, state: &WsState) -> Result<(), BusinessError> {
    let account_ok = state.account.as_ref().is_some_and(|account| account.active);
    let linked = match (&state.person, &state.account) {
        (Some(person), Some(account)) => person.user_id.as_deref() == Some(account.id.as_str()),
        _ => false,
    };
    let source_ok = match (&state.source, &state.account, &state.engagement) {
        (Some(source), Some(account), Some(engagement)) => {
            source.account_id == account.id && source.engagement_id == engagement.id
        }
        _ => false,
    };
    if !account_ok
        || state.person.is_none()
        || state.engagement.is_none()
        || state.engagements.len() != 1
        || !account_matches(state)
        || !linked
        || state.starter_count != 1
        || !source_ok
    {
        return Err(source_required(consumer));
    }
    Ok(())
}

/// Normalized context snapshot (`projectWorkerContext`, state.ts:39):
/// consumer marker, actor identity/permissions, account fingerprint,
/// people, engagements, organization image, managers, source and
/// placements, hashed as compact JSON.
fn context_key(
    actor: &LearningWorkerStartupActor,
    state: &WsState,
    consumer: WsConsumer,
) -> String {
    let person = |row: &WsPerson| json!({"id": row.id, "legalName": row.legal_name, "version": row.version, "userId": row.user_id});
    let engagement = |row: &WsEngagement| {
        json!({
            "id": row.id, "version": row.version, "status": row.status, "workerType": row.worker_type,
            "branchId": row.branch_id, "departmentId": row.department_id, "positionId": row.position_id,
            "levelId": row.level_id, "managerPersonId": row.manager_person_id, "startDate": row.start_date,
            "endDate": row.end_date, "currency": row.currency, "jobTitle": row.job_title
        })
    };
    let snapshot = json!([
        if consumer == WsConsumer::Learn {
            json!(["learn"])
        } else {
            json!([])
        },
        actor.company_id,
        actor.user_id,
        actor.assignment_id,
        actor.permissions,
        state.account.as_ref().map(|account| account.image.as_str()),
        state.people.iter().map(person).collect::<Vec<_>>(),
        state.engagements.iter().map(engagement).collect::<Vec<_>>(),
        state.org_image,
        state
            .managers
            .iter()
            .map(|row| json!({"id": row.id, "name": row.name}))
            .collect::<Vec<_>>(),
        state.source.as_ref().map(|source| json!({
            "commandId": source.command_id, "requestHash": source.request_hash,
            "engagementId": source.engagement_id, "accountId": source.account_id
        })),
        state
            .placements
            .iter()
            .map(|row| json!({
                "id": row.id, "status": row.status, "version": row.version,
                "effectiveAt": row.effective_at, "sourceCommandId": row.source_command_id
            }))
            .collect::<Vec<_>>()
    ]);
    let digest = Sha256::digest(snapshot.to_string().as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn require_context(
    actor: &LearningWorkerStartupActor,
    state: &WsState,
    consumer: WsConsumer,
    key: &str,
) -> Result<(), BusinessError> {
    if context_key(actor, state, consumer) != key {
        return Err(context_changed(consumer));
    }
    Ok(())
}

fn str_field<'a>(body: &'a Value, key: &str) -> Option<&'a str> {
    body.get(key).and_then(Value::as_str)
}

fn int_field(body: &Value, key: &str) -> i64 {
    body.get(key).and_then(Value::as_i64).unwrap_or_default()
}

fn receipt_proof(receipt: &Option<Value>, marker: &str) -> Option<Value> {
    let raw = receipt.as_ref()?.get("resultJson")?;
    let parsed = match raw {
        Value::String(text) => serde_json::from_str(text).ok()?,
        other => other.clone(),
    };
    parsed
        .get(marker)
        .filter(|proof| proof.is_object())
        .cloned()
}

/// Shared engine over one backend and the owner proof-insert store.
/// `learn()` binds the Learning statements/policy; the project twin
/// builds `projects()` with its store adapted onto the same port.
pub struct WorkerStartupEngine<
    B: WsBackend + ?Sized,
    W: LearningWorkerStartupStorePort + ?Sized = dyn LearningWorkerStartupStorePort,
> {
    backend: Arc<B>,
    writes: Arc<W>,
    consumer: WsConsumer,
    starter_sql: &'static str,
    placement_sql: &'static str,
}

impl<B: WsBackend + ?Sized, W: LearningWorkerStartupStorePort + ?Sized> WorkerStartupEngine<
    B,
    W,
> {
    pub fn new(
        backend: Arc<B>,
        writes: Arc<W>,
        consumer: WsConsumer,
        starter_sql: &'static str,
        placement_sql: &'static str,
    ) -> Self {
        Self {
            backend,
            writes,
            consumer,
            starter_sql,
            placement_sql,
        }
    }

    pub fn learn(backend: Arc<B>, writes: Arc<W>) -> Self {
        Self::new(
            backend,
            writes,
            WsConsumer::Learn,
            SQL_WORKER_STARTER_INSERT,
            SQL_WORKER_PLACEMENT_INSERT,
        )
    }

    pub fn projects(backend: Arc<B>, writes: Arc<W>) -> Self {
        Self::new(
            backend,
            writes,
            WsConsumer::Projects,
            crate::adapters::native_r3_project_worker_startup::SQL_WORKER_STARTER_INSERT,
            crate::adapters::native_r3_project_worker_startup::SQL_WORKER_PLACEMENT_INSERT,
        )
    }

    pub fn consumer(&self) -> WsConsumer {
        self.consumer
    }
}

/// Captured source fingerprints (`captureGuard`, worker-startup.ts:31):
/// command-evidence images for the person and each placement, the
/// person image, organization image, account image and managers.
struct Captured {
    evidence: Vec<String>,
    person_image: String,
    org_image: String,
    account_image: Option<String>,
    managers: String,
}

impl<B: WsBackend + ?Sized, W: LearningWorkerStartupStorePort + ?Sized> WorkerStartupEngine<
    B,
    W,
> {
    async fn capture(
        &self,
        actor: &LearningWorkerStartupActor,
        state: &WsState,
        person_id: &str,
    ) -> Result<Captured, BusinessError> {
        let mut evidence = vec![self.backend.evidence(actor, person_id).await?];
        for row in &state.placements {
            evidence.push(self.backend.evidence(actor, &row.id).await?);
        }
        Ok(Captured {
            evidence,
            person_image: self.backend.person_image(actor, person_id).await?,
            org_image: state.org_image.clone(),
            account_image: state.account.as_ref().map(|account| account.image.clone()),
            managers: serde_json::to_string(&state.managers).unwrap_or_default(),
        })
    }

    async fn verify(
        &self,
        actor: &LearningWorkerStartupActor,
        captured: &Captured,
        person_id: &str,
    ) -> Result<(), BusinessError> {
        let selection = LearningWorkerStartupSelection {
            person_id: Some(person_id.to_owned()),
            ..Default::default()
        };
        let state = self.backend.state(actor, self.consumer, &selection).await?;
        let mut evidence = vec![self.backend.evidence(actor, person_id).await?];
        for row in &state.placements {
            evidence.push(self.backend.evidence(actor, &row.id).await?);
        }
        let account_image = state.account.as_ref().map(|account| account.image.clone());
        if evidence != captured.evidence
            || self.backend.person_image(actor, person_id).await? != captured.person_image
            || state.org_image != captured.org_image
            || account_image != captured.account_image
            || serde_json::to_string(&state.managers).unwrap_or_default() != captured.managers
        {
            return Err(source_changed(self.consumer));
        }
        Ok(())
    }

    async fn guard(
        &self,
        actor: &LearningWorkerStartupActor,
        state: &WsState,
        person_id: &str,
    ) -> Result<(), BusinessError> {
        let captured = self.capture(actor, state, person_id).await?;
        self.verify(actor, &captured, person_id).await
    }

    async fn reconcile_starter(
        &self,
        actor: &LearningWorkerStartupActor,
        receipt: &Option<Value>,
        person_id: &str,
        account_id: &str,
        key: &str,
        operation: &str,
    ) -> bool {
        let Some(proof) = receipt_proof(receipt, ws_policy(self.consumer).startup_marker) else {
            return false;
        };
        let account = str_field(&proof, "accountId").filter(|value| !value.is_empty());
        let engagement = str_field(&proof, "engagementId").filter(|value| !value.is_empty());
        let (Some(account), Some(engagement)) = (account, engagement) else {
            return false;
        };
        let _ = self
            .writes
            .execute(
                self.starter_sql,
                &[
                    json!(person_id),
                    json!(actor.company_id),
                    json!(account),
                    json!(engagement),
                    json!(key),
                    json!(proof.to_string()),
                    json!(key),
                    json!(operation),
                    json!(person_id),
                ],
            )
            .await;
        matches!(
            self.backend
                .source_witness(actor, self.consumer, person_id, key, account_id)
                .await,
            Ok(true)
        )
    }

    async fn reconcile_placement(
        &self,
        actor: &LearningWorkerStartupActor,
        receipt: &Option<Value>,
        person_id: &str,
        case_id: &str,
        result_id: &str,
        key: &str,
    ) -> bool {
        let Some(proof) = receipt_proof(receipt, ws_policy(self.consumer).placement_marker) else {
            return false;
        };
        let engagement = str_field(&proof, "engagementId").filter(|value| !value.is_empty());
        let starter = str_field(&proof, "starterCommandId").filter(|value| !value.is_empty());
        let (Some(engagement), Some(starter)) = (engagement, starter) else {
            return false;
        };
        let _ = self
            .writes
            .execute(
                self.placement_sql,
                &[
                    json!(case_id),
                    json!(actor.company_id),
                    json!(person_id),
                    json!(engagement),
                    json!(starter),
                    json!(key),
                    json!(proof.to_string()),
                    json!(key),
                    json!(case_id),
                ],
            )
            .await;
        matches!(
            self.backend
                .placement_witness(actor, self.consumer, result_id, key)
                .await,
            Ok(true)
        )
    }

    /// Retained `ready` (`worker-startup.ts:30`): active account whose
    /// active-staff link resolves to this person.
    async fn is_ready(
        &self,
        actor: &LearningWorkerStartupActor,
        state: &WsState,
    ) -> Result<bool, BusinessError> {
        let Some(account) = &state.account else {
            return Ok(false);
        };
        if !account.active {
            return Ok(false);
        }
        let current = self.backend.active_staff(actor, &account.id).await?;
        Ok(current.is_some()
            && state
                .person
                .as_ref()
                .is_some_and(|person| Some(person.id.as_str()) == current.as_deref()))
    }

    /// Retained workspace assembly (`worker-startup.ts:36-59`).
    async fn workspace_op(
        &self,
        actor: &LearningWorkerStartupActor,
        selection: &LearningWorkerStartupSelection,
    ) -> Result<Value, BusinessError> {
        if !has(actor, "people.manage") || !has(actor, "organization.manage") {
            return Ok(empty_view(&actor.company_id, "authority-required"));
        }
        let work = async {
            let access = self
                .backend
                .access(actor, self.consumer, WsPurpose::History)
                .await?;
            let state = self.backend.state(actor, self.consumer, selection).await?;
            let mut view = empty_view(&actor.company_id, "selection-required");
            view["available"] = json!(true);
            view["schemaAvailable"] = json!(access.schema_available);
            view["branches"] = json!(
                state
                    .nodes
                    .iter()
                    .filter(|row| row.kind == "branch")
                    .map(|row| json!({"id": row.id, "name": row.display_name}))
                    .collect::<Vec<_>>()
            );
            view["departments"] = json!(state.nodes.iter().filter(|row| row.kind == "department").map(|row| json!({"id": row.id, "branchId": row.branch_id, "name": row.display_name})).collect::<Vec<_>>());
            view["levels"] = json!(state.levels);
            view["positions"] = json!(state.positions.iter().map(|row| json!({
                "id": row.id, "title": row.title, "branchId": row.branch_id,
                "departmentId": row.department_id, "levelId": row.level_id, "isCeo": row.is_ceo
            })).collect::<Vec<_>>());
            view["managers"] = json!(
                state
                    .managers
                    .iter()
                    .map(|row| json!({"id": row.id, "name": row.name}))
                    .collect::<Vec<_>>()
            );
            if selection.account_id.is_none() && selection.person_id.is_none() {
                return Ok(view);
            }
            let Some(account) = &state.account else {
                view["readiness"] = json!("account-required");
                return Ok(view);
            };
            view["contextKey"] = json!(context_key(actor, &state, self.consumer));
            view["account"] =
                json!({"id": account.id, "name": account.name, "email": account.email});
            if let Some(person) = &state.person {
                view["person"] = json!({"id": person.id, "legalName": person.legal_name, "version": person.version});
            }
            if let Some(e) = &state.engagement {
                view["engagement"] = json!({
                    "id": e.id, "version": e.version, "status": e.status, "branchId": e.branch_id,
                    "departmentId": e.department_id, "positionId": e.position_id, "levelId": e.level_id,
                    "managerPersonId": e.manager_person_id, "startDate": e.start_date,
                    "currency": e.currency, "jobTitle": e.job_title
                });
            }
            let pending = pending(&state);
            let placement = pending.first().copied().or_else(|| state.placements.last());
            if let Some(row) = placement {
                view["placement"] = json!({"id": row.id, "status": row.status, "version": row.version, "effectiveAt": row.effective_at});
            }
            let secured = self.is_ready(actor, &state).await?;
            let engagement = &state.engagement;
            let readiness = if secured {
                "ready"
            } else if !access.schema_available {
                "schema-required"
            } else if state.person.is_none() {
                "person-required"
            } else if engagement.is_none() || state.engagements.len() != 1 {
                "unsupported-person"
            } else if !account_matches(&state) || state.starter_count > 1 || pending.len() > 1 {
                "ambiguous"
            } else if state
                .person
                .as_ref()
                .and_then(|person| person.user_id.as_deref())
                != Some(account.id.as_str())
                || state.source.is_none()
            {
                "link-required"
            } else if !pending.is_empty() {
                "placement-pending"
            } else {
                "placement-required"
            };
            view["readiness"] = json!(readiness);
            view["canPrepare"] = json!(
                access.schema_available
                    && access.active
                    && state.person.is_none()
                    && state.people.is_empty()
            );
            view["canLink"] = json!(
                access.schema_available
                    && access.active
                    && account.active
                    && !secured
                    && state.person.is_some()
                    && engagement
                        .as_ref()
                        .is_some_and(|e| e.worker_type == "employee"
                            && matches!(e.status.as_str(), "onboarding" | "active"))
                    && account_matches(&state)
                    && !state.marked
                    && pending.is_empty()
            );
            let can_place = access.schema_available
                && access.active
                && account.active
                && !secured
                && state
                    .source
                    .as_ref()
                    .is_some_and(|source| source.account_id == account.id)
                && engagement
                    .as_ref()
                    .is_some_and(|e| e.status == "onboarding")
                && pending.is_empty();
            view["canPreviewPlacement"] = json!(can_place);
            view["canSubmitPlacement"] = json!(can_place);
            view["canCancelPlacement"] = json!(
                access.schema_available
                    && access.settle
                    && placement.is_some_and(|row| row.source_command_id.is_some()
                        && row.status == "scheduled"
                        && row.effective_at > now_ms())
            );
            // Guard (`worker-startup.ts:56`): the context must not move.
            let key = context_key(actor, &state, self.consumer);
            let fresh = self.backend.state(actor, self.consumer, selection).await?;
            if context_key(actor, &fresh, self.consumer) != key {
                return Err(source_changed(self.consumer));
            }
            Ok(view)
        };
        match work.await {
            Err(error) if is_purchase_code(error.code) => {
                Ok(empty_view(&actor.company_id, "purchase-required"))
            }
            other => other,
        }
    }

    /// Retained accounts options (`worker-startup.ts:64`) with the
    /// re-read guard (`worker-startup.ts:34` accounts arm).
    async fn accounts_op(
        &self,
        actor: &LearningWorkerStartupActor,
        query: &str,
    ) -> Result<Value, BusinessError> {
        self.backend
            .access(actor, self.consumer, WsPurpose::History)
            .await?;
        let accounts = self.backend.accounts(actor, query).await?;
        let fresh = self.backend.accounts(actor, query).await?;
        if serde_json::to_string(&accounts).unwrap_or_default()
            != serde_json::to_string(&fresh).unwrap_or_default()
        {
            return Err(source_changed(self.consumer));
        }
        Ok(json!({"companyId": actor.company_id, "accounts": accounts}))
    }

    /// Retained prepare (`worker-startup.ts:69-89`): directory
    /// create/link through the owned writer, starter proof insert on
    /// the owner store, envelope-bound replay on a prior receipt.
    async fn prepare_op(
        &self,
        actor: &LearningWorkerStartupActor,
        body: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        if !valid_prepare(body) {
            return Err(invalid("VALIDATION_FAILED", "Invalid worker preparation."));
        }
        let policy = ws_policy(self.consumer);
        let create = str_field(body, "mode") == Some("create");
        let operation = if create {
            OP_DIRECTORY_CREATE
        } else {
            OP_DIRECTORY_UPDATE
        };
        let person_id = if create {
            format!("person-{key}")
        } else {
            str_field(body, "personId").unwrap_or_default().to_owned()
        };
        let account_id = str_field(body, "accountId").unwrap_or_default().to_owned();
        let receipt = self.backend.receipt(actor, key, operation).await?;
        let purpose = if receipt.is_some() {
            WsPurpose::History
        } else {
            WsPurpose::NewWork
        };
        let access = self.backend.access(actor, self.consumer, purpose).await?;
        if !access.schema_available {
            return Err(schema_required(self.consumer));
        }
        if receipt.is_some() {
            let result = self
                .backend
                .replay(actor, key, operation, &person_id, body)
                .await?;
            let mut witness = self
                .backend
                .source_witness(actor, self.consumer, &person_id, key, &account_id)
                .await;
            if result.is_some() && matches!(witness, Ok(false)) {
                witness = Ok(self
                    .reconcile_starter(actor, &receipt, &person_id, &account_id, key, operation)
                    .await);
            }
            let (Some(result), Ok(true)) = (result, witness) else {
                return Err(source_changed(self.consumer));
            };
            let selection = LearningWorkerStartupSelection {
                person_id: Some(person_id.clone()),
                ..Default::default()
            };
            let state = self.backend.state(actor, self.consumer, &selection).await?;
            self.guard(actor, &state, &person_id).await?;
            return Ok(
                json!({"id": result.get("id").cloned().unwrap_or(Value::Null), "version": result.get("version").cloned().unwrap_or(Value::Null)}),
            );
        }
        let selection = if create {
            LearningWorkerStartupSelection {
                account_id: Some(account_id.clone()),
                ..Default::default()
            }
        } else {
            LearningWorkerStartupSelection {
                account_id: Some(account_id.clone()),
                person_id: Some(person_id.clone()),
            }
        };
        let state = self.backend.state(actor, self.consumer, &selection).await?;
        require_context(
            actor,
            &state,
            self.consumer,
            str_field(body, "contextKey").unwrap_or_default(),
        )?;
        let Some(account) = &state.account else {
            return Err(coded(
                self.consumer,
                FailureKind::NotFound,
                "LEARNING_WORKER_ACCOUNT_NOT_FOUND",
                "PROJECT_WORKER_ACCOUNT_NOT_FOUND",
                "Choose an existing active Company account.",
            ));
        };
        if self.is_ready(actor, &state).await? {
            let message = match self.consumer {
                WsConsumer::Learn => {
                    "This account already has its eligible worker. Continue to Learning."
                }
                WsConsumer::Projects => {
                    "This account already has its eligible worker. Continue to the Project."
                }
            };
            return Err(coded(
                self.consumer,
                FailureKind::Conflict,
                "LEARNING_WORKER_ALREADY_READY",
                "PROJECT_WORKER_ALREADY_READY",
                message,
            ));
        }
        if create && (state.person.is_some() || !state.people.is_empty()) {
            return Err(coded(
                self.consumer,
                FailureKind::Conflict,
                "LEARNING_WORKER_LINK_REQUIRED",
                "PROJECT_WORKER_LINK_REQUIRED",
                "Explicitly choose and link the existing Person instead of creating another profile.",
            ));
        }
        if !create {
            let invalid_link = state.person.is_none()
                || state.engagement.is_none()
                || state.engagements.len() != 1
                || !state.engagement.as_ref().is_some_and(|e| {
                    e.worker_type == "employee"
                        && matches!(e.status.as_str(), "onboarding" | "active")
                })
                || !account_matches(&state)
                || state.marked
                || !pending(&state).is_empty();
            if invalid_link {
                return Err(coded(
                    self.consumer,
                    FailureKind::Conflict,
                    "LEARNING_WORKER_LINK_INVALID",
                    "PROJECT_WORKER_LINK_INVALID",
                    "Choose one unchanged employee profile without a pending placement.",
                ));
            }
        }
        let existing = if create {
            None
        } else {
            let engagement_id = state
                .engagement
                .as_ref()
                .map(|e| e.id.clone())
                .unwrap_or_default();
            Some(
                self.backend
                    .directory_person(actor, &person_id, &engagement_id)
                    .await?,
            )
        };
        let text = |row: &Value, key: &str| {
            row.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let nullable =
            |row: &Value, key: &str| row.get(key).and_then(Value::as_str).map(ToOwned::to_owned);
        let input = if create {
            let mut profile = body.get("input").cloned().unwrap_or_else(|| json!({}));
            if let Some(map) = profile.as_object_mut() {
                map.insert("linkedMemberUserId".into(), json!(account.id));
                map.insert("expectedVersion".into(), json!(1));
            }
            profile
        } else {
            let row = existing.as_ref().expect("link arm reads the existing row");
            json!({
                "legalName": text(row, "legal_name"), "preferredName": text(row, "preferred_name"),
                "email": text(row, "email"), "phone": text(row, "phone"),
                "workEmail": text(row, "work_email"), "workPhone": text(row, "work_phone"),
                "countryCode": text(row, "country_code"), "branchId": text(row, "branch_id"),
                "departmentId": nullable(row, "department_id"), "jobTitle": text(row, "job_title"),
                "workerType": text(row, "worker_type"), "employmentType": text(row, "employment_type"),
                "startDate": text(row, "start_date"), "currency": text(row, "currency"),
                "managerPersonId": nullable(row, "manager_person_id"), "levelId": nullable(row, "level_id"),
                "positionId": nullable(row, "position_id"),
                "acceptRecommendedPay": false, "acceptRecommendedLeave": false,
                "reason": str_field(body, "reason").unwrap_or_default(),
                "linkedMemberUserId": account.id,
                "expectedVersion": int_field(body, "expectedVersion"),
                "engagementId": text(row, "engagement_id"),
                "expectedEngagementVersion": int_field(body, "expectedEngagementVersion")
            })
        };
        if str_field(&input, "email")
            .unwrap_or_default()
            .to_lowercase()
            != account.email.to_lowercase()
        {
            return Err(invalid(
                "MEMBER_LINK_INVALID",
                "Use the selected existing account’s verified email.",
            ));
        }
        let result_version = if create {
            1
        } else {
            int_field(body, "expectedVersion") + 1
        };
        let engagement_id = existing
            .as_ref()
            .map(|row| {
                str_field(row, "engagement_id")
                    .unwrap_or_default()
                    .to_owned()
            })
            .unwrap_or_else(|| format!("eng-{key}"));
        let proof = json!({
            "kind": policy.startup_kind, "companyId": actor.company_id, "accountId": account.id,
            "personId": person_id.as_str(), "engagementId": engagement_id.as_str(), "commandId": key,
            "operation": operation, "mode": str_field(body, "mode").unwrap_or_default(),
            "resultVersion": result_version
        });
        let person_arg = if create {
            None
        } else {
            Some(person_id.as_str())
        };
        let result = self
            .backend
            .directory(&WsDirectoryRequest {
                actor,
                consumer: self.consumer,
                key,
                operation,
                input: &input,
                proof: &proof,
                person_id: person_arg,
            })
            .await?;
        let inserted = self
            .writes
            .execute(
                self.starter_sql,
                &[
                    json!(person_id.as_str()),
                    json!(actor.company_id),
                    json!(account.id),
                    json!(engagement_id.as_str()),
                    json!(key),
                    json!(proof.to_string()),
                    json!(key),
                    json!(operation),
                    json!(person_id.as_str()),
                ],
            )
            .await?;
        if inserted != 1 {
            return Err(source_changed(self.consumer));
        }
        let after_selection = LearningWorkerStartupSelection {
            account_id: Some(account.id.clone()),
            person_id: Some(person_id.clone()),
        };
        let after = self
            .backend
            .state(actor, self.consumer, &after_selection)
            .await?;
        validate_starter(self.consumer, &after)?;
        let person_ok = after.person.as_ref().is_some_and(|person| {
            person.user_id.as_deref() == Some(account.id.as_str())
                && person.version == result_version
        });
        let engagement_ok = after
            .engagement
            .as_ref()
            .is_some_and(|e| e.id == engagement_id && (!create || e.status == "onboarding"));
        let images_ok = after.account.as_ref().map(|a| a.image.clone())
            == Some(account.image.clone())
            && after.org_image == state.org_image;
        if str_field(&result, "id") != Some(person_id.as_str())
            || result.get("version").and_then(Value::as_i64) != Some(result_version)
            || !person_ok
            || !engagement_ok
            || !images_ok
        {
            return Err(source_changed(self.consumer));
        }
        self.guard(actor, &after, &person_id).await?;
        Ok(
            json!({"id": result.get("id").cloned().unwrap_or(Value::Null), "version": result.get("version").cloned().unwrap_or(Value::Null)}),
        )
    }

    /// Retained `originalPlacement` (`worker-startup.ts:90`).
    fn placement_input(&self, state: &WsState, body: &Value) -> Value {
        json!({
            "kind": "onboarding",
            "personId": state.person.as_ref().map(|p| p.id.clone()).unwrap_or_default(),
            "engagementId": state.engagement.as_ref().map(|e| e.id.clone()).unwrap_or_default(),
            "positionId": str_field(body, "positionId").unwrap_or_default(),
            "managerPersonId": body.get("managerPersonId").cloned().unwrap_or(Value::Null),
            "effectiveAt": int_field(body, "effectiveAt"),
            "timezone": body.get("timezone").cloned().unwrap_or(Value::Null),
            "reason": str_field(body, "reason").unwrap_or_default(),
            "expectedVersion": 0,
            "acceptRecommendedPay": false, "acceptRecommendedLeave": false
        })
    }

    /// Retained preview (`worker-startup.ts:91`); read-only unit, so
    /// no schema gate (creation gates live in the workspace flags).
    async fn preview_op(
        &self,
        actor: &LearningWorkerStartupActor,
        person_id: &str,
        body: &Value,
    ) -> Result<Value, BusinessError> {
        self.backend
            .access(actor, self.consumer, WsPurpose::NewWork)
            .await?;
        let selection = LearningWorkerStartupSelection {
            person_id: Some(person_id.to_owned()),
            ..Default::default()
        };
        let state = self.backend.state(actor, self.consumer, &selection).await?;
        validate_starter(self.consumer, &state)?;
        require_context(
            actor,
            &state,
            self.consumer,
            str_field(body, "contextKey").unwrap_or_default(),
        )?;
        let input = self.placement_input(&state, body);
        let preview = self.backend.preview(actor, &input).await?;
        self.guard(actor, &state, person_id).await?;
        Ok(json!({
            "token": preview.get("token").cloned().unwrap_or(Value::Null),
            "ready": preview.get("ready").cloned().unwrap_or(Value::Null),
            "blockers": preview.get("blockers").cloned().unwrap_or_else(|| json!([]))
        }))
    }

    /// Retained submit (`worker-startup.ts:92-106`): lifecycle owned
    /// writer, placement proof insert, scheduled-case witness.
    async fn submit_op(
        &self,
        actor: &LearningWorkerStartupActor,
        person_id: &str,
        body: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let policy = ws_policy(self.consumer);
        let receipt = self
            .backend
            .receipt(actor, key, OP_LIFECYCLE_SUBMIT)
            .await?;
        let purpose = if receipt.is_some() {
            WsPurpose::History
        } else {
            WsPurpose::NewWork
        };
        let access = self.backend.access(actor, self.consumer, purpose).await?;
        if !access.schema_available {
            return Err(schema_required(self.consumer));
        }
        let selection = LearningWorkerStartupSelection {
            person_id: Some(person_id.to_owned()),
            ..Default::default()
        };
        let state = self.backend.state(actor, self.consumer, &selection).await?;
        if receipt.is_some() {
            let case_id = format!("lifecycle-{key}");
            let mut replay_input = json!({"personId": person_id});
            if let Some(map) = body.as_object() {
                for (name, value) in map {
                    replay_input[name] = value.clone();
                }
            }
            let result = self
                .backend
                .replay(actor, key, OP_LIFECYCLE_SUBMIT, &case_id, &replay_input)
                .await?;
            let witness = result
                .as_ref()
                .map(|row| str_field(row, "id").unwrap_or_default().to_owned());
            let mut placed = match &witness {
                Some(id) => self
                    .backend
                    .placement_witness(actor, self.consumer, id, key)
                    .await
                    .unwrap_or(false),
                None => false,
            };
            if result.is_some() && !placed {
                let result_id = result
                    .as_ref()
                    .and_then(|row| str_field(row, "id"))
                    .filter(|id| !id.is_empty())
                    .unwrap_or(&case_id);
                placed = self
                    .reconcile_placement(actor, &receipt, person_id, &case_id, result_id, key)
                    .await;
            }
            let Some(result) = result.filter(|_| placed) else {
                return Err(source_changed(self.consumer));
            };
            self.guard(actor, &state, person_id).await?;
            return Ok(json!({
                "id": result.get("id").cloned().unwrap_or(Value::Null),
                "version": result.get("version").cloned().unwrap_or(Value::Null),
                "status": result.get("status").cloned().unwrap_or(Value::Null)
            }));
        }
        validate_starter(self.consumer, &state)?;
        require_context(
            actor,
            &state,
            self.consumer,
            str_field(body, "contextKey").unwrap_or_default(),
        )?;
        let engagement = state
            .engagement
            .clone()
            .expect("validated starter engagement");
        if engagement.status != "onboarding"
            || state.placements.iter().any(|row| row.status != "cancelled")
        {
            return Err(coded(
                self.consumer,
                FailureKind::Conflict,
                "LEARNING_WORKER_PLACEMENT_EXISTS",
                "PROJECT_WORKER_PLACEMENT_EXISTS",
                "Continue the existing reviewed placement.",
            ));
        }
        let input = self.placement_input(&state, body);
        let position = state
            .positions
            .iter()
            .find(|row| Some(row.id.as_str()) == str_field(body, "positionId"));
        let review = json!({
            "engagementVersion": engagement.version,
            "engagementPlacement": {
                "position_id": engagement.position_id, "branch_id": engagement.branch_id,
                "department_id": engagement.department_id, "level_id": engagement.level_id,
                "manager_person_id": engagement.manager_person_id, "job_title": engagement.job_title,
                "status": engagement.status, "start_date": engagement.start_date, "end_date": engagement.end_date
            },
            "levelId": position.and_then(|row| row.level_id.clone()),
            "positionBranch": position.and_then(|row| row.branch_id.clone()),
            "positionDepartment": position.and_then(|row| row.department_id.clone())
        });
        let source = state.source.clone().expect("validated starter source");
        let account = state.account.clone().expect("validated starter account");
        let case_id = format!("lifecycle-{key}");
        let proof = json!({
            "kind": policy.placement_kind, "companyId": actor.company_id, "accountId": account.id,
            "personId": person_id, "engagementId": engagement.id,
            "starterCommandId": source.command_id, "starterRequestHash": source.request_hash,
            "caseId": case_id, "commandId": key, "authorizingAssignmentId": actor.assignment_id,
            "definition": input, "reviewSnapshot": review
        });
        let token = str_field(body, "token").unwrap_or_default();
        let result = self
            .backend
            .submit(actor, self.consumer, key, &proof, &input, token)
            .await?;
        let inserted = self
            .writes
            .execute(
                self.placement_sql,
                &[
                    json!(case_id.as_str()),
                    json!(actor.company_id),
                    json!(person_id),
                    json!(engagement.id.as_str()),
                    json!(source.command_id.as_str()),
                    json!(key),
                    json!(proof.to_string()),
                    json!(key),
                    json!(case_id.as_str()),
                ],
            )
            .await?;
        if inserted != 1 {
            return Err(source_changed(self.consumer));
        }
        let after = self.backend.state(actor, self.consumer, &selection).await?;
        let placed = after.placements.iter().find(|row| row.id == case_id);
        let images_ok = after.account.as_ref().map(|a| a.image.clone())
            == Some(account.image.clone())
            && after.org_image == state.org_image;
        if str_field(&result, "id") != Some(case_id.as_str())
            || str_field(&result, "status") != Some("scheduled")
            || result.get("version").and_then(Value::as_i64) != Some(1)
            || !placed.is_some_and(|row| row.source_command_id.is_some())
            || !images_ok
        {
            return Err(source_changed(self.consumer));
        }
        self.guard(actor, &after, person_id).await?;
        Ok(json!({
            "id": result.get("id").cloned().unwrap_or(Value::Null),
            "version": result.get("version").cloned().unwrap_or(Value::Null),
            "status": result.get("status").cloned().unwrap_or(Value::Null)
        }))
    }

    /// Retained cancel (`worker-startup.ts:107`).
    async fn cancel_op(
        &self,
        actor: &LearningWorkerStartupActor,
        person_id: &str,
        case_id: &str,
        body: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let receipt = self
            .backend
            .receipt(actor, key, OP_LIFECYCLE_CANCEL)
            .await?;
        let purpose = if receipt.is_some() {
            WsPurpose::History
        } else {
            WsPurpose::SettleExisting
        };
        let access = self.backend.access(actor, self.consumer, purpose).await?;
        if !access.schema_available {
            return Err(schema_required(self.consumer));
        }
        let selection = LearningWorkerStartupSelection {
            person_id: Some(person_id.to_owned()),
            ..Default::default()
        };
        let state = self.backend.state(actor, self.consumer, &selection).await?;
        let found = state
            .placements
            .iter()
            .any(|row| row.id == case_id && row.source_command_id.is_some());
        if !found {
            let message = match self.consumer {
                WsConsumer::Learn => "The reviewed Learning worker placement was not found.",
                WsConsumer::Projects => "The reviewed Project worker placement was not found.",
            };
            return Err(coded(
                self.consumer,
                FailureKind::NotFound,
                "LEARNING_WORKER_PLACEMENT_NOT_FOUND",
                "PROJECT_WORKER_PLACEMENT_NOT_FOUND",
                message,
            ));
        }
        let result = self
            .backend
            .cancel(actor, case_id, int_field(body, "expectedVersion"), key)
            .await?;
        let after = self.backend.state(actor, self.consumer, &selection).await?;
        self.guard(actor, &after, person_id).await?;
        Ok(json!({
            "id": result.get("id").cloned().unwrap_or_else(|| json!(case_id)),
            "status": result.get("status").cloned().unwrap_or_else(|| json!("cancelled"))
        }))
    }
}

impl<B: WsBackend + ?Sized, W: LearningWorkerStartupStorePort + ?Sized> LearningWorkerStartupEnginePort
    for WorkerStartupEngine<B, W>
{
    fn workspace<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        selection: &'a LearningWorkerStartupSelection,
    ) -> LearningWorkerStartupFuture<'a, Value> {
        Box::pin(self.workspace_op(actor, selection))
    }

    fn accounts<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        query: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value> {
        Box::pin(self.accounts_op(actor, query))
    }

    fn prepare<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        body: &'a Value,
        key: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value> {
        Box::pin(self.prepare_op(actor, body, key))
    }

    fn preview<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        person_id: &'a str,
        body: &'a Value,
    ) -> LearningWorkerStartupFuture<'a, Value> {
        Box::pin(self.preview_op(actor, person_id, body))
    }

    fn submit<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        person_id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value> {
        Box::pin(self.submit_op(actor, person_id, body, key))
    }

    fn cancel<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        person_id: &'a str,
        case_id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value> {
        Box::pin(self.cancel_op(actor, person_id, case_id, body, key))
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::{
        WsAccess, WsAccount, WsEngagement, WsManager, WsNode, WsPerson, WsPlacement, WsPosition,
        WsSource, WsState,
    };
    use super::*;
    use serde_json::json;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    type Calls = Arc<Mutex<Vec<String>>>;

    fn note(calls: &Calls, name: &str) {
        calls.lock().unwrap().push(name.to_owned());
    }

    struct Fake {
        states: Mutex<VecDeque<WsState>>,
        accounts_q: Mutex<VecDeque<Vec<Value>>>,
        access: WsAccess,
        access_code: Option<&'static str>,
        active: Option<String>,
        receipt: Option<Value>,
        replay: Option<Value>,
        witness: bool,
        witnesses: Mutex<VecDeque<bool>>,
        directory_result: Value,
        directory_person: Value,
        preview_result: Value,
        submit_result: Value,
        cancel_result: Value,
        calls: Calls,
        dir_inputs: Arc<Mutex<Vec<Value>>>,
        submit_proofs: Arc<Mutex<Vec<Value>>>,
    }

    impl Fake {
        fn new(states: Vec<WsState>) -> Self {
            Self {
                states: Mutex::new(states.into()),
                accounts_q: Mutex::new(VecDeque::new()),
                access: WsAccess {
                    schema_available: true,
                    active: true,
                    settle: true,
                },
                access_code: None,
                active: None,
                receipt: None,
                replay: None,
                witness: true,
                witnesses: Mutex::new(VecDeque::new()),
                directory_result: json!({"id": "person-key-1", "version": 1}),
                directory_person: json!({}),
                preview_result: json!({"token": "t".repeat(64), "ready": true, "blockers": []}),
                submit_result: json!({"id": "lifecycle-key-1", "version": 1, "status": "scheduled"}),
                cancel_result: json!({"id": "case-1", "status": "cancelled"}),
                calls: Arc::new(Mutex::new(Vec::new())),
                dir_inputs: Arc::new(Mutex::new(Vec::new())),
                submit_proofs: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl WsBackend for Fake {
        fn access<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: WsConsumer,
            _: WsPurpose,
        ) -> LearningWorkerStartupFuture<'a, WsAccess> {
            let access = self.access;
            let code = self.access_code;
            Box::pin(async move {
                match code {
                    Some(code) => Err(BusinessError::new(FailureKind::Forbidden, code, "denied")),
                    None => Ok(access),
                }
            })
        }

        fn state<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: WsConsumer,
            _: &'a LearningWorkerStartupSelection,
        ) -> LearningWorkerStartupFuture<'a, WsState> {
            Box::pin(async move {
                Ok(self
                    .states
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("fake state queue"))
            })
        }

        fn active_staff<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
        ) -> LearningWorkerStartupFuture<'a, Option<String>> {
            let active = self.active.clone();
            Box::pin(async move { Ok(active) })
        }

        fn accounts<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
        ) -> LearningWorkerStartupFuture<'a, Vec<Value>> {
            Box::pin(async move {
                Ok(self
                    .accounts_q
                    .lock()
                    .unwrap()
                    .pop_front()
                    .unwrap_or_default())
            })
        }

        fn receipt<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
            _: &'a str,
        ) -> LearningWorkerStartupFuture<'a, Option<Value>> {
            let receipt = self.receipt.clone();
            Box::pin(async move { Ok(receipt) })
        }

        fn source_witness<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: WsConsumer,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> LearningWorkerStartupFuture<'a, bool> {
            let witness = self
                .witnesses
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(self.witness);
            Box::pin(async move { Ok(witness) })
        }

        fn placement_witness<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: WsConsumer,
            _: &'a str,
            _: &'a str,
        ) -> LearningWorkerStartupFuture<'a, bool> {
            let witness = self
                .witnesses
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(self.witness);
            Box::pin(async move { Ok(witness) })
        }

        fn replay<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a Value,
        ) -> LearningWorkerStartupFuture<'a, Option<Value>> {
            let replay = self.replay.clone();
            Box::pin(async move { Ok(replay) })
        }

        fn directory<'a>(
            &'a self,
            request: &'a WsDirectoryRequest<'a>,
        ) -> LearningWorkerStartupFuture<'a, Value> {
            note(&self.calls, "directory");
            self.dir_inputs.lock().unwrap().push(request.input.clone());
            let result = self.directory_result.clone();
            Box::pin(async move { Ok(result) })
        }

        fn directory_person<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
            _: &'a str,
        ) -> LearningWorkerStartupFuture<'a, Value> {
            let row = self.directory_person.clone();
            Box::pin(async move { Ok(row) })
        }

        fn preview<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a Value,
        ) -> LearningWorkerStartupFuture<'a, Value> {
            let result = self.preview_result.clone();
            Box::pin(async move { Ok(result) })
        }

        fn submit<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: WsConsumer,
            _: &'a str,
            proof: &'a Value,
            _: &'a Value,
            _: &'a str,
        ) -> LearningWorkerStartupFuture<'a, Value> {
            note(&self.calls, "submit");
            self.submit_proofs.lock().unwrap().push(proof.clone());
            let result = self.submit_result.clone();
            Box::pin(async move { Ok(result) })
        }

        fn cancel<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
            _: i64,
            _: &'a str,
        ) -> LearningWorkerStartupFuture<'a, Value> {
            note(&self.calls, "cancel");
            let result = self.cancel_result.clone();
            Box::pin(async move { Ok(result) })
        }

        fn person_image<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
        ) -> LearningWorkerStartupFuture<'a, String> {
            Box::pin(async move { Ok("person-img".to_owned()) })
        }

        fn evidence<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
        ) -> LearningWorkerStartupFuture<'a, String> {
            Box::pin(async move { Ok("evidence-img".to_owned()) })
        }
    }

    struct FakeWrites {
        calls: Arc<Mutex<Vec<(String, Vec<Value>)>>>,
        rows: u64,
    }

    impl LearningWorkerStartupStorePort for FakeWrites {
        fn execute<'a>(
            &'a self,
            statement: &'a str,
            binds: &'a [Value],
        ) -> LearningWorkerStartupFuture<'a, u64> {
            self.calls
                .lock()
                .unwrap()
                .push((statement.to_owned(), binds.to_vec()));
            let rows = self.rows;
            Box::pin(async move { Ok(rows) })
        }
    }

    struct BorrowedWrites<'a>(&'a Mutex<Vec<(String, Vec<Value>)>>);

    impl LearningWorkerStartupStorePort for BorrowedWrites<'_> {
        fn execute<'a>(
            &'a self,
            statement: &'a str,
            binds: &'a [Value],
        ) -> LearningWorkerStartupFuture<'a, u64> {
            self.0
                .lock()
                .unwrap()
                .push((statement.to_owned(), binds.to_vec()));
            Box::pin(async move { Ok(1) })
        }
    }

    fn account() -> WsAccount {
        WsAccount {
            id: "acct-1".into(),
            name: "Ada".into(),
            email: "ada@example.com".into(),
            active: true,
            image: "acct-img".into(),
            person_ids: vec![],
        }
    }

    fn engagement() -> WsEngagement {
        WsEngagement {
            id: "eng-1".into(),
            version: 1,
            status: "onboarding".into(),
            worker_type: "employee".into(),
            branch_id: Some("br-1".into()),
            department_id: None,
            position_id: Some("pos-1".into()),
            level_id: None,
            manager_person_id: None,
            start_date: "2026-01-05".into(),
            end_date: None,
            currency: "THB".into(),
            job_title: "Engineer".into(),
        }
    }

    fn base_state() -> WsState {
        WsState {
            retained_selection: false,
            account: Some(account()),
            person: None,
            people: vec![],
            engagement: None,
            engagements: vec![],
            org_image: "org-img".into(),
            nodes: vec![
                WsNode {
                    id: "br-1".into(),
                    kind: "branch".into(),
                    display_name: "Bangkok".into(),
                    branch_id: None,
                },
                WsNode {
                    id: "dept-1".into(),
                    kind: "department".into(),
                    display_name: "Platform".into(),
                    branch_id: Some("br-1".into()),
                },
            ],
            levels: vec![json!({"id": "lvl-1", "name": "Senior"})],
            positions: vec![WsPosition {
                id: "pos-1".into(),
                title: "Engineer".into(),
                branch_id: Some("br-1".into()),
                department_id: None,
                level_id: Some("lvl-1".into()),
                is_ceo: false,
            }],
            managers: vec![WsManager {
                id: "mgr-1".into(),
                name: "Mina".into(),
            }],
            source: None,
            starter_count: 0,
            placements: vec![],
            marked: false,
        }
    }

    fn person(user_id: Option<&str>) -> WsPerson {
        WsPerson {
            id: "p-1".into(),
            legal_name: "Ada Lovelace".into(),
            version: 1,
            user_id: user_id.map(ToOwned::to_owned),
        }
    }

    fn starter_state() -> WsState {
        let mut state = base_state();
        state.person = Some(person(Some("acct-1")));
        state.people = vec![person(Some("acct-1"))];
        state.engagement = Some(engagement());
        state.engagements = vec![engagement()];
        state.source = Some(WsSource {
            command_id: "cmd-1".into(),
            request_hash: "hash-1".into(),
            engagement_id: "eng-1".into(),
            account_id: "acct-1".into(),
        });
        state.starter_count = 1;
        state
    }

    fn actor() -> LearningWorkerStartupActor {
        LearningWorkerStartupActor {
            company_id: "co-1".into(),
            user_id: "user-1".into(),
            assignment_id: "asg-1".into(),
            permissions: vec!["people.manage".into(), "organization.manage".into()],
            role: "hr_admin".into(),
            branch_id: None,
            department_id: None,
            authority: Some(crate::adapters::native_r3_learning_worker_startup::domain::SealedWorkAuthority {
                session_id: "session-1".into(),
                revision: 1,
                assignment_version: 1,
            }),
            iam: json!({"permissions": ["people.manage", "organization.manage"], "personId": null}),
            assignment_scope_kind: "holding".into(),
            assignment_scope_node_id: None,
        }
    }

    fn engine(
        fake: Fake,
    ) -> (
        WorkerStartupEngine<Fake>,
        Arc<Mutex<Vec<(String, Vec<Value>)>>>,
    ) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let writes = FakeWrites {
            calls: calls.clone(),
            rows: 1,
        };
        (
            WorkerStartupEngine::learn(Arc::new(fake), Arc::new(writes)),
            calls,
        )
    }

    fn profile(email: &str) -> Value {
        json!({
            "legalName": "Ada Lovelace", "preferredName": "", "email": email, "phone": "",
            "countryCode": "TH", "branchId": "br-1", "departmentId": null, "jobTitle": "Engineer",
            "workerType": "employee", "employmentType": "salaried", "startDate": "2026-01-05",
            "currency": "THB", "managerPersonId": null, "levelId": null, "positionId": null,
            "acceptRecommendedPay": false, "acceptRecommendedLeave": false
        })
    }

    fn create_body(state: &WsState, email: &str) -> Value {
        json!({
            "mode": "create", "accountId": "acct-1", "expectedVersion": 0,
            "contextKey": context_key(&actor(), state, WsConsumer::Learn),
            "input": profile(email)
        })
    }

    fn placement_body(state: &WsState, submit: bool) -> Value {
        let mut body = json!({
            "positionId": "pos-1", "managerPersonId": null, "effectiveAt": 1798761600000_i64,
            "timezone": "Asia/Bangkok", "reason": "Learning placement", "expectedVersion": 0,
            "contextKey": context_key(&actor(), state, WsConsumer::Learn)
        });
        if submit {
            body["token"] = json!("t".repeat(64));
        }
        body
    }

    fn selection(account: Option<&str>, person: Option<&str>) -> LearningWorkerStartupSelection {
        LearningWorkerStartupSelection {
            account_id: account.map(ToOwned::to_owned),
            person_id: person.map(ToOwned::to_owned),
        }
    }

    #[tokio::test]
    async fn workspace_requires_both_permissions() {
        let (engine, _) = engine(Fake::new(vec![]));
        let mut who = actor();
        who.permissions = vec!["people.manage".into()];
        let view = engine
            .workspace(&who, &selection(None, None))
            .await
            .unwrap();
        assert_eq!(view["readiness"], "authority-required");
        assert_eq!(view["available"], false);
    }

    #[tokio::test]
    async fn workspace_selection_required_projects_organization() {
        let (engine, _) = engine(Fake::new(vec![base_state()]));
        let view = engine
            .workspace(&actor(), &selection(None, None))
            .await
            .unwrap();
        assert_eq!(view["readiness"], "selection-required");
        assert_eq!(view["available"], true);
        assert_eq!(view["branches"], json!([{"id": "br-1", "name": "Bangkok"}]));
        assert_eq!(
            view["departments"],
            json!([{"id": "dept-1", "branchId": "br-1", "name": "Platform"}])
        );
        assert_eq!(view["managers"], json!([{"id": "mgr-1", "name": "Mina"}]));
        assert_eq!(view["contextKey"], Value::Null);
    }

    #[tokio::test]
    async fn workspace_ready_when_active_staff_links_person() {
        let state = starter_state();
        let mut fake = Fake::new(vec![state.clone(), state.clone()]);
        fake.active = Some("p-1".into());
        let (engine, _) = engine(fake);
        let view = engine
            .workspace(&actor(), &selection(Some("acct-1"), None))
            .await
            .unwrap();
        assert_eq!(view["readiness"], "ready");
        assert_eq!(view["contextKey"].as_str().unwrap().len(), 64);
        assert_eq!(
            view["person"],
            json!({"id": "p-1", "legalName": "Ada Lovelace", "version": 1})
        );
        assert_eq!(view["canPrepare"], false);
    }

    #[tokio::test]
    async fn workspace_link_required_offers_link() {
        let mut state = base_state();
        state.person = Some(person(None));
        state.people = vec![person(None)];
        state.engagement = Some(engagement());
        state.engagements = vec![engagement()];
        let (engine, _) = engine(Fake::new(vec![state.clone(), state]));
        let view = engine
            .workspace(&actor(), &selection(Some("acct-1"), None))
            .await
            .unwrap();
        assert_eq!(view["readiness"], "link-required");
        assert_eq!(view["canLink"], true);
    }

    #[tokio::test]
    async fn workspace_placement_pending_blocks_new_placement() {
        let mut state = starter_state();
        state.placements = vec![WsPlacement {
            id: "case-1".into(),
            status: "scheduled".into(),
            version: 1,
            effective_at: now_ms() + 86_400_000,
            source_command_id: Some("cmd-1".into()),
        }];
        let (engine, _) = engine(Fake::new(vec![state.clone(), state]));
        let view = engine
            .workspace(&actor(), &selection(Some("acct-1"), None))
            .await
            .unwrap();
        assert_eq!(view["readiness"], "placement-pending");
        assert_eq!(view["canPreviewPlacement"], false);
        assert_eq!(view["canCancelPlacement"], true);
    }

    #[tokio::test]
    async fn workspace_purchase_denial_reads_purchase_required() {
        let mut fake = Fake::new(vec![]);
        fake.access_code = Some("PACKAGE_REQUIRED");
        let (engine, _) = engine(fake);
        let view = engine
            .workspace(&actor(), &selection(None, None))
            .await
            .unwrap();
        assert_eq!(view["readiness"], "purchase-required");
        assert_eq!(view["available"], false);
    }

    #[tokio::test]
    async fn accounts_guard_detects_moving_options() {
        let mut fake = Fake::new(vec![]);
        fake.accounts_q = Mutex::new(
            [
                vec![json!({"id": "acct-1", "name": "Ada", "email": "ada@example.com"})],
                vec![json!({"id": "acct-2", "name": "Bo", "email": "bo@example.com"})],
            ]
            .into(),
        );
        let (engine, _) = engine(fake);
        let error = engine.accounts(&actor(), "").await.unwrap_err();
        assert_eq!(error.code, "LEARNING_WORKER_SOURCE_CHANGED");
    }

    #[tokio::test]
    async fn prepare_create_writes_directory_and_starter_proof() {
        let pre = base_state();
        let mut after = starter_state();
        after.person = Some(WsPerson {
            id: "person-key-1".into(),
            user_id: Some("acct-1".into()),
            ..person(Some("acct-1"))
        });
        after.people = vec![after.person.clone().unwrap()];
        let mut eng = engagement();
        eng.id = "eng-key-1".into();
        after.engagement = Some(eng.clone());
        after.engagements = vec![eng];
        after.source = Some(WsSource {
            command_id: "key-1".into(),
            request_hash: "h".into(),
            engagement_id: "eng-key-1".into(),
            account_id: "acct-1".into(),
        });
        let body = create_body(&pre, "ada@example.com");
        let mut fake = Fake::new(vec![pre, after.clone(), after]);
        fake.directory_result = json!({"id": "person-key-1", "version": 1});
        let dir_inputs = fake.dir_inputs.clone();
        let (engine, writes) = engine(fake);
        let result = engine.prepare(&actor(), &body, "key-1").await.unwrap();
        assert_eq!(result, json!({"id": "person-key-1", "version": 1}));
        let inputs = dir_inputs.lock().unwrap();
        assert_eq!(inputs[0]["linkedMemberUserId"], "acct-1");
        assert_eq!(inputs[0]["expectedVersion"], 1);
        let writes = writes.lock().unwrap();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].0, SQL_WORKER_STARTER_INSERT);
        let proof: Value = serde_json::from_str(writes[0].1[5].as_str().unwrap()).unwrap();
        assert_eq!(proof["kind"], "learning-worker-startup");
        assert_eq!(proof["mode"], "create");
        assert_eq!(proof["resultVersion"], 1);
    }

    #[tokio::test]
    async fn prepare_create_through_borrowing_writes() {
        let pre = base_state();
        let mut after = starter_state();
        after.person = Some(WsPerson {
            id: "person-key-1".into(),
            user_id: Some("acct-1".into()),
            ..person(Some("acct-1"))
        });
        after.people = vec![after.person.clone().unwrap()];
        let mut eng = engagement();
        eng.id = "eng-key-1".into();
        after.engagement = Some(eng.clone());
        after.engagements = vec![eng];
        after.source = Some(WsSource {
            command_id: "key-1".into(),
            request_hash: "h".into(),
            engagement_id: "eng-key-1".into(),
            account_id: "acct-1".into(),
        });
        let body = create_body(&pre, "ada@example.com");
        let borrowed: Mutex<Vec<(String, Vec<Value>)>> = Mutex::new(Vec::new());
        let engine = WorkerStartupEngine::learn(
            Arc::new(Fake::new(vec![pre, after.clone(), after])),
            Arc::new(BorrowedWrites(&borrowed)),
        );
        let result = engine.prepare(&actor(), &body, "key-1").await.unwrap();
        assert_eq!(result, json!({"id": "person-key-1", "version": 1}));
        let recorded = borrowed.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0, SQL_WORKER_STARTER_INSERT);
    }

    #[tokio::test]
    async fn prepare_create_with_existing_person_needs_link() {
        let state = starter_state();
        let body = create_body(&state, "ada@example.com");
        let (engine, writes) = engine(Fake::new(vec![state]));
        let error = engine.prepare(&actor(), &body, "key-2").await.unwrap_err();
        assert_eq!(error.code, "LEARNING_WORKER_LINK_REQUIRED");
        assert!(writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn prepare_stale_context_is_rejected() {
        let mut body = create_body(&base_state(), "ada@example.com");
        body["contextKey"] = json!("0".repeat(64));
        let (engine, _) = engine(Fake::new(vec![base_state()]));
        let error = engine.prepare(&actor(), &body, "key-3").await.unwrap_err();
        assert_eq!(error.code, "LEARNING_WORKER_CONTEXT_CHANGED");
    }

    #[tokio::test]
    async fn prepare_email_must_match_account() {
        let pre = base_state();
        let body = create_body(&pre, "other@example.com");
        let (engine, writes) = engine(Fake::new(vec![pre]));
        let error = engine.prepare(&actor(), &body, "key-4").await.unwrap_err();
        assert_eq!(error.code, "MEMBER_LINK_INVALID");
        assert!(writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn prepare_replay_skips_directory_writer() {
        let state = starter_state();
        let body = create_body(&state, "ada@example.com");
        let mut fake = Fake::new(vec![state.clone(), state]);
        fake.receipt = Some(json!({"recordId": "p-1"}));
        fake.replay = Some(json!({"id": "p-1", "version": 3}));
        let calls = fake.calls.clone();
        let (engine, writes) = engine(fake);
        let result = engine.prepare(&actor(), &body, "key-5").await.unwrap();
        assert_eq!(result, json!({"id": "p-1", "version": 3}));
        assert!(!calls.lock().unwrap().contains(&"directory".to_owned()));
        assert!(writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn prepare_replay_reconciles_missing_starter_proof() {
        let state = starter_state();
        let body = create_body(&state, "ada@example.com");
        let mut fake = Fake::new(vec![state.clone(), state]);
        fake.receipt = Some(json!({
            "recordId": "person-key-r1",
            "resultJson": {
                "id": "person-key-r1", "version": 1,
                "_learningWorkerStartup": {
                    "kind": "learning-worker-startup", "companyId": "co-1", "accountId": "acct-1",
                    "personId": "person-key-r1", "engagementId": "eng-1", "commandId": "key-r1",
                    "operation": "people.directory.create", "mode": "create", "resultVersion": 1
                }
            },
            "requestHash": "h"
        }));
        fake.replay = Some(json!({"id": "person-key-r1", "version": 1}));
        fake.witnesses = Mutex::new([false, true].into());
        let calls = fake.calls.clone();
        let (engine, writes) = engine(fake);
        let result = engine.prepare(&actor(), &body, "key-r1").await.unwrap();
        assert_eq!(result, json!({"id": "person-key-r1", "version": 1}));
        assert!(!calls.lock().unwrap().contains(&"directory".to_owned()));
        let writes = writes.lock().unwrap();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].0, SQL_WORKER_STARTER_INSERT);
        assert_eq!(writes[0].1[0], json!("person-key-r1"));
        assert_eq!(writes[0].1[2], json!("acct-1"));
        assert_eq!(writes[0].1[3], json!("eng-1"));
        let proof: Value = serde_json::from_str(writes[0].1[5].as_str().unwrap()).unwrap();
        assert_eq!(proof["commandId"], "key-r1");
    }

    #[tokio::test]
    async fn prepare_replay_missing_proof_without_marker_stays_conflict() {
        let state = starter_state();
        let body = create_body(&state, "ada@example.com");
        let mut fake = Fake::new(vec![]);
        fake.receipt = Some(json!({
            "recordId": "person-key-r3",
            "resultJson": {"id": "person-key-r3", "version": 1}
        }));
        fake.replay = Some(json!({"id": "person-key-r3", "version": 1}));
        fake.witness = false;
        let (engine, writes) = engine(fake);
        let error = engine.prepare(&actor(), &body, "key-r3").await.unwrap_err();
        assert_eq!(error.code, "LEARNING_WORKER_SOURCE_CHANGED");
        assert!(writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn preview_returns_owned_preview() {
        let state = starter_state();
        let body = placement_body(&state, false);
        let (engine, _) = engine(Fake::new(vec![state.clone(), state]));
        let result = engine.preview(&actor(), "p-1", &body).await.unwrap();
        assert_eq!(result["ready"], true);
        assert_eq!(result["token"].as_str().unwrap().len(), 64);
    }

    #[tokio::test]
    async fn submit_writes_placement_and_proof() {
        let state = starter_state();
        let mut after = starter_state();
        after.placements = vec![WsPlacement {
            id: "lifecycle-key-1".into(),
            status: "scheduled".into(),
            version: 1,
            effective_at: 1798761600000,
            source_command_id: Some("key-1".into()),
        }];
        let body = placement_body(&state, true);
        let mut fake = Fake::new(vec![state, after.clone(), after]);
        fake.submit_result = json!({"id": "lifecycle-key-1", "version": 1, "status": "scheduled"});
        let (engine, writes) = engine(fake);
        let result = engine
            .submit(&actor(), "p-1", &body, "key-1")
            .await
            .unwrap();
        assert_eq!(
            result,
            json!({"id": "lifecycle-key-1", "version": 1, "status": "scheduled"})
        );
        let writes = writes.lock().unwrap();
        assert_eq!(writes[0].0, SQL_WORKER_PLACEMENT_INSERT);
        let proof: Value = serde_json::from_str(writes[0].1[6].as_str().unwrap()).unwrap();
        assert_eq!(proof["kind"], "learning-worker-placement");
        assert_eq!(proof["caseId"], "lifecycle-key-1");
        assert_eq!(proof["starterCommandId"], "cmd-1");
    }

    #[tokio::test]
    async fn submit_with_completed_placement_conflicts() {
        let mut state = starter_state();
        state.placements = vec![WsPlacement {
            id: "case-old".into(),
            status: "completed".into(),
            version: 2,
            effective_at: 1,
            source_command_id: Some("cmd-0".into()),
        }];
        let body = placement_body(&state, true);
        let (engine, _) = engine(Fake::new(vec![state]));
        let error = engine
            .submit(&actor(), "p-1", &body, "key-6")
            .await
            .unwrap_err();
        assert_eq!(error.code, "LEARNING_WORKER_PLACEMENT_EXISTS");
    }

    #[tokio::test]
    async fn submit_replay_skips_lifecycle_writer() {
        let state = starter_state();
        let body = placement_body(&state, true);
        let mut fake = Fake::new(vec![state.clone(), state]);
        fake.receipt = Some(json!({"recordId": "lifecycle-key-7"}));
        fake.replay = Some(json!({"id": "lifecycle-key-7", "version": 1, "status": "scheduled"}));
        let calls = fake.calls.clone();
        let (engine, _) = engine(fake);
        let result = engine
            .submit(&actor(), "p-1", &body, "key-7")
            .await
            .unwrap();
        assert_eq!(result["id"], "lifecycle-key-7");
        assert!(!calls.lock().unwrap().contains(&"submit".to_owned()));
    }

    #[tokio::test]
    async fn submit_replay_reconciles_missing_placement_proof() {
        let state = starter_state();
        let body = placement_body(&state, true);
        let mut fake = Fake::new(vec![state.clone(), state]);
        fake.receipt = Some(json!({
            "recordId": "lifecycle-key-r2",
            "resultJson": {
                "id": "lifecycle-key-r2", "version": 1, "status": "scheduled",
                "_learningWorkerPlacement": {
                    "kind": "learning-worker-placement", "companyId": "co-1", "accountId": "acct-1",
                    "personId": "p-1", "engagementId": "eng-1", "starterCommandId": "cmd-1",
                    "starterRequestHash": "hash-1", "caseId": "lifecycle-key-r2", "commandId": "key-r2",
                    "authorizingAssignmentId": "asg-1", "definition": {}, "reviewSnapshot": {}
                }
            },
            "requestHash": "h"
        }));
        fake.replay = Some(json!({"id": "lifecycle-key-r2", "version": 1, "status": "scheduled"}));
        fake.witnesses = Mutex::new([false, true].into());
        let calls = fake.calls.clone();
        let (engine, writes) = engine(fake);
        let result = engine
            .submit(&actor(), "p-1", &body, "key-r2")
            .await
            .unwrap();
        assert_eq!(result["id"], "lifecycle-key-r2");
        assert!(!calls.lock().unwrap().contains(&"submit".to_owned()));
        let writes = writes.lock().unwrap();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].0, SQL_WORKER_PLACEMENT_INSERT);
        assert_eq!(writes[0].1[0], json!("lifecycle-key-r2"));
        assert_eq!(writes[0].1[4], json!("cmd-1"));
    }

    #[tokio::test]
    async fn cancel_owned_placement() {
        let mut state = starter_state();
        state.placements = vec![WsPlacement {
            id: "case-1".into(),
            status: "scheduled".into(),
            version: 1,
            effective_at: 1798761600000,
            source_command_id: Some("cmd-1".into()),
        }];
        let (engine, _) = engine(Fake::new(vec![state.clone(), state.clone(), state]));
        let result = engine
            .cancel(
                &actor(),
                "p-1",
                "case-1",
                &json!({"expectedVersion": 1}),
                "key-8",
            )
            .await
            .unwrap();
        assert_eq!(result, json!({"id": "case-1", "status": "cancelled"}));
    }

    #[tokio::test]
    async fn cancel_unowned_placement_is_not_found() {
        let mut state = starter_state();
        state.placements = vec![WsPlacement {
            id: "case-1".into(),
            status: "scheduled".into(),
            version: 1,
            effective_at: 1798761600000,
            source_command_id: None,
        }];
        let (engine, _) = engine(Fake::new(vec![state]));
        let error = engine
            .cancel(
                &actor(),
                "p-1",
                "case-1",
                &json!({"expectedVersion": 1}),
                "key-9",
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "LEARNING_WORKER_PLACEMENT_NOT_FOUND");
    }

    #[test]
    fn consumer_policies_match_the_ts_source_policy() {
        let learn = ws_policy(WsConsumer::Learn);
        assert_eq!(
            learn.capabilities,
            ["learn.assignments", "people.learner-reference"]
        );
        assert_eq!(learn.starter_table, "people_learning_worker_starters");
        assert_eq!(learn.error_prefix, "LEARNING_WORKER_");
        let projects = ws_policy(WsConsumer::Projects);
        assert_eq!(
            projects.capabilities,
            ["projects.wbs", "people.worker-reference"]
        );
        assert_eq!(projects.placement_table, "people_project_worker_placements");
        assert_eq!(projects.startup_marker, "_projectWorkerStartup");
        assert_ne!(WsPurpose::History.as_str(), WsPurpose::NewWork.as_str());
    }
}
